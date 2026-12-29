//! Efektleri saniyede 30 kez hesaplar ve aygıt iş parçacıklarına dağıtır.

use crate::color::Color;
use crate::config::{Config, Group};
use crate::effects::{color_at, cycles_per_sec, still};
use crate::layout::{self, Drive, ZoneView};
use crate::openrgb::{Backend, Device, Result};
use crate::worker::Worker;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const TICK: Duration = Duration::from_millis(33);
const IDENTIFY: Duration = Duration::from_secs(4);
const RESUME_GAP: Duration = Duration::from_secs(5);
const REFORCE: Duration = Duration::from_secs(6);
/// Bilgisayar açılırken kart, hub veya başka bir program renkleri bizden sonra değiştirebilir.
const STARTUP: [Duration; 3] = [Duration::from_secs(6), Duration::from_secs(30), Duration::from_secs(90)];

#[derive(Default)]
struct Inner {
    cfg: Config,
    backend: Option<Arc<dyn Backend>>,
    devs: Vec<Device>,
    zones: Arc<Vec<ZoneView>>,
    workers: Vec<Worker>,
    resized: HashMap<String, u32>, // bu bağlantıda denenen boyutlar
    phase: [f64; 4],
    identify: Option<(String, Instant)>,
    last: Option<SystemTime>,
    reforce: Vec<Instant>,    // her şeyin baştan yazılacağı anlar
    preview: Vec<Vec<Color>>, // bölge başına renkler
    logged: String,           // günlüğe son yazılan aygıt listesi
}

pub struct Engine {
    inner: Mutex<Inner>,
    reload: Mutex<()>, // yeniden yüklemeler sırayla çalışır
}

/// Arayüzün bir karede çizdiği her şey.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub zones: Arc<Vec<ZoneView>>,
    pub colors: Vec<Vec<Color>>,
}

impl Engine {
    pub fn new(cfg: Config) -> Arc<Engine> {
        Arc::new(Engine { inner: Mutex::new(Inner { cfg, ..Inner::default() }), reload: Mutex::new(()) })
    }

    pub fn spawn(self: &Arc<Self>) {
        let e = self.clone();
        thread::spawn(move || {
            let mut next = Instant::now();
            loop {
                e.tick(SystemTime::now(), Instant::now());
                next = (next + TICK).max(Instant::now());
                thread::sleep(next.saturating_duration_since(Instant::now()).max(Duration::from_millis(1)));
            }
        });
    }

    pub fn set_config(&self, cfg: Config) {
        let mut g = self.inner.lock().unwrap();
        // Aynı hızdaki gruplar aynı fazda çalışsın; kasa tek parça gibi görünsün.
        for i in 0..4 {
            let speed = |i: usize| cfg.groups[Group::ALL[i]].scene.speed;
            if let Some(j) = (0..i).find(|&j| speed(j) == speed(i)) {
                g.phase[i] = g.phase[j];
            }
        }
        g.cfg = cfg;
    }

    /// Donanım kaynağını değiştirir; None bağlantı yok demektir.
    pub fn set_backend(&self, b: Option<Arc<dyn Backend>>) -> Result<()> {
        let _r = self.reload.lock().unwrap();
        self.stop_workers();
        {
            let mut g = self.inner.lock().unwrap();
            g.backend = b;
            g.devs.clear();
            g.zones = Arc::default();
            g.preview.clear();
            g.resized.clear();
            g.reforce = STARTUP.map(|d| Instant::now() + d).to_vec();
        }
        self.do_reload()
    }

    /// Aygıtları baştan okur, gerekiyorsa fan LED sayılarını aygıta uygular.
    pub fn reload(&self) -> Result<()> {
        let _r = self.reload.lock().unwrap();
        self.do_reload()
    }

    fn do_reload(&self) -> Result<()> {
        let (backend, conf) = {
            let g = self.inner.lock().unwrap();
            (g.backend.clone(), g.cfg.zones.clone())
        };
        let Some(backend) = backend else {
            return Ok(());
        };
        let mut devs = backend.devices()?;
        let mut resized = false;
        for z in layout::build(&devs, &conf) {
            let size = (z.conf.fans * z.conf.leds).min(z.max_leds);
            if size == 0 && self.inner.lock().unwrap().resized.remove(&z.key).is_some() {
                // Bizim verdiğimiz sayı geri alındı, girişi boşalt.
                match backend.resize_zone(devs[z.dev].id, z.index, 0) {
                    Ok(()) => resized = true,
                    Err(e) => crate::log(format!("{} / {}: giriş boşaltılamadı: {e}", z.device, z.name)),
                }
                continue;
            }
            if !z.resizable || size == 0 || size == z.led_count {
                continue;
            }
            // Aygıt boyutu kabul etmezse sonsuz döngüye girme.
            if self.inner.lock().unwrap().resized.insert(z.key.clone(), size) == Some(size) {
                continue;
            }
            match backend.resize_zone(devs[z.dev].id, z.index, size) {
                Ok(()) => resized = true,
                Err(e) => crate::log(format!("{} / {}: LED sayısı ayarlanamadı: {e}", z.device, z.name)),
            }
        }
        if resized {
            devs = backend.devices()?;
        }
        self.stop_workers();
        let mut g = self.inner.lock().unwrap();
        // Bizim seçtiğimiz modu değil, aygıtı ilk gördüğümüz modu hatırla.
        for d in &mut devs {
            let old = g.devs.iter().find(|o| o.id == d.id && o.name == d.name && o.modes.len() == d.modes.len());
            if let Some(o) = old {
                d.active_mode = o.active_mode;
            }
        }
        g.zones = Arc::new(layout::build(&devs, &conf));
        g.workers = devs.iter().map(|d| Worker::new(backend.clone(), d.clone())).collect();
        g.devs = devs;
        g.preview.clear();
        let mut list = String::new();
        for z in g.zones.iter() {
            list += &format!("\n    {} / {}: {} LED, {:?}", z.device, z.name, z.led_count, z.drive);
        }
        if list != g.logged {
            crate::log(format!("{} aygıt:{list}", g.devs.len()));
            g.logged = list;
        }
        Ok(())
    }

    fn stop_workers(&self) {
        let ws = std::mem::take(&mut self.inner.lock().unwrap().workers);
        ws.iter().for_each(Worker::signal_stop);
        drop(ws); // iş parçacıklarını kilit dışında bekler
    }

    /// Seçilen bölgeyi birkaç saniye beyaz yakıp söndürür, kalanını karartır.
    pub fn identify(&self, key: &str) {
        self.inner.lock().unwrap().identify = Some((key.into(), Instant::now() + IDENTIFY));
    }

    /// Aynı bölge zaten yanıp sönüyorsa baştan başlatmaz.
    pub fn keep_identifying(&self, key: &str) {
        let mut g = self.inner.lock().unwrap();
        if g.identify.as_ref().is_none_or(|(k, _)| k != key) {
            g.identify = Some((key.into(), Instant::now() + IDENTIFY));
        }
    }

    pub fn stop_identifying(&self) {
        self.inner.lock().unwrap().identify = None;
    }

    pub fn device_count(&self) -> usize {
        self.inner.lock().unwrap().devs.len()
    }

    pub fn snapshot(&self) -> Snapshot {
        let g = self.inner.lock().unwrap();
        Snapshot { zones: g.zones.clone(), colors: g.preview.clone() }
    }

    fn tick(&self, wall: SystemTime, now: Instant) {
        let mut guard = self.inner.lock().unwrap();
        let g = &mut *guard;
        // Tek yönlü saat uykuda durabildiği için uyku, duvar saatinden anlaşılır.
        let dt = match g.last.replace(wall).map(|l| wall.duration_since(l)) {
            Some(Ok(d)) => d,
            Some(Err(_)) => Duration::MAX, // saat geri alındı
            None => Duration::ZERO,
        };
        let mut force = false;
        if dt > RESUME_GAP {
            // Uykudan dönen kartlar kendi varsayılan ışığına dönmüş olabilir.
            force = true;
            g.reforce = vec![now + REFORCE];
        } else if g.reforce.iter().any(|t| now >= *t) {
            force = true;
            g.reforce.retain(|t| now < *t);
        }
        let step = dt.as_secs_f64().min(0.2);
        for (i, grp) in Group::ALL.into_iter().enumerate() {
            g.phase[i] += step * cycles_per_sec(g.cfg.groups[grp].scene.speed);
        }
        if g.identify.as_ref().is_some_and(|(_, until)| now >= *until) {
            g.identify = None;
        }
        let id =
            g.identify.as_ref().map(|(k, until)| (k.as_str(), until.duration_since(now).as_millis() / 250 % 2 == 0));

        let mut bufs: Vec<Vec<Color>> = g.devs.iter().map(|d| d.colors.clone()).collect();
        let mut touched = vec![false; bufs.len()];
        g.preview.clear();
        for z in g.zones.iter() {
            let Some(dst) = bufs[z.dev].get_mut(z.start..z.start + z.leds.len()) else {
                g.preview.push(vec![]);
                continue;
            };
            let conf = &g.cfg.groups[z.group];
            let phase = g.phase[z.group as usize];
            let target = id.is_some_and(|(k, _)| k == z.key);
            if z.drive != Drive::None && (conf.enabled || target) {
                touched[z.dev] = true;
                for (c, led) in dst.iter_mut().zip(&z.leds) {
                    *c = match id {
                        // Sabit renkli aygıt hızlı yanıp sönemez, düz beyaz yanar.
                        Some((_, on)) if target => {
                            if on || z.drive == Drive::Still {
                                Color::WHITE
                            } else {
                                Color::BLACK
                            }
                        }
                        // Yalnızca sabit renk alan aygıtı tanıma için yazıp durma.
                        _ if z.drive == Drive::Still && g.cfg.power => still(&conf.scene),
                        _ if !g.cfg.power => Color::BLACK,
                        Some(_) => {
                            let c = color_at(&conf.scene, *led, phase);
                            Color::new(c.r / 16, c.g / 16, c.b / 16)
                        }
                        None => color_at(&conf.scene, *led, phase),
                    };
                }
            }
            g.preview.push(dst.to_vec());
        }
        for ((w, buf), on) in g.workers.iter().zip(bufs).zip(touched) {
            w.set(on.then_some(buf), force);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openrgb::{Error, FLAG_MODE_SPECIFIC, FLAG_PER_LED, Mode, TYPE_DRAM, TYPE_MOTHERBOARD, Zone};
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    /// Yazılanları kaydeden sahte donanım.
    struct Fake {
        devs: Mutex<Vec<Device>>,
        leds: Mutex<HashMap<u32, Vec<Color>>>,
        led_writes: AtomicUsize,
        modes: Mutex<Vec<(u32, usize, Mode)>>,
        fail_once: Mutex<bool>,
    }

    impl Backend for Fake {
        fn devices(&self) -> Result<Vec<Device>> {
            let mut d = self.devs.lock().unwrap().clone();
            for d in &mut d {
                d.colors = vec![Color::BLACK; d.zones.iter().map(Zone::color_count).sum()];
            }
            Ok(d)
        }
        fn update_leds(&self, dev: u32, c: &[Color]) -> Result<()> {
            if std::mem::take(&mut *self.fail_once.lock().unwrap()) {
                return Err(Error::Msg("deneme hatası".into()));
            }
            self.led_writes.fetch_add(1, SeqCst);
            self.leds.lock().unwrap().insert(dev, c.to_vec());
            Ok(())
        }
        fn update_mode(&self, dev: u32, i: usize, m: &Mode) -> Result<()> {
            self.modes.lock().unwrap().push((dev, i, m.clone()));
            Ok(())
        }
        fn resize_zone(&self, dev: u32, z: usize, n: u32) -> Result<()> {
            self.devs.lock().unwrap()[dev as usize].zones[z].leds_count = n;
            Ok(())
        }
        fn has_acks(&self, _: u32) -> bool {
            true
        }
    }

    fn mode(name: &str, flags: u32) -> Mode {
        Mode { name: name.into(), flags, ..Mode::default() }
    }

    fn zone(name: &str, min: u32, max: u32, n: u32) -> Zone {
        Zone {
            name: name.into(),
            leds_min: min,
            leds_max: max,
            leds_count: n,
            resizable: min != max,
            effects_only: false,
        }
    }

    fn setup(cfg: Config, devs: Vec<Device>) -> (Arc<Engine>, Arc<Fake>) {
        let f = Arc::new(Fake {
            devs: Mutex::new(devs),
            leds: Mutex::default(),
            led_writes: AtomicUsize::new(0),
            modes: Mutex::default(),
            fail_once: Mutex::new(false),
        });
        let e = Engine::new(cfg);
        e.set_backend(Some(f.clone())).unwrap();
        (e, f)
    }

    fn ram() -> Device {
        Device {
            kind: TYPE_DRAM,
            name: "RAM".into(),
            active_mode: 0,
            modes: vec![mode("Rainbow", 0), mode("Direct", FLAG_PER_LED)],
            zones: vec![zone("DRAM", 4, 4, 4)],
            ..Device::default()
        }
    }

    fn run(e: &Engine, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            e.tick(SystemTime::now(), Instant::now());
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn solid(c: Color) -> Config {
        let mut cfg = Config::default();
        for g in Group::ALL {
            cfg.groups[g].scene.color1 = c;
            cfg.groups[g].scene.brightness = 100;
        }
        cfg
    }

    const RED: Color = Color::new(255, 0, 0);

    #[test]
    fn static_color_is_written_once() {
        let (e, f) = setup(solid(RED), vec![ram()]);
        run(&e, 400);
        assert_eq!(f.leds.lock().unwrap()[&0], vec![RED; 4]);
        assert_eq!(f.led_writes.load(SeqCst), 1);
        assert_eq!(f.modes.lock().unwrap()[0].1, 1);
    }

    #[test]
    fn disabling_a_group_restores_the_original_mode_even_after_reload() {
        let mut cfg = solid(RED);
        let (e, f) = setup(cfg.clone(), vec![ram()]);
        run(&e, 150);
        f.devs.lock().unwrap()[0].active_mode = 1; // sunucu artık Direct bildiriyor
        e.reload().unwrap();
        run(&e, 150);
        cfg.groups[Group::Ram].enabled = false;
        e.set_config(cfg);
        run(&e, 200);
        assert_eq!(f.modes.lock().unwrap().last().unwrap().1, 0);
    }

    #[test]
    fn power_off_is_black_and_errors_are_retried() {
        let mut cfg = solid(RED);
        cfg.power = false;
        let (e, f) = setup(cfg, vec![ram()]);
        *f.fail_once.lock().unwrap() = true;
        run(&e, 2300);
        assert_eq!(f.leds.lock().unwrap()[&0], vec![Color::BLACK; 4]);
    }

    #[test]
    fn configured_header_is_resized() {
        let board = Device {
            kind: TYPE_MOTHERBOARD,
            name: "Kart".into(),
            modes: vec![mode("Direct", FLAG_PER_LED)],
            zones: vec![zone("Aura Mainboard", 3, 3, 3), zone("Aura Addressable 1", 0, 60, 0)],
            ..Device::default()
        };
        let mut cfg = solid(RED);
        cfg.zones.insert("Kart#1/1".into(), crate::config::ZoneConf { group: None, fans: 3, leds: 12 });
        let (e, f) = setup(cfg, vec![board]);
        run(&e, 200);
        assert_eq!(f.leds.lock().unwrap()[&0].len(), 39);
        let s = e.snapshot();
        assert_eq!((s.zones[1].segments, s.colors[1].len()), (3, 36));
    }

    #[test]
    fn withdrawn_led_count_empties_the_header() {
        let board = Device {
            kind: TYPE_MOTHERBOARD,
            name: "Kart".into(),
            modes: vec![mode("Direct", FLAG_PER_LED)],
            zones: vec![zone("Header 1", 0, 60, 0), zone("Header 2", 0, 60, 9)],
            ..Device::default()
        };
        let mut cfg = solid(RED);
        cfg.zones.insert("Kart#1/0".into(), crate::config::ZoneConf { group: None, fans: 1, leds: 40 });
        let (e, _) = setup(cfg.clone(), vec![board]);
        let counts = |e: &Engine| e.snapshot().zones.iter().map(|z| z.led_count).collect::<Vec<_>>();
        assert_eq!(counts(&e), [40, 9]);
        cfg.zones.get_mut("Kart#1/0").unwrap().leds = 0;
        e.set_config(cfg);
        e.reload().unwrap();
        // Kullanıcının dokunmadığı ikinci giriş aygıttaki sayısını korur.
        assert_eq!(counts(&e), [0, 9]);
    }

    #[test]
    fn still_device_gets_one_debounced_write() {
        let mut d = ram();
        d.modes = vec![mode("Off", 0), Mode { colors_min: 1, ..mode("Static", FLAG_MODE_SPECIFIC) }];
        let mut cfg = solid(RED);
        cfg.groups[Group::Ram].scene.effect = crate::config::Effect::Gokkusagi;
        let (e, f) = setup(cfg.clone(), vec![d]);
        for i in 0..20 {
            cfg.groups[Group::Ram].scene.color1 = Color::new(0, i * 10, 0);
            e.set_config(cfg.clone());
            run(&e, 20);
        }
        run(&e, 1500);
        let m = f.modes.lock().unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].2.colors, [Color::new(0, 190, 0)]);
        assert_eq!(f.led_writes.load(SeqCst), 0);
    }

    #[test]
    fn waking_from_sleep_rewrites_colors() {
        let (e, f) = setup(solid(RED), vec![ram()]);
        run(&e, 200);
        e.tick(SystemTime::now() + Duration::from_secs(3600), Instant::now());
        thread::sleep(Duration::from_millis(150));
        assert_eq!(f.led_writes.load(SeqCst), 2);
        assert_eq!(f.modes.lock().unwrap().len(), 2);
    }
}
