//! Donanım olmadan denemek için sahte kasa. Hiçbir yere yazmaz.

use crate::color::Color;
use crate::openrgb::*;
use std::sync::Mutex;

pub struct Demo(Mutex<Vec<Device>>);

impl Demo {
    pub fn new() -> Demo {
        let zone =
            |name: &str, n| Zone { name: name.into(), leds_min: n, leds_max: n, leds_count: n, ..Zone::default() };
        let header = |name: &str, n| Zone { leds_min: 0, leds_max: 120, resizable: true, ..zone(name, n) };
        let dev = |id, kind, name: &str, zones| Device {
            id,
            kind,
            name: name.into(),
            modes: vec![Mode { name: "Direct".into(), flags: FLAG_PER_LED, ..Mode::default() }],
            zones,
            ..Device::default()
        };
        Demo(Mutex::new(vec![
            dev(0, TYPE_DRAM, "Demo RAM", vec![zone("Modül", 8)]),
            dev(1, TYPE_DRAM, "Demo RAM", vec![zone("Modül", 8)]),
            dev(
                2,
                TYPE_MOTHERBOARD,
                "Demo Anakart",
                vec![
                    zone("I/O kapağı", 6),
                    zone("Yonga seti", 4),
                    header("ARGB Header 1", 12),
                    header("ARGB Header 2", 0),
                ],
            ),
            dev(3, TYPE_COOLER, "Demo Fan Hub", vec![zone("Kanal 1", 12), zone("Kanal 2", 12), zone("Kanal 3", 12)]),
        ]))
    }
}

impl Backend for Demo {
    fn devices(&self) -> Result<Vec<Device>> {
        let mut devs = self.0.lock().unwrap().clone();
        for d in &mut devs {
            d.colors = vec![Color::BLACK; d.zones.iter().map(Zone::color_count).sum()];
        }
        Ok(devs)
    }
    fn update_leds(&self, _: u32, _: &[Color]) -> Result<()> {
        Ok(())
    }
    fn update_mode(&self, _: u32, _: usize, _: &Mode) -> Result<()> {
        Ok(())
    }
    fn resize_zone(&self, dev: u32, zone: usize, size: u32) -> Result<()> {
        self.0.lock().unwrap()[dev as usize].zones[zone].leds_count = size;
        Ok(())
    }
    fn has_acks(&self, _: u32) -> bool {
        true
    }
}
