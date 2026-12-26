//! OpenRGB'nin bulduğu aygıtlarla doğrudan sürülen anakartı tek kaynakta birleştirir.

use crate::color::Color;
use crate::nzxt::{self, Nzxt};
use crate::openrgb::*;
use std::sync::Arc;

pub struct Hardware {
    pub openrgb: Option<Arc<dyn Backend>>,
    pub board: Arc<Nzxt>,
}

impl Hardware {
    fn owner(&self, dev: u32) -> Result<&dyn Backend> {
        if dev >= nzxt::DEVICE_ID {
            return Ok(&*self.board);
        }
        self.openrgb.as_deref().ok_or(Error::Closed)
    }
}

impl Backend for Hardware {
    fn devices(&self) -> Result<Vec<Device>> {
        let mut out = match &self.openrgb {
            Some(o) => o.devices()?,
            None => vec![],
        };
        // İleride OpenRGB bu kartı tanırsa iki yerden yazma.
        if !out.iter().any(|d| d.name.contains("N9 X870E")) {
            // Kart açılamasa da OpenRGB aygıtları çalışmaya devam etmeli.
            match self.board.devices() {
                Ok(d) => out.extend(d),
                Err(e) => crate::log(format!("{}: {e}", nzxt::NAME)),
            }
        }
        Ok(out)
    }
    fn update_leds(&self, dev: u32, colors: &[Color]) -> Result<()> {
        self.owner(dev)?.update_leds(dev, colors)
    }
    fn update_mode(&self, dev: u32, idx: usize, mode: &Mode) -> Result<()> {
        self.owner(dev)?.update_mode(dev, idx, mode)
    }
    fn resize_zone(&self, dev: u32, zone: usize, size: u32) -> Result<()> {
        self.owner(dev)?.resize_zone(dev, zone, size)
    }
    fn has_acks(&self, dev: u32) -> bool {
        self.owner(dev).is_ok_and(|b| b.has_acks(dev))
    }
}
