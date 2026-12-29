//! OpenRGB'nin tanımadığı NZXT N9 X870E anakartını USB üzerinden doğrudan sürer.
//!
//! Paket düzeni OpenRGB #5363'teki USB kayıtlarından alındı; aksesuar kodları OpenRGB'nin
//! NZXTHue2Controller sürücüsüyle aynıdır. Yalnızca ışık komutları gönderilir, fan hızına dokunulmaz.

use crate::color::Color;
use crate::config::{Method, NzxtMethods};
use crate::openrgb::*;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// OpenRGB numaralarıyla çakışmayan aygıt numarası.
pub const DEVICE_ID: u32 = 1 << 31;
/// Işık girişleri ayrı aygıttır; karttan farklı bir yöntemle sürülebilirler.
const HEADERS_ID: u32 = DEVICE_ID + 1;
pub const NAME: &str = "NZXT N9 X870E";
#[cfg(windows)]
const VID_PID: (u16, u16) = (0x1E71, 0x2025);

const PACKET: usize = 512;
/// Üç NZXT RGB ve iki ARGB girişi.
const HEADERS: usize = 5;
/// Kart üstü ışıklar girişlerden sonraki kanaldadır.
const ONBOARD_CHANNEL: usize = 5;
const ONBOARD_LEDS: usize = 17;
const HEADER_MAX_LEDS: u32 = 40;
const ACK_WAIT: Duration = Duration::from_millis(100);
/// Renk bu süre içinde yeniden değişirse animasyon sayılır.
const CALM: Duration = Duration::from_secs(2);
const TEST_STEP: Duration = Duration::from_millis(2500);
/// Testte her yöntemin rengi; sıra arayüzdeki düğmelerle aynıdır.
pub const TEST: [(Method, Color); 3] = [
    (Method::Buffer, Color::new(255, 0, 0)),
    (Method::Direct, Color::new(0, 255, 0)),
    (Method::Effect, Color::new(0, 0, 255)),
];
/// Doğrudan renk geçicidir; kart onu unutursa diye duran renk de bu aralıkla tazelenir.
const REFRESH: Duration = Duration::from_secs(2);
const QUERY_WAIT: Duration = Duration::from_millis(500);

pub trait Port: Send {
    fn write(&mut self, p: &[u8]) -> Result<()>;
    /// Süre dolarsa 0 döner.
    fn read(&mut self, buf: &mut [u8], wait: Duration) -> Result<usize>;
}

type Open = dyn Fn() -> Result<Option<Box<dyn Port>>> + Send + Sync;

pub struct Nzxt {
    open: Box<Open>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    port: Option<Box<dyn Port>>,
    /// Girişlere takılı aksesuarların kendi bildirdiği LED sayısı.
    found: [u32; HEADERS],
    /// Kullanıcının elle girdiği sayı.
    manual: [Option<u32>; HEADERS],
    /// Kanala son yazılan renkler; değişmeyen kanala yeniden yazılmaz.
    sent: [Vec<Color>; HEADERS + 1],
    changed: [Option<Instant>; HEADERS + 1],
    /// Son yazmada kullanılan yöntem.
    used: [Method; HEADERS + 1],
    methods: NzxtMethods,
    busy: Busy,
    no_ack: bool,
    open_error: String,
    last_report: Vec<u8>,
}

/// Kullanıcıyla yapılan denemeler sürerken efektler karta yazılmaz.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Busy {
    #[default]
    No,
    Testing,
    Listening,
}

impl State {
    fn leds(&self, header: usize) -> u32 {
        self.manual[header].unwrap_or(self.found[header])
    }

    /// Yanıtı bekler; aradaki durum paketlerini atlar.
    fn wait_for(&mut self, wait: Duration, want: impl Fn(&[u8]) -> bool) -> Result<Option<Vec<u8>>> {
        let port = self.port.as_mut().ok_or(Error::Closed)?;
        let end = Instant::now() + wait;
        let mut buf = [0; PACKET];
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            let n = port.read(&mut buf, left)?;
            if n > 15 && want(&buf[..n]) {
                return Ok(Some(buf[..n].to_vec()));
            }
        }
    }

    fn send(&mut self, head: &[u8], body: impl Iterator<Item = u8>) -> Result<()> {
        let mut p = [0; PACKET];
        p[..head.len()].copy_from_slice(head);
        p[head.len()..].iter_mut().zip(body).for_each(|(d, s)| *d = s);
        self.port.as_mut().ok_or(Error::Closed)?.write(&p)
    }

    /// Kart komutu onaylarsa onay paketinin durum baytlarını döndürür.
    fn command(&mut self, head: &[u8], body: impl Iterator<Item = u8>) -> Result<Option<Vec<u8>>> {
        self.send(head, body)?;
        let (a, b) = (head[0], head[1]);
        let ack = self.wait_for(ACK_WAIT, |r| r[0] == 0xFF && r[1] == 0x01 && r[14] == a && r[15] == b)?;
        if ack.is_none() && !self.no_ack {
            self.no_ack = true;
            crate::log(format!("{NAME}: {a:02x} {b:02x} komutu onaylanmadı"));
        }
        Ok(ack.map(|r| r.get(16..24).unwrap_or_default().to_vec()))
    }

    fn write(&mut self, method: Method, ch: usize, colors: &[Color]) -> Result<Option<Vec<u8>>> {
        let mask = 1 << ch;
        let grb = colors.iter().flat_map(|c| [c.g, c.r, c.b]);
        let n = colors.len() as u8;
        match method {
            Method::Direct => self.command(&[0x26, 0x14, mask, mask], grb),
            Method::Effect => {
                let c = colors.first().copied().unwrap_or_default();
                let mut p = [0; 60];
                p[..10].copy_from_slice(&[0x2A, 0x04, mask, mask, 0, 0x32, 0, c.g, c.r, c.b]);
                p[56..].copy_from_slice(&[1, 0, n, 3]); // renk sayısı, -, LED sayısı, -
                self.command(&p, std::iter::empty())
            }
            Method::Buffer | Method::Auto => {
                self.command(&[0x26, 0x04, mask, 0], grb)?;
                let apply = [0x26, 0x06, mask, 0, 1, 0, 0, n, 0, 0, 0x80, 0, 0x32, 0, 0, 1];
                self.command(&apply, std::iter::empty())
            }
        }
    }

    fn set_channel(&mut self, method: Method, ch: usize, colors: &[Color]) -> Result<()> {
        if colors.is_empty() || self.sent[ch] == colors {
            return Ok(());
        }
        // Bellek yolu kalıcıdır; animasyonu oraya yazmak kartın belleğini yıpratır.
        let moving = self.changed[ch].replace(Instant::now()).is_some_and(|t| t.elapsed() < CALM);
        let method = if method == Method::Auto && moving { Method::Direct } else { method };
        // Fanlar 1.2'de hiç yanmadı, bu efekti de gönderen fan testinden sonra yandı, bilgisayar
        // yeniden açılınca söndü. Girişi hazırlayan komut büyük olasılıkla bu; açılışta yinelenir.
        if self.sent[ch].is_empty() && ch != ONBOARD_CHANNEL && method != Method::Effect {
            self.write(Method::Effect, ch, colors)?;
        }
        self.write(method, ch, colors)?;
        self.sent[ch] = colors.to_vec();
        self.used[ch] = method;
        Ok(())
    }

    fn refresh(&mut self) -> Result<()> {
        for ch in 0..self.sent.len() {
            let idle = self.changed[ch].is_some_and(|t| t.elapsed() >= REFRESH);
            if idle && self.used[ch] == Method::Direct && !self.sent[ch].is_empty() {
                let colors = self.sent[ch].clone();
                self.write(Method::Direct, ch, &colors)?;
            }
        }
        Ok(())
    }

    fn find_accessories(&mut self) -> Result<()> {
        self.send(&[0x20, 0x03], std::iter::empty())?;
        let Some(r) = self.wait_for(QUERY_WAIT, |r| r[0] == 0x21 && r[1] == 0x03)? else {
            crate::log(format!("{NAME}: takılı aksesuarlar okunamadı"));
            return Ok(());
        };
        // İlk 14 baytta kartın kimlik numarası var, günlüğe yazılmaz.
        let ids = r.get(14..15 + 6 * (HEADERS + 1)).unwrap_or_default();
        if ids != self.last_report {
            crate::log(format!("{NAME}: aksesuarlar {ids:02x?}"));
            self.last_report = ids.to_vec();
        }
        for (h, found) in self.found.iter_mut().enumerate() {
            let on_header = ids.get(1 + 6 * h..7 + 6 * h).unwrap_or_default();
            *found = on_header.iter().map(|&id| accessory_leds(id)).sum::<u32>().min(HEADER_MAX_LEDS);
        }
        Ok(())
    }
}

fn accessory_leds(id: u8) -> u32 {
    match id {
        0x01 | 0x04 | 0x0A => 10,                                   // Hue şeridi, 200 mm underglow
        0x02 | 0x05 | 0x0B | 0x0C | 0x10 | 0x17 | 0x18 | 0x19 => 8, // Aer ve F RGB Core fanları, Kraken halkası
        0x06 => 6,                                                  // kısa Hue 2 şeridi
        0x08 => 14,                                                 // kablo tarağı
        0x09 => 15,                                                 // 300 mm underglow
        0x11 => 1,                                                  // Kraken logosu
        0x13 | 0x14 => 18,                                          // F120/F140 RGB
        0x15 | 0x16 => 20,                                          // F120/F140 RGB Duo
        0x1C => 16,                                                 // F280 RGB Core
        0x1D..=0x1F => 24,                                          // F360/F420 RGB Core, Kraken Elite halkası
        0 => 0,
        _ => HEADER_MAX_LEDS, // yeni bir aksesuar: takılı olduğu belli, hepsini yakacak kadar gönder
    }
}

impl Nzxt {
    pub fn new() -> Nzxt {
        Nzxt::with(Box::new(open_usb))
    }

    fn with(open: Box<Open>) -> Nzxt {
        Nzxt { open, state: Mutex::default() }
    }

    pub fn set_methods(&self, m: NzxtMethods) {
        self.state.lock().unwrap().methods = m;
    }

    pub fn keep_alive(self: &Arc<Self>) {
        let n = Arc::downgrade(self);
        std::thread::spawn(move || {
            while let Some(n) = n.upgrade() {
                n.refresh();
                drop(n);
                std::thread::sleep(REFRESH);
            }
        });
    }

    /// Kart açık değilse açmaz; hata olursa sonraki yazma yeniden bağlanır.
    fn refresh(&self) {
        let mut s = self.state.lock().unwrap();
        if s.port.is_some() && s.busy == Busy::No && s.refresh().is_err() {
            s.port = None;
        }
    }

    /// Denemeyi başlatır veya bitirir. Bitince motorun renkleri yeniden yazması gerekir.
    pub fn set_busy(self: &Arc<Self>, busy: Busy) {
        self.state.lock().unwrap().busy = busy;
        let n = self.clone();
        match busy {
            Busy::No => {}
            Busy::Testing => drop(std::thread::spawn(move || n.test_loop())),
            Busy::Listening => drop(std::thread::spawn(move || n.listen_loop())),
        }
    }

    /// Bütün kanalları sırayla her yöntemin kendi rengiyle yakar.
    fn test_loop(&self) {
        let mut acks = BTreeSet::new();
        for step in 0.. {
            let (method, color) = TEST[step % TEST.len()];
            let end = Instant::now() + TEST_STEP;
            loop {
                // Kart 6 kanal kullanıyor; fazladan iki kanal denemesi zararsızdır.
                for ch in 0..8 {
                    let n = if ch == ONBOARD_CHANNEL { ONBOARD_LEDS } else { HEADER_MAX_LEDS as usize };
                    // Kilit kanal başına bırakılır, yoksa arayüz bekler.
                    let r = self.run(|s| match s.busy {
                        Busy::Testing => s.write(method, ch, &vec![color; n]).map(Some),
                        _ => Ok(None),
                    });
                    match r {
                        Ok(Some(Some(ack))) => drop(acks.insert(format!("{method:?} kanal {}: {ack:02x?}", ch + 1))),
                        Ok(_) => return log_lines("fan testi", &acks),
                        Err(e) => crate::log(format!("{NAME}: fan testi: {e}")),
                    }
                }
                // Doğrudan yöntem tazelenmek isteyebilir; kalıcı yazanlar adım başına bir kez yazılır.
                std::thread::sleep(Duration::from_millis(400));
                if method == Method::Direct && Instant::now() < end {
                    continue;
                }
                break;
            }
            while Instant::now() < end && self.state.lock().unwrap().busy == Busy::Testing {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// Kartın onayları açık olan her programa gelir; NZXT CAM'in hangi komutları kullandığı böyle görülür.
    fn listen_loop(&self) {
        let mut seen = BTreeSet::new();
        let mut errors = 0;
        while self.state.lock().unwrap().busy == Busy::Listening && errors < 50 {
            let r = self.run(|s| s.wait_for(Duration::from_millis(50), |r| r[..2] != [0xFF, 0x03]));
            match r {
                Ok(Some(Some(r))) => {
                    // 2-13. baytlar kartın kimlik numarasıdır, yazılmaz.
                    let body = &r[14..r.len().min(64)];
                    let end = body.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
                    seen.insert(format!("{:02x} {:02x} .. {:02x?}", r[0], r[1], &body[..end]));
                }
                Ok(_) => {}
                Err(_) => errors += 1,
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        log_lines("dinlenen paketler", &seen);
    }

    /// Kart varsa işlemi çalıştırır. USB hatasında bağlantı bırakılır, sonraki istekte yeniden açılır.
    fn run<T>(&self, f: impl FnOnce(&mut State) -> Result<T>) -> Result<Option<T>> {
        let mut s = self.state.lock().unwrap();
        if s.port.is_none() {
            s.port = (self.open)().unwrap_or_else(|e| {
                // Birkaç saniyede bir yeniden denenir; aynı hatayı bir kez yaz.
                let e = e.to_string();
                if s.open_error != e {
                    crate::log(format!("{NAME} açılamadı: {e}"));
                    s.open_error = e;
                }
                None
            });
            s.sent = Default::default();
        }
        if s.port.is_none() {
            return Ok(None);
        }
        let r = f(&mut s);
        if r.is_err() {
            s.port = None;
        }
        r.map(Some)
    }
}

fn device(id: u32, name: String, method: Method, zones: Vec<Zone>) -> Device {
    // Yalnızca sabit renk alabilen yöntemde motor animasyon göndermez.
    let mode = if matches!(method, Method::Auto | Method::Direct) { "Direct" } else { "Static" };
    Device {
        id,
        kind: TYPE_MOTHERBOARD,
        name,
        modes: vec![Mode { name: mode.into(), flags: FLAG_PER_LED, ..Mode::default() }],
        colors: vec![Color::BLACK; zones.iter().map(Zone::color_count).sum()],
        zones,
        ..Device::default()
    }
}

impl Backend for Nzxt {
    fn devices(&self) -> Result<Vec<Device>> {
        let devs = self.run(|s| {
            if s.busy == Busy::No {
                s.find_accessories()?;
            }
            let n = ONBOARD_LEDS as u32;
            let onboard =
                Zone { name: "Kart üstü".into(), leds_min: n, leds_max: n, leds_count: n, ..Zone::default() };
            let headers = (0..HEADERS).map(|h| Zone {
                name: format!("Işık girişi {}", h + 1),
                leds_max: HEADER_MAX_LEDS,
                leds_count: s.leds(h),
                resizable: true,
                ..Zone::default()
            });
            Ok(vec![
                device(DEVICE_ID, NAME.into(), s.methods.onboard, vec![onboard]),
                device(HEADERS_ID, format!("{NAME} girişleri"), s.methods.headers, headers.collect()),
            ])
        })?;
        Ok(devs.unwrap_or_default())
    }

    fn update_leds(&self, dev: u32, colors: &[Color]) -> Result<()> {
        let done = self.run(|s| {
            if s.busy != Busy::No {
                return Ok(());
            }
            if dev == DEVICE_ID {
                return s.set_channel(s.methods.onboard, ONBOARD_CHANNEL, colors);
            }
            let mut rest = colors;
            for h in 0..HEADERS {
                let (c, r) = rest.split_at((s.leds(h) as usize).min(rest.len()));
                s.set_channel(s.methods.headers, h, c)?;
                rest = r;
            }
            Ok(())
        })?;
        done.ok_or_else(|| Error::Msg("kart USB'de görünmüyor".into()))
    }

    /// Kartta mod seçimi yok; bu çağrı "hepsini baştan yaz" demektir.
    fn update_mode(&self, dev: u32, _: usize, _: &Mode) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        let channels = if dev == DEVICE_ID { ONBOARD_CHANNEL..ONBOARD_CHANNEL + 1 } else { 0..HEADERS };
        for ch in channels {
            s.sent[ch].clear();
            s.changed[ch] = None;
        }
        Ok(())
    }

    fn resize_zone(&self, _: u32, zone: usize, size: u32) -> Result<()> {
        if let Some(m) = self.state.lock().unwrap().manual.get_mut(zone) {
            *m = (size > 0).then_some(size.min(HEADER_MAX_LEDS)); // 0: kartın bildirdiğine dön
        }
        Ok(())
    }

    fn has_acks(&self, _: u32) -> bool {
        true
    }
}

/// Sayaç taşıyan paketler günlüğü şişirmesin diye satır sayısı sınırlıdır.
fn log_lines(title: &str, lines: &BTreeSet<String>) {
    let text: String = lines.iter().take(80).map(|l| format!("\n    {l}")).collect();
    crate::log(format!("{NAME} {title}:{text}"));
}

#[cfg(windows)]
fn open_usb() -> Result<Option<Box<dyn Port>>> {
    let err = |e: hidapi::HidError| Error::Msg(e.to_string());
    let api = hidapi::HidApi::new().map_err(err)?;
    let (vid, pid) = VID_PID;
    let Some(info) = api.device_list().find(|d| (d.vendor_id(), d.product_id()) == (vid, pid)) else {
        return Ok(None);
    };
    Ok(Some(Box::new(info.open_device(&api).map_err(err)?)))
}

#[cfg(not(windows))]
fn open_usb() -> Result<Option<Box<dyn Port>>> {
    Ok(None)
}

#[cfg(windows)]
impl Port for hidapi::HidDevice {
    fn write(&mut self, p: &[u8]) -> Result<()> {
        hidapi::HidDevice::write(self, p).map(|_| ()).map_err(|e| Error::Msg(format!("USB yazma hatası: {e}")))
    }
    fn read(&mut self, buf: &mut [u8], wait: Duration) -> Result<usize> {
        let ms = wait.as_millis().max(1) as i32;
        self.read_timeout(buf, ms).map_err(|e| Error::Msg(format!("USB okuma hatası: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::Arc;

    /// Kartın davranışını kaydedilen USB trafiğindeki gibi taklit eder.
    #[derive(Default)]
    struct Board {
        written: Vec<Vec<u8>>,
        replies: VecDeque<Vec<u8>>,
        accessories: Vec<u8>,
        unplugged: bool,
        opened: usize,
        /// Açılıştan beri kendi efekti başlatılmış kanallar ve yanan ilk renkleri (G, R, B).
        ready: u8,
        lit: BTreeMap<u8, [u8; 3]>,
    }

    struct FakePort(Arc<Mutex<Board>>);

    fn packet(head: &[u8], at_14: &[u8]) -> Vec<u8> {
        let mut p = vec![0; PACKET];
        p[..head.len()].copy_from_slice(head);
        p[14..14 + at_14.len()].copy_from_slice(at_14);
        p
    }

    impl Port for FakePort {
        fn write(&mut self, p: &[u8]) -> Result<()> {
            let mut b = self.0.lock().unwrap();
            if b.unplugged {
                return Err(Error::Msg("çıkarıldı".into()));
            }
            assert_eq!(p.len(), PACKET);
            b.written.push(p.to_vec());
            match p[..2] {
                [0x2A, 0x04] => {
                    b.ready |= p[2];
                    b.lit.insert(p[2], [p[7], p[8], p[9]]);
                }
                [0x26, 0x04 | 0x14] if b.ready & p[2] != 0 => drop(b.lit.insert(p[2], [p[4], p[5], p[6]])),
                _ => {}
            }
            b.replies.push_back(packet(&[0xFF, 0x03], &[0x85, 0x05])); // araya giren durum paketi
            let reply =
                if p[0] == 0x20 { packet(&[0x21, 0x03], &b.accessories) } else { packet(&[0xFF, 0x01], &p[..2]) };
            b.replies.push_back(reply);
            Ok(())
        }
        fn read(&mut self, buf: &mut [u8], _: Duration) -> Result<usize> {
            let Some(r) = self.0.lock().unwrap().replies.pop_front() else { return Ok(0) };
            buf[..r.len()].copy_from_slice(&r);
            Ok(r.len())
        }
    }

    fn setup(accessories: &[u8]) -> (Nzxt, Arc<Mutex<Board>>) {
        let b = Arc::new(Mutex::new(Board { accessories: accessories.into(), ..Board::default() }));
        let c = b.clone();
        let open = move || {
            c.lock().unwrap().opened += 1;
            Ok(Some(Box::new(FakePort(c.clone())) as Box<dyn Port>))
        };
        (Nzxt::with(Box::new(open)), b)
    }

    fn take(b: &Mutex<Board>) -> Vec<Vec<u8>> {
        std::mem::take(&mut b.lock().unwrap().written)
    }

    const CAPTURE_RED: Color = Color::new(0xFF, 0x00, 0x50);

    /// OpenRGB #5363, Set_LED_1_from_RED_to_WHITE.pcapng içindeki 15. ve 19. paketler.
    #[test]
    fn onboard_packets_match_the_recorded_usb_traffic() {
        let (n, b) = setup(&[6]);
        n.devices().unwrap();
        take(&b);
        let mut colors = vec![CAPTURE_RED; 17];
        colors[0] = Color::WHITE;
        n.update_leds(DEVICE_ID, &colors).unwrap();

        let mut set = vec![0x26, 0x04, 0x20, 0x00, 0xFF, 0xFF, 0xFF];
        set.extend([0x00, 0xFF, 0x50].repeat(16));
        set.resize(PACKET, 0);
        let mut apply = vec![0x26, 0x06, 0x20, 0, 1, 0, 0, 0x11, 0, 0, 0x80, 0, 0x32, 0, 0, 1];
        apply.resize(PACKET, 0);
        assert_eq!(take(&b), [set, apply]);
    }

    #[test]
    fn detected_and_manual_headers_go_to_their_own_channels() {
        let mut acc = vec![6];
        acc.extend([0x13, 0x13, 0, 0, 0, 0]); // 1. girişte iki F120 RGB
        let (n, b) = setup(&acc);
        let sizes = |n: &Nzxt| n.devices().unwrap()[1].zones.iter().map(|z| z.leds_count).collect::<Vec<_>>();
        assert_eq!(sizes(&n), [36, 0, 0, 0, 0]);
        b.lock().unwrap().accessories.extend([0x77, 0, 0, 0, 0, 0]); // tanınmayan aksesuar
        assert_eq!(sizes(&n), [36, 40, 0, 0, 0]);
        b.lock().unwrap().accessories.truncate(7);
        n.resize_zone(HEADERS_ID, 3, 8).unwrap();
        n.resize_zone(HEADERS_ID, 4, 99).unwrap();
        assert_eq!(sizes(&n), [36, 0, 0, 8, 40]);

        take(&b);
        let mut c = vec![Color::BLACK; 36 + 8 + 40];
        c[36] = Color::new(1, 2, 3);
        n.update_leds(HEADERS_ID, &c).unwrap();
        let mut w = take(&b);
        w.retain(|p| p[0] == 0x26);
        let masks: Vec<u8> = w.iter().step_by(2).map(|p| p[2]).collect();
        assert_eq!(masks, [0x01, 0x08, 0x10]);
        assert_eq!(w[2][4..7], [2, 1, 3]); // G, R, B
        assert_eq!(w.iter().skip(1).step_by(2).map(|p| p[7]).collect::<Vec<_>>(), [36, 8, 40]);

        // Yalnızca değişen kanal yazılır; "baştan yaz" isteği hepsini yazar.
        c[0] = Color::WHITE;
        n.update_leds(HEADERS_ID, &c).unwrap();
        assert_eq!(take(&b).len(), 1);
        n.update_mode(HEADERS_ID, 0, &Mode::default()).unwrap();
        n.update_leds(HEADERS_ID, &c).unwrap();
        assert_eq!(take(&b).len(), 9);
    }

    /// Kullanıcının kartında fanlar bilgisayar yeniden açılınca kopmuştu.
    #[test]
    fn headers_light_up_again_after_a_power_cycle() {
        for method in [Method::Direct, Method::Buffer, Method::Effect, Method::Auto] {
            let (n, b) = setup(&[6]);
            n.set_methods(NzxtMethods { onboard: Method::Auto, headers: method });
            n.resize_zone(HEADERS_ID, 4, 40).unwrap();
            n.update_leds(HEADERS_ID, &[Color::new(1, 2, 3); 40]).unwrap();
            assert_eq!(b.lock().unwrap().lit[&0x10], [2, 1, 3], "{method:?}");
            // Elektrik gitti; kart hazırlığı unuttu, uygulama açılışta baştan yazıyor.
            let mut board = b.lock().unwrap();
            board.ready = 0;
            board.lit.clear();
            drop(board);
            n.update_mode(HEADERS_ID, 0, &Mode::default()).unwrap();
            n.update_leds(HEADERS_ID, &[Color::new(4, 5, 6); 40]).unwrap();
            assert_eq!(b.lock().unwrap().lit[&0x10], [5, 4, 6], "{method:?}");
        }
    }

    #[test]
    fn direct_color_is_refreshed_but_permanent_ones_are_not() {
        let (n, b) = setup(&[6]);
        n.set_methods(NzxtMethods { onboard: Method::Auto, headers: Method::Direct });
        n.resize_zone(HEADERS_ID, 4, 40).unwrap();
        n.update_leds(DEVICE_ID, &[Color::WHITE; 17]).unwrap();
        n.update_leds(HEADERS_ID, &[Color::WHITE; 40]).unwrap();
        take(&b);
        n.refresh();
        assert!(take(&b).is_empty());
        std::thread::sleep(REFRESH);
        n.refresh();
        let w = take(&b);
        assert_eq!((w.len(), &w[0][..4]), (1, &[0x26, 0x14, 0x10, 0x10][..]));
    }

    /// 26 04 / 26 06 kalıcı belleğe yazar; hareketli renkler oraya gitmemeli.
    #[test]
    fn animation_does_not_write_to_permanent_memory() {
        let (n, b) = setup(&[6]);
        n.devices().unwrap();
        take(&b);
        for i in 0..30 {
            n.update_leds(DEVICE_ID, &[Color::new(i, 0, 0); 17]).unwrap();
        }
        let w = take(&b);
        assert_eq!(w.iter().filter(|p| p[1] != 0x14).count(), 2); // yalnızca ilk renk
        assert_eq!(w.last().unwrap()[..7], [0x26, 0x14, 0x20, 0x20, 0, 29, 0]);
        // Yalnızca bellek veya kart efekti çalışıyorsa motor sabit renk aygıtı görür.
        n.set_methods(NzxtMethods { onboard: Method::Buffer, headers: Method::Effect });
        for d in n.devices().unwrap() {
            assert_eq!(crate::layout::pick_mode(&d).1, crate::layout::Drive::Still);
        }
    }

    /// OpenRGB'nin SendEffect2023 düzeni.
    #[test]
    fn effect_packet_layout() {
        let (n, b) = setup(&[6]);
        n.set_methods(NzxtMethods { onboard: Method::Effect, headers: Method::Auto });
        n.update_leds(DEVICE_ID, &[Color::new(1, 2, 3); 17]).unwrap();
        let p = &take(&b)[0];
        assert_eq!(p[..10], [0x2A, 0x04, 0x20, 0x20, 0, 0x32, 0, 2, 1, 3]);
        assert_eq!(p[0x37..0x3C], [0, 1, 0, 17, 3]);
    }

    #[test]
    fn test_runs_every_method_and_keeps_effects_away() {
        let (n, b) = setup(&[6]);
        let n = Arc::new(n);
        n.set_busy(Busy::Testing);
        std::thread::sleep(TEST_STEP * 2 + Duration::from_millis(600));
        n.update_leds(DEVICE_ID, &[Color::WHITE; 17]).unwrap();
        n.set_busy(Busy::No);
        std::thread::sleep(Duration::from_millis(100));
        let w = take(&b);
        for cmd in [[0x26, 0x04], [0x26, 0x14], [0x2A, 0x04]] {
            let mut masks: Vec<u8> = w.iter().filter(|p| p[..2] == cmd).map(|p| p[2]).collect();
            masks.sort();
            masks.dedup();
            assert_eq!(masks, [1, 2, 4, 8, 16, 32, 64, 128], "{cmd:02x?}");
        }
        assert!(!w.iter().any(|p| p[4..7] == [255; 3]));
        n.update_leds(DEVICE_ID, &[Color::WHITE; 17]).unwrap();
        assert_eq!(take(&b).len(), 1 + 1);
    }

    #[test]
    fn reopens_after_a_usb_error() {
        let (n, b) = setup(&[6]);
        n.devices().unwrap();
        b.lock().unwrap().unplugged = true;
        assert!(n.update_leds(DEVICE_ID, &[Color::WHITE; 17]).is_err());
        b.lock().unwrap().unplugged = false;
        n.update_leds(DEVICE_ID, &[Color::WHITE; 17]).unwrap();
        assert_eq!(b.lock().unwrap().opened, 2);
    }

    #[test]
    fn missing_board_is_not_an_error() {
        assert!(Nzxt::with(Box::new(|| Ok(None))).devices().unwrap().is_empty());
    }

    /// OpenRGB kapalıyken de anakart ve fanlar çalışır, gruplara doğru düşer.
    #[test]
    fn works_through_the_engine_without_openrgb() {
        use crate::config::{Config, Group, ZoneConf};
        let (n, b) = setup(&[6]);
        let mut cfg = Config::default();
        for g in Group::ALL {
            cfg.groups[g].scene.color1 = Color::new(255, 0, 0);
            cfg.groups[g].scene.brightness = 100;
        }
        cfg.zones.insert(format!("{NAME} girişleri#1/1"), ZoneConf { group: None, fans: 3, leds: 8 });
        let e = crate::engine::Engine::new(cfg);
        e.set_backend(Some(Arc::new(crate::hardware::Hardware { openrgb: None, board: Arc::new(n) }))).unwrap();
        let zones = e.snapshot().zones;
        assert_eq!((zones[0].group, zones[2].group), (Group::Anakart, Group::Fan));
        assert_eq!((zones[2].led_count, zones[2].segments), (24, 3));
        e.spawn();
        std::thread::sleep(Duration::from_millis(400));
        let w = take(&b);
        let last = |mask| w.iter().rev().find(|p| p[1] == 0x04 && p[0] == 0x26 && p[2] == mask).unwrap().clone();
        assert_eq!(last(0x20)[4..4 + 51], [0, 255, 0].repeat(17));
        assert_eq!(last(0x02)[4..4 + 72], [0, 255, 0].repeat(24));
    }
}
