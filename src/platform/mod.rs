//! İşletim sistemine özgü işler: tepsi, otomatik başlatma, tanılama, OpenRGB'yi başlatma.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

/// Kurulum ekranındaki denetimlerin sonucu.
#[derive(Clone, Debug, Default)]
pub struct Diag {
    pub openrgb: Option<std::path::PathBuf>,
    pub service: bool,
    pub service_running: bool,
    pub pawnio: bool,
    /// Aynı ışıkları yöneten açık programlar.
    pub conflicts: Vec<&'static str>,
}

pub const TITLE: &str = "RGB Kontrol";
