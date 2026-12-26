//! Linux: tepsi yok, pencere kapanınca uygulama kapanır.

use super::Diag;
use crate::core::Core;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

pub const HAS_TRAY: bool = false;

pub fn diagnose() -> Diag {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let openrgb = std::env::split_paths(&path).map(|d| d.join("openrgb")).find(|p| p.is_file());
    Diag { openrgb, ..Diag::default() }
}

pub fn start_openrgb(d: &Diag) -> Result<(), String> {
    let p = d.openrgb.as_ref().ok_or("openrgb komutu bulunamadı")?;
    let mut child = Command::new(p).args(["--server", "--startminimized"]).spawn().map_err(|e| e.to_string())?;
    let _ = child.wait();
    Ok(())
}

pub fn open_url(url: &str) -> Result<(), String> {
    Command::new("xdg-open").arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn config_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    base.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))
}

pub fn first_instance() -> bool {
    true
}
pub fn wait_for_open() {}
pub fn discard_open() {}
pub fn show_window() {}
pub fn start_tray(_: Arc<Core>) {}
pub fn autostart() -> bool {
    false
}
pub fn set_autostart(_: bool) -> Result<(), String> {
    Err("yalnızca Windows'ta desteklenir".into())
}
pub fn show_error(m: &str) {
    eprintln!("{m}");
}
