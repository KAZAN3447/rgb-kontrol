//! Ayarları, OpenRGB bağlantısını ve efekt motorunu birbirine bağlar.

use crate::config::{Config, Groups, NzxtMethods, Profile, ZoneConf};
use crate::demo::Demo;
use crate::engine::Engine;
use crate::hardware::Hardware;
use crate::nzxt::{Busy, Nzxt};
use crate::openrgb::{Backend, Client, Error, Result};
use crate::platform::{self, Diag};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(100);
/// Değişiklik bildirimleri art arda gelir; durulmasını bekle.
const RELOAD_DELAY: Duration = Duration::from_millis(700);
const SAVE_DELAY: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Connecting,
    Offline(String),
    Online(String),
    Demo,
}

#[derive(Default)]
struct State {
    cfg: Config,
    status: Status,
    client: Option<Arc<Client>>,
    dirty: Option<Instant>,
    diag: Diag,
    /// Son işlemin kullanıcıya gösterilecek hatası.
    error: Option<String>,
}

pub struct Core {
    pub engine: Arc<Engine>,
    address: Option<String>,
    path: PathBuf,
    board: Arc<Nzxt>,
    state: Mutex<State>,
}

impl Core {
    pub fn start(cfg: Config, address: Option<String>, path: PathBuf, demo: bool) -> Arc<Core> {
        let core = Arc::new(Core {
            engine: Engine::new(cfg.clone()),
            address,
            path,
            board: Arc::new(Nzxt::new()),
            state: Mutex::new(State { cfg, ..State::default() }),
        });
        core.board.set_methods(core.config().nzxt);
        core.board.keep_alive();
        crate::log(format!("anakart yöntemleri: {:?}", core.config().nzxt));
        core.engine.spawn();
        if demo {
            core.set_demo(true);
        }
        let c = core.clone();
        thread::spawn(move || c.connect_loop());
        let c = core.clone();
        thread::spawn(move || c.housekeeping());
        core
    }

    pub fn config(&self) -> Config {
        self.state.lock().unwrap().cfg.clone()
    }

    pub fn status(&self) -> Status {
        self.state.lock().unwrap().status.clone()
    }

    pub fn diag(&self) -> Diag {
        self.state.lock().unwrap().diag.clone()
    }

    pub fn take_error(&self) -> Option<String> {
        self.state.lock().unwrap().error.take()
    }

    pub fn report(&self, e: impl ToString) {
        self.state.lock().unwrap().error = Some(e.to_string());
    }

    // ---- Bağlantı ----

    fn is_demo(&self) -> bool {
        self.status() == Status::Demo
    }

    fn hardware(&self, openrgb: Option<Arc<dyn Backend>>) -> Option<Arc<dyn Backend>> {
        Some(Arc::new(Hardware { openrgb, board: self.board.clone() }))
    }

    fn connect_loop(&self) {
        // OpenRGB yokken doğrudan sürülen anakart devrede mi?
        let mut standalone = false;
        loop {
            if self.is_demo() {
                standalone = false;
                thread::sleep(POLL);
                continue;
            }
            let addr = self.address.clone().unwrap_or_else(|| self.config().address);
            let client = Client::connect(&addr, "RGB Kontrol", Duration::from_secs(2));
            standalone &= client.is_err();
            let res = client.and_then(|c| self.serve(c));
            if self.is_demo() {
                continue;
            }
            if let Err(e) = res {
                self.state.lock().unwrap().status = Status::Offline(e.to_string());
            }
            if !standalone || self.engine.device_count() == 0 {
                if let Err(e) = self.engine.set_backend(self.hardware(None)) {
                    crate::log(e.to_string());
                }
                standalone = true;
            }
            let until = Instant::now() + RETRY;
            while Instant::now() < until && !self.is_demo() {
                thread::sleep(POLL);
            }
        }
    }

    /// Bağlantı kopana kadar aygıtları güncel tutar.
    fn serve(&self, client: Client) -> Result<()> {
        let client = Arc::new(client);
        self.engine.set_backend(self.hardware(Some(client.clone())))?;
        {
            let mut s = self.state.lock().unwrap();
            if s.status == Status::Demo {
                return Ok(());
            }
            s.client = Some(client.clone());
            s.status = Status::Online(client.server_name());
        }
        crate::log(format!(
            "bağlandı: {}, protokol {}, {} aygıt",
            client.server_name(),
            client.protocol(),
            self.engine.device_count()
        ));
        let res = loop {
            thread::sleep(POLL);
            if self.is_demo() {
                break Ok(());
            }
            if client.is_closed() {
                break Err(Error::Closed);
            }
            if client.take_changed() {
                thread::sleep(RELOAD_DELAY);
                client.take_changed();
                if let Err(e) = self.engine.reload() {
                    break Err(e);
                }
                crate::log(format!("aygıtlar yenilendi: {}", self.engine.device_count()));
            }
        };
        self.state.lock().unwrap().client = None;
        client.close();
        res
    }

    pub fn set_demo(&self, on: bool) {
        self.state.lock().unwrap().status = if on { Status::Demo } else { Status::Connecting };
        if on {
            if let Err(e) = self.engine.set_backend(Some(Arc::new(Demo::new()))) {
                self.report(e);
            }
        } else {
            let _ = self.engine.set_backend(None);
        }
    }

    pub fn rescan(&self) {
        let c = self.state.lock().unwrap().client.clone();
        match c.map(|c| c.rescan()) {
            Some(Ok(())) => {} // bitince OpenRGB haber verir, serve() yeniden yükler
            Some(Err(e)) => self.report(e),
            None => self.reload(),
        }
    }

    /// USB ve ağ beklemeleri arayüzü dondurmasın diye ayrı iş parçacığında çalışır.
    fn reload(&self) {
        let e = self.engine.clone();
        thread::spawn(move || {
            if let Err(e) = e.reload() {
                crate::log(e.to_string());
            }
        });
    }

    /// Yönetici izni penceresi beklenirken arayüz donmasın diye ayrı iş parçacığında çalışır.
    pub fn start_openrgb(self: &Arc<Self>) {
        let c = self.clone();
        thread::spawn(move || {
            if let Err(e) = platform::start_openrgb(&platform::diagnose()) {
                c.report(e);
            }
        });
    }

    fn housekeeping(&self) {
        for i in 0u32.. {
            if i.is_multiple_of(16) {
                let d = platform::diagnose();
                self.state.lock().unwrap().diag = d;
            }
            thread::sleep(Duration::from_millis(250));
            let due = {
                let mut s = self.state.lock().unwrap();
                match s.dirty {
                    Some(t) if t.elapsed() >= SAVE_DELAY => {
                        s.dirty = None;
                        Some(s.cfg.clone())
                    }
                    _ => None,
                }
            };
            if let Some(Err(e)) = due.map(|c| c.save(&self.path)) {
                self.report(format!("Ayarlar kaydedilemedi: {e}"));
            }
        }
    }

    /// Çıkmadan önce bekleyen ayarları yazar. Işıklar son hâlinde kalır.
    pub fn shutdown(&self) {
        let mut s = self.state.lock().unwrap();
        if s.dirty.take().is_some()
            && let Err(e) = s.cfg.save(&self.path)
        {
            crate::log(format!("ayarlar kaydedilemedi: {e}"));
        }
    }

    // ---- Ayarlar ----

    fn update<T>(&self, f: impl FnOnce(&mut Config) -> T) -> T {
        let mut s = self.state.lock().unwrap();
        let out = f(&mut s.cfg);
        s.dirty = Some(Instant::now());
        self.engine.set_config(s.cfg.clone());
        out
    }

    pub fn toggle_power(&self) {
        self.update(|c| c.power = !c.power);
    }

    pub fn set_groups(&self, g: Groups) {
        self.update(|c| c.groups = g);
    }

    pub fn set_zone(self: &Arc<Self>, key: &str, z: ZoneConf) {
        self.update(|c| c.zones.insert(key.into(), z));
        self.reload();
    }

    /// Fan testini veya dinlemeyi başlatır; Busy::No bitirip efektlere döner.
    pub fn set_board_busy(&self, busy: Busy) {
        self.board.set_busy(busy);
        if busy == Busy::No {
            self.reload();
        }
    }

    pub fn set_nzxt_methods(&self, m: NzxtMethods) {
        self.update(|c| c.nzxt = m);
        self.board.set_methods(m);
    }

    pub fn save_profile(&self, name: &str) {
        self.update(|c| {
            let p = Profile { name: name.into(), groups: c.groups };
            match c.profiles.iter_mut().find(|p| p.name == name) {
                Some(old) => *old = p,
                None => c.profiles.push(p),
            }
        });
    }

    pub fn load_profile(&self, name: &str) {
        self.update(|c| apply_profile(c, name));
    }

    pub fn delete_profile(&self, name: &str) {
        self.update(|c| c.profiles.retain(|p| p.name != name));
    }
}

fn apply_profile(c: &mut Config, name: &str) {
    let Some(p) = c.profiles.iter().find(|p| p.name == name).cloned() else {
        return;
    };
    // Hangi grupların yönetildiği donanıma ait bir seçimdir, profille değişmez.
    for g in crate::config::Group::ALL {
        c.groups[g].scene = p.groups[g].scene;
    }
    c.power = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Group;

    #[test]
    fn profile_changes_scenes_but_not_which_groups_are_managed() {
        let mut c = Config::default();
        c.groups[Group::Ram].enabled = false;
        c.power = false;
        apply_profile(&mut c, "Buz");
        assert!(c.power && !c.groups[Group::Ram].enabled && c.groups[Group::Fan].enabled);
        assert_eq!(c.groups[Group::Fan].scene, c.profiles[2].groups[Group::Fan].scene);
    }

    /// Gerçek OpenRGB sunucusuna karşı çalışır:
    /// RGBK_TEST_SERVER=127.0.0.1:6742 cargo test -- --ignored
    /// Sunucuda büyüyebilen başlığı olan bir anakart hata ayıklama aygıtı gerekir.
    #[test]
    #[ignore]
    fn real_server() {
        use crate::color::Color;
        use crate::openrgb::Backend;
        let addr = std::env::var("RGBK_TEST_SERVER").expect("RGBK_TEST_SERVER");
        let dir = std::env::temp_dir().join("rgbk-real");
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::default();
        for g in Group::ALL {
            cfg.groups[g].scene.color1 = Color::new(10, 200, 30);
            cfg.groups[g].scene.brightness = 100;
        }
        let core = Core::start(cfg, Some(addr.clone()), dir.join("ayarlar.json"), false);
        let wait = |what: &str, f: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !f() {
                assert!(t.elapsed() < Duration::from_secs(10), "zaman aşımı: {what}");
                thread::sleep(POLL);
            }
        };
        wait("bağlantı", &|| matches!(core.status(), Status::Online(_)));
        let zones = core.engine.snapshot().zones;
        for z in zones.iter() {
            println!("{} | {} | {:?} | {} LED | {:?}", z.key, z.name, z.group, z.led_count, z.drive);
        }
        let header = zones.iter().find(|z| z.group == Group::Fan && z.resizable).expect("başlık").clone();
        core.set_zone(&header.key, ZoneConf { group: None, fans: 3, leds: 8 });
        // Sonucu ikinci, bağımsız bir istemciyle doğrula.
        let eye = Client::connect(&addr, "Denetçi", Duration::from_secs(2)).unwrap();
        println!("sunucu {:?}, protokol {}", eye.server_name(), eye.protocol());
        wait("boyut ve renk", &|| {
            let d = eye.devices().unwrap().swap_remove(header.dev);
            d.zones[header.index].leds_count == 24
                && d.colors.len() >= header.start + 24
                && d.colors.iter().all(|c| *c == Color::new(10, 200, 30))
        });
        core.toggle_power();
        wait("kapatma", &|| {
            let ds = eye.devices().unwrap();
            zones
                .iter()
                .filter(|z| z.group != Group::Diger)
                .all(|z| ds[z.dev].colors.iter().all(|c| *c == Color::BLACK))
        });
    }
}
