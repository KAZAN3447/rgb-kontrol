//! RGB Kontrol: RAM, anakart ve kasa fanı ışıklarını tek yerden yönetir.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod color;
mod config;
mod core;
mod demo;
mod effects;
mod engine;
mod hardware;
mod layout;
mod nzxt;
mod openrgb;
mod platform;
mod ui;
mod worker;

use eframe::egui::{IconData, ViewportBuilder};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const HELP: &str = "RGB Kontrol

  --arkaplan               pencere açmadan başlat
  --demo                   sahte aygıtlarla başlat
  --sunucu ADRES:PORT      OpenRGB sunucusu (varsayılan 127.0.0.1:6742)
  --ayar-klasoru KLASÖR    ayarların tutulacağı klasör";

static LOG: Mutex<Option<File>> = Mutex::new(None);
static LOG_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn log(m: impl AsRef<str>) {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    match LOG.lock().unwrap().as_mut() {
        Some(f) => drop(writeln!(f, "{t} {}", m.as_ref())),
        None => eprintln!("{}", m.as_ref()),
    }
}

/// Günlüğün tamamı; kullanıcı panoya kopyalayabilsin diye.
pub fn log_text() -> String {
    let path = LOG_PATH.lock().unwrap().clone();
    path.and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default()
}

/// Pencere ve tepsi simgesi (RGBA, genişlik, yükseklik).
pub fn icon() -> (Vec<u8>, u32, u32) {
    let i = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    (i.rgba, i.width, i.height)
}

#[derive(Default)]
struct Args {
    background: bool,
    demo: bool,
    server: Option<String>,
    dir: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or(format!("{arg} bir değer ister"));
        match arg.as_str() {
            "--arkaplan" => a.background = true,
            "--demo" => a.demo = true,
            "--sunucu" => a.server = Some(value()?),
            "--ayar-klasoru" => a.dir = Some(value()?.into()),
            "--yardim" | "--help" | "-h" => return Err(HELP.into()),
            _ => return Err(format!("Bilinmeyen seçenek: {arg}\n\n{HELP}")),
        }
    }
    Ok(a)
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    if !platform::first_instance() {
        platform::show_window();
        return Ok(());
    }
    let dir = match args.dir {
        Some(d) => d,
        None => platform::config_dir().ok_or("ayar klasörü bulunamadı")?.join("RGBKontrol"),
    };
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let log_path = dir.join("gunluk.txt");
    *LOG.lock().unwrap() = File::create(&log_path).ok();
    *LOG_PATH.lock().unwrap() = Some(log_path);
    log(concat!("RGB Kontrol ", env!("CARGO_PKG_VERSION")));

    let path = dir.join("ayarlar.json");
    let (cfg, warning) = config::Config::load(&path);
    if let Some(w) = warning {
        log(format!("ayarlar okunamadı, varsayılanlar kullanılıyor: {w}"));
    }
    let core = core::Core::start(cfg, args.server, path, args.demo);
    platform::start_tray(core.clone());
    if args.background {
        platform::wait_for_open();
    }
    loop {
        open_window(core.clone())?;
        if !platform::HAS_TRAY {
            core.shutdown();
            return Ok(());
        }
        // Pencere kapandı ama efektler sürüyor; çıkış tepsi menüsünden yapılır.
        platform::discard_open();
        platform::wait_for_open();
    }
}

fn open_window(core: Arc<core::Core>) -> Result<(), String> {
    let (rgba, width, height) = icon();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(platform::TITLE)
            .with_inner_size([1180.0, 800.0])
            .with_min_inner_size([920.0, 620.0])
            .with_icon(IconData { rgba, width, height }),
        ..Default::default()
    };
    eframe::run_native(platform::TITLE, options, Box::new(|cc| Ok(Box::new(ui::Window::new(cc, core)))))
        .map_err(|e| format!("pencere açılamadı: {e}"))
}

fn main() {
    if let Err(e) = run() {
        log(&e);
        platform::show_error(&e);
        std::process::exit(1);
    }
}
