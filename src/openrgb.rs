//! OpenRGB SDK sunucusuyla konuşan TCP istemcisi.
//! Protokol: OpenRGB deposundaki Documentation/OpenRGBSDK.md (sürüm 1-6).

use crate::color::Color;
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{fmt, thread};

/// İstemcinin bildiği en yüksek SDK protokol sürümü (OpenRGB 1.0+).
pub const MAX_PROTOCOL: u32 = 6;

const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
const ACK_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_PACKET: usize = 16 << 20;

const PKT_COUNT: u32 = 0;
const PKT_DATA: u32 = 1;
const PKT_ACK: u32 = 10;
const PKT_VERSION: u32 = 40;
const PKT_CLIENT_NAME: u32 = 50;
const PKT_SERVER_NAME: u32 = 51;
const PKT_LIST_UPDATED: u32 = 100;
const PKT_RESCAN: u32 = 140;
const PKT_RESIZE: u32 = 1000;
const PKT_LEDS: u32 = 1050;
const PKT_MODE: u32 = 1101;
const PKT_SIGNAL: u32 = 1150;

// Aygıt türleri (RGBControllerInterface.h sırasıyla).
pub const TYPE_MOTHERBOARD: i32 = 0;
pub const TYPE_DRAM: i32 = 1;
pub const TYPE_COOLER: i32 = 3;
pub const TYPE_LEDSTRIP: i32 = 4;
pub const TYPE_CASE: i32 = 15;

pub const FLAG_BRIGHTNESS: u32 = 1 << 4;
pub const FLAG_PER_LED: u32 = 1 << 5;
pub const FLAG_MODE_SPECIFIC: u32 = 1 << 6;
pub const COLORS_PER_LED: u32 = 1;
pub const COLORS_MODE_SPECIFIC: u32 = 2;
const ZONE_EFFECTS_ONLY: u32 = 1;
const ZONE_RESIZABLE: u32 = 1 << 1;

#[derive(Debug)]
pub enum Error {
    Closed,
    Msg(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Closed => f.write_str("OpenRGB bağlantısı kapandı"),
            Error::Msg(m) => f.write_str(m),
        }
    }
}

fn msg<T>(m: impl Into<String>) -> Result<T> {
    Err(Error::Msg(m.into()))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mode {
    pub name: String,
    pub value: i32,
    pub flags: u32,
    pub speed_min: u32,
    pub speed_max: u32,
    pub brightness_min: u32,
    pub brightness_max: u32,
    pub colors_min: u32,
    pub colors_max: u32,
    pub speed: u32,
    pub brightness: u32,
    pub direction: u32,
    pub color_mode: u32,
    pub colors: Vec<Color>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zone {
    pub name: String,
    pub leds_min: u32,
    pub leds_max: u32,
    pub leds_count: u32,
    pub resizable: bool,
    /// LED sayısı yalnızca kartın kendi efektleri için; dışarıdan tek renk alır.
    pub effects_only: bool,
}

impl Zone {
    /// Bölgenin aygıtın renk dizisinde kapladığı yer.
    pub fn color_count(&self) -> usize {
        if self.effects_only { self.leds_count.min(1) as usize } else { self.leds_count as usize }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub id: u32,
    pub kind: i32,
    pub name: String,
    pub active_mode: i32,
    pub modes: Vec<Mode>,
    pub zones: Vec<Zone>,
    pub colors: Vec<Color>,
}

/// Motorun gördüğü donanım kaynağı: gerçek sunucu veya demo.
pub trait Backend: Send + Sync {
    fn devices(&self) -> Result<Vec<Device>>;
    fn update_leds(&self, dev: u32, colors: &[Color]) -> Result<()>;
    fn update_mode(&self, dev: u32, idx: usize, mode: &Mode) -> Result<()>;
    fn resize_zone(&self, dev: u32, zone: usize, size: u32) -> Result<()>;
    /// Sunucu her komutu onaylıyorsa kareler donanımın hızına göre gönderilebilir.
    fn has_acks(&self) -> bool;
}

// ---- Paket okuma ve yazma ----

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.0.len() {
            return msg("paket beklenenden kısa");
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u16(&mut self) -> Result<usize> {
        let p = self.take(2)?;
        Ok(u16::from_le_bytes([p[0], p[1]]) as usize)
    }
    fn u32(&mut self) -> Result<u32> {
        let p = self.take(4)?;
        Ok(u32::from_le_bytes([p[0], p[1], p[2], p[3]]))
    }
    fn blob(&mut self) -> Result<&'a [u8]> {
        let n = self.u16()?;
        self.take(n)
    }
    fn str(&mut self) -> Result<String> {
        Ok(cstr(self.blob()?))
    }
    fn colors(&mut self) -> Result<Vec<Color>> {
        let n = self.u16()?;
        Ok(self.take(n * 4)?.chunks_exact(4).map(|c| Color::new(c[0], c[1], c[2])).collect())
    }

    fn mode(&mut self, ver: u32) -> Result<Mode> {
        let mut m = Mode { name: self.str()?, ..Mode::default() };
        if ver < 6 {
            m.value = self.u32()? as i32;
        }
        m.flags = self.u32()?;
        m.speed_min = self.u32()?;
        m.speed_max = self.u32()?;
        if ver >= 3 {
            m.brightness_min = self.u32()?;
            m.brightness_max = self.u32()?;
        }
        m.colors_min = self.u32()?;
        m.colors_max = self.u32()?;
        m.speed = self.u32()?;
        if ver >= 3 {
            m.brightness = self.u32()?;
        }
        m.direction = self.u32()?;
        m.color_mode = self.u32()?;
        m.colors = self.colors()?;
        Ok(m)
    }

    fn zone(&mut self, ver: u32) -> Result<Zone> {
        let name = self.str()?;
        self.u32()?; // tür
        let mut z = Zone { name, ..Zone::default() };
        z.leds_min = self.u32()?;
        z.leds_max = self.u32()?;
        z.leds_count = self.u32()?;
        z.resizable = z.leds_min != z.leds_max;
        self.blob()?; // matris haritası
        if ver >= 4 {
            for _ in 0..self.u16()? {
                self.blob()?; // parça adı
                self.take(12)?; // tür, başlangıç, adet
                if ver >= 6 {
                    self.blob()?;
                    self.take(4)?;
                }
            }
        }
        if ver >= 5 {
            // Yeni sunucular bayraksız bölgede boyut isteğini sessizce yok sayar.
            let flags = self.u32()?;
            z.effects_only = flags & ZONE_EFFECTS_ONLY != 0;
            z.resizable = flags & (ZONE_RESIZABLE | ZONE_EFFECTS_ONLY) != 0;
        }
        if ver >= 6 {
            self.u32()?; // etkin bölge modu
            for _ in 0..self.u16()? {
                self.mode(ver)?;
            }
            let shown = self.str()?;
            if !shown.is_empty() {
                z.name = shown;
            }
        }
        Ok(z)
    }

    fn device(&mut self, ver: u32) -> Result<Device> {
        self.u32()?; // data_size
        let mut d = Device { kind: self.u32()? as i32, name: self.str()?, ..Device::default() };
        // üretici (sürüm 1+), açıklama, sürüm, seri no, konum
        for _ in 0..if ver >= 1 { 5 } else { 4 } {
            self.blob()?;
        }
        let modes = self.u16()?;
        d.active_mode = self.u32()? as i32;
        for _ in 0..modes {
            d.modes.push(self.mode(ver)?);
        }
        for _ in 0..self.u16()? {
            d.zones.push(self.zone(ver)?);
        }
        for _ in 0..self.u16()? {
            self.blob()?; // LED adı
            if ver < 6 {
                self.u32()?;
            }
        }
        d.colors = self.colors()?;
        Ok(d) // kalan alanlar kullanılmıyor
    }
}

fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

fn words(vs: &[u32]) -> Vec<u8> {
    vs.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn put_colors(b: &mut Vec<u8>, cs: &[Color]) {
    b.extend((cs.len() as u16).to_le_bytes());
    cs.iter().for_each(|c| b.extend([c.r, c.g, c.b, 0]));
}

fn encode_leds(cs: &[Color]) -> Vec<u8> {
    let mut b = vec![0; 4];
    put_colors(&mut b, cs);
    let n = b.len() as u32;
    b[..4].copy_from_slice(&n.to_le_bytes());
    b
}

fn encode_mode(idx: usize, m: &Mode, ver: u32) -> Vec<u8> {
    let mut b = words(&[0, idx as u32]);
    b.extend((m.name.len() as u16 + 1).to_le_bytes());
    b.extend(m.name.as_bytes());
    b.push(0);
    if ver < 6 {
        b.extend(m.value.to_le_bytes());
    }
    b.extend(words(&[m.flags, m.speed_min, m.speed_max]));
    if ver >= 3 {
        b.extend(words(&[m.brightness_min, m.brightness_max]));
    }
    b.extend(words(&[m.colors_min, m.colors_max, m.speed]));
    if ver >= 3 {
        b.extend(words(&[m.brightness]));
    }
    b.extend(words(&[m.direction, m.color_mode]));
    put_colors(&mut b, &m.colors);
    let n = b.len() as u32;
    b[..4].copy_from_slice(&n.to_le_bytes());
    b
}

// ---- Bağlantı ----

type Key = (u32, u32); // aygıt, paket

#[derive(Default)]
struct Pending {
    closed: bool,
    server: String,
    next_ticket: u64,
    acks: HashMap<Key, VecDeque<(u64, Sender<u32>)>>,
    replies: HashMap<Key, Sender<Vec<u8>>>,
}

struct Shared {
    pending: Mutex<Pending>,
    changed: AtomicBool,
}

pub struct Client {
    writer: Mutex<TcpStream>,
    request: Mutex<()>, // aynı anda tek istek/yanıt
    version: AtomicU32,
    shared: Arc<Shared>,
}

impl Client {
    /// Bağlanır, protokol sürümünde anlaşır ve istemci adını bildirir.
    pub fn connect(addr: &str, name: &str, timeout: Duration) -> Result<Client> {
        Client::connect_as(addr, name, timeout, MAX_PROTOCOL)
    }

    fn connect_as(addr: &str, name: &str, timeout: Duration, max: u32) -> Result<Client> {
        let sock = addr.to_socket_addrs().ok().and_then(|mut a| a.next());
        let Some(sock) = sock else {
            return msg(format!("geçersiz sunucu adresi: {addr}"));
        };
        let Ok(stream) = TcpStream::connect_timeout(&sock, timeout) else {
            return msg("OpenRGB sunucusu çalışmıyor");
        };
        let io = |e: std::io::Error| Error::Msg(e.to_string());
        stream.set_nodelay(true).map_err(io)?;
        stream.set_write_timeout(Some(REPLY_TIMEOUT)).map_err(io)?;
        let reader = stream.try_clone().map_err(io)?;
        let shared = Arc::new(Shared { pending: Mutex::default(), changed: AtomicBool::new(false) });
        let c = Client {
            writer: Mutex::new(stream),
            request: Mutex::new(()),
            version: AtomicU32::new(0),
            shared: shared.clone(),
        };
        thread::spawn(move || {
            read_loop(reader, &shared);
            // Bekleyen kanalları düşürmek, bekleyenleri Closed ile uyandırır.
            let mut p = shared.pending.lock().unwrap();
            p.closed = true;
            p.acks.clear();
            p.replies.clear();
        });
        let b = c.request(0, PKT_VERSION, &words(&[max]))?;
        c.version.store(Reader(&b).u32()?.min(max), SeqCst);
        c.write(0, PKT_CLIENT_NAME, &[name.as_bytes(), &[0]].concat())?;
        Ok(c)
    }

    pub fn protocol(&self) -> u32 {
        self.version.load(SeqCst)
    }

    /// Sunucu kendini tanıttıysa (OpenRGB 1.0+) onun adı.
    pub fn server_name(&self) -> String {
        let p = self.shared.pending.lock().unwrap();
        if p.server.is_empty() { "OpenRGB".into() } else { p.server.clone() }
    }

    /// Aygıt listesi veya bir aygıtın yapısı değiştiyse bir kez true döner.
    pub fn take_changed(&self) -> bool {
        self.shared.changed.swap(false, SeqCst)
    }

    pub fn is_closed(&self) -> bool {
        self.shared.pending.lock().unwrap().closed
    }

    pub fn close(&self) {
        let _ = self.writer.lock().unwrap().shutdown(Shutdown::Both);
    }

    /// Uzun sürebildiği için onay beklemez; bitince take_changed tetiklenir.
    pub fn rescan(&self) -> Result<()> {
        self.write(0, PKT_RESCAN, &[])
    }

    fn write(&self, dev: u32, pkt: u32, data: &[u8]) -> Result<()> {
        let mut b = Vec::with_capacity(16 + data.len());
        b.extend(b"ORGB");
        b.extend(words(&[dev, pkt, data.len() as u32]));
        b.extend(data);
        let mut w = self.writer.lock().unwrap();
        if w.write_all(&b).is_err() {
            let _ = w.shutdown(Shutdown::Both);
            return Err(Error::Closed);
        }
        Ok(())
    }

    fn request(&self, dev: u32, pkt: u32, data: &[u8]) -> Result<Vec<u8>> {
        let _one = self.request.lock().unwrap();
        let (tx, rx) = channel();
        {
            let mut p = self.shared.pending.lock().unwrap();
            if p.closed {
                return Err(Error::Closed);
            }
            p.replies.insert((dev, pkt), tx);
        }
        self.write(dev, pkt, data)?;
        match rx.recv_timeout(REPLY_TIMEOUT) {
            Ok(b) => Ok(b),
            Err(RecvTimeoutError::Disconnected) => Err(Error::Closed),
            Err(RecvTimeoutError::Timeout) => {
                self.shared.pending.lock().unwrap().replies.remove(&(dev, pkt));
                msg("OpenRGB yanıt vermedi (0.5 veya üstü sürüm gerekir)")
            }
        }
    }

    /// Komutu yollar; sunucu destekliyorsa donanım işini bitirene kadar bekler.
    fn command(&self, dev: u32, pkt: u32, data: &[u8]) -> Result<()> {
        if !self.has_acks() {
            return self.write(dev, pkt, data);
        }
        let (tx, rx) = channel();
        let ticket = {
            let mut p = self.shared.pending.lock().unwrap();
            if p.closed {
                return Err(Error::Closed);
            }
            p.next_ticket += 1;
            let t = p.next_ticket;
            p.acks.entry((dev, pkt)).or_default().push_back((t, tx));
            t
        };
        self.write(dev, pkt, data)?;
        match rx.recv_timeout(ACK_TIMEOUT) {
            Ok(0) => Ok(()),
            Ok(st) => msg(format!("OpenRGB komutu reddetti (paket {pkt}, durum {st})")),
            Err(RecvTimeoutError::Disconnected) => Err(Error::Closed),
            Err(RecvTimeoutError::Timeout) => {
                if let Some(q) = self.shared.pending.lock().unwrap().acks.get_mut(&(dev, pkt)) {
                    q.retain(|(t, _)| *t != ticket);
                }
                msg(format!("aygıt zamanında yanıt vermedi (paket {pkt})"))
            }
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.close();
    }
}

fn read_loop(mut s: TcpStream, shared: &Shared) {
    let mut h = [0u8; 16];
    loop {
        if s.read_exact(&mut h).is_err() || &h[..4] != b"ORGB" {
            return;
        }
        let w = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
        let (dev, pkt, size) = (w(4), w(8), w(12) as usize);
        if size > MAX_PACKET {
            return;
        }
        let mut data = vec![0; size];
        if s.read_exact(&mut data).is_err() {
            return;
        }
        let mut r = Reader(&data);
        match pkt {
            PKT_ACK => {
                if let (Ok(acked), Ok(status)) = (r.u32(), r.u32()) {
                    let mut p = shared.pending.lock().unwrap();
                    if let Some((_, tx)) = p.acks.get_mut(&(dev, acked)).and_then(|q| q.pop_front()) {
                        let _ = tx.send(status);
                    }
                }
            }
            PKT_SERVER_NAME => shared.pending.lock().unwrap().server = cstr(&data),
            PKT_LIST_UPDATED => shared.changed.store(true, SeqCst),
            // 0-2: UpdateLEDs / UpdateMode / SaveMode; bunları zaten biz üretiyoruz.
            PKT_SIGNAL => {
                if matches!((r.u32(), r.u32()), (Ok(_), Ok(reason)) if reason > 2) {
                    shared.changed.store(true, SeqCst);
                }
            }
            _ => {
                let tx = shared.pending.lock().unwrap().replies.remove(&(dev, pkt));
                if let Some(tx) = tx {
                    let _ = tx.send(data);
                }
            }
        }
    }
}

impl Backend for Client {
    fn devices(&self) -> Result<Vec<Device>> {
        let ver = self.protocol();
        let b = self.request(0, PKT_COUNT, &[])?;
        let mut r = Reader(&b);
        let n = r.u32()?;
        let mut out = Vec::new();
        for i in 0..n {
            let id = if ver >= 6 { r.u32()? } else { i };
            let req = if ver >= 1 { words(&[ver]) } else { vec![] };
            let b = self.request(id, PKT_DATA, &req)?;
            let mut d = Reader(&b).device(ver)?;
            d.id = id;
            out.push(d);
        }
        Ok(out)
    }

    fn update_leds(&self, dev: u32, colors: &[Color]) -> Result<()> {
        self.command(dev, PKT_LEDS, &encode_leds(colors))
    }

    fn update_mode(&self, dev: u32, idx: usize, m: &Mode) -> Result<()> {
        self.command(dev, PKT_MODE, &encode_mode(idx, m, self.protocol()))
    }

    fn resize_zone(&self, dev: u32, zone: usize, size: u32) -> Result<()> {
        self.command(dev, PKT_RESIZE, &words(&[zone as u32, size]))
    }

    fn has_acks(&self) -> bool {
        self.protocol() >= 6
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_mode() -> Mode {
        Mode {
            name: "Direct".into(),
            value: 7,
            flags: FLAG_PER_LED | FLAG_BRIGHTNESS,
            speed_min: 1,
            speed_max: 9,
            brightness_min: 0,
            brightness_max: 100,
            colors_min: 1,
            colors_max: 2,
            speed: 5,
            brightness: 60,
            direction: 1,
            color_mode: COLORS_PER_LED,
            colors: vec![Color::new(1, 2, 3)],
        }
    }

    #[test]
    fn mode_round_trips_in_every_protocol() {
        for ver in 1..=MAX_PROTOCOL {
            let b = encode_mode(4, &sample_mode(), ver);
            let mut r = Reader(&b);
            assert_eq!(r.u32().unwrap() as usize, b.len());
            assert_eq!(r.u32().unwrap(), 4);
            let mut want = sample_mode();
            if ver >= 6 {
                want.value = 0;
            }
            if ver < 3 {
                (want.brightness_min, want.brightness_max, want.brightness) = (0, 0, 0);
            }
            assert_eq!(r.mode(ver).unwrap(), want);
            assert!(r.0.is_empty());
        }
    }

    /// Gerçek sunucu bütün protokol sürümlerinde aynı kasayı anlatmalı.
    #[test]
    #[ignore]
    fn real_server_speaks_every_protocol() {
        let addr = std::env::var("RGBK_TEST_SERVER").expect("RGBK_TEST_SERVER");
        let read = |v| {
            let c = Client::connect_as(&addr, "test", Duration::from_secs(2), v).unwrap();
            assert_eq!(c.protocol(), v);
            let ds = c.devices().unwrap();
            for d in &ds {
                c.update_leds(d.id, &vec![Color::new(9, 9, v as u8); d.colors.len()]).unwrap();
            }
            thread::sleep(Duration::from_millis(300));
            let ds = c.devices().unwrap();
            assert!(ds.iter().all(|d| d.colors.iter().all(|c| *c == Color::new(9, 9, v as u8))));
            ds.into_iter().map(|d| (d.name, d.kind, d.modes.len(), d.zones, d.colors.len())).collect::<Vec<_>>()
        };
        let want = read(MAX_PROTOCOL);
        assert!(!want.is_empty());
        (1..MAX_PROTOCOL).for_each(|v| assert_eq!(read(v), want, "protokol {v}"));
    }

    #[test]
    fn led_packet_layout() {
        let b = encode_leds(&[Color::new(255, 128, 1)]);
        assert_eq!(b, [10, 0, 0, 0, 1, 0, 255, 128, 1, 0]);
    }

    #[test]
    fn truncated_device_is_an_error_not_a_panic() {
        let junk = [40, 0, 0, 0, 1, 0, 0, 0, 255, 255, b'a'];
        assert!(Reader(&junk).device(6).is_err());
    }
}
