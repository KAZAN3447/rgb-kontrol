//! LED sayısı bilinmeyen girişleri sırayla yakıp fanın nereye bağlı olduğunu kullanıcıya sorar.

use super::theme::*;
use super::{Group, Snapshot, Window, notice};
use crate::config::ZoneConf;
use crate::layout::{Drive, ZoneView};
use eframe::egui::Ui;

/// Girişte kaç LED olduğu bilinmediğinden hepsine yetecek kadar gönderilir; fazlası boşa gider.
const PROBE_LEDS: u32 = 40;

pub(super) struct Search {
    /// Denenecek girişler ve eski ayarları.
    left: Vec<(String, String, ZoneConf)>,
    total: usize,
    found: usize,
}

fn is_empty_header(z: &ZoneView) -> bool {
    z.group == Group::Fan && z.resizable && z.led_count == 0 && z.max_leds > 0 && z.drive != Drive::None
}

impl Window {
    pub(super) fn find_fans(&mut self, ui: &mut Ui, snap: &Snapshot) {
        if self.search.is_none() {
            let left: Vec<_> = snap
                .zones
                .iter()
                .filter(|z| is_empty_header(z))
                .map(|z| (z.key.clone(), format!("{} / {}", z.device, z.name), z.conf))
                .collect();
            let any_fan = snap.zones.iter().any(|z| z.group == Group::Fan && z.led_count > 0);
            if left.is_empty() || (any_fan && !self.show_devices) {
                return;
            }
            let t = if any_fan {
                "Görünmeyen fan varsa boş girişler sırayla denenebilir."
            } else {
                "Fan bulunamadı. Girişler sırayla yakılıp fanın hangisine bağlı olduğu bulunabilir."
            };
            let mut start = false;
            notice(ui, MUTED, t, |ui| start = ui.button("Fanları bul").clicked());
            if start {
                self.error = None;
                self.search = Some(Search { total: left.len(), left, found: 0 });
                self.probe(snap);
            }
            return;
        }

        let Some(s) = &self.search else { return };
        let Some((key, name, conf)) = s.left.first().cloned() else { return };
        // Tanıma ışığı birkaç saniyede söner; cevap gelene kadar yenile.
        self.core.engine.keep_identifying(&key);
        let t = format!("{}/{}: {name}. Fanlardan biri beyaz yanıp sönüyor mu?", s.total - s.left.len() + 1, s.total);
        let (mut yes, mut no, mut stop) = (false, false, false);
        notice(ui, WARN, &t, |ui| {
            stop = ui.button("Bitir").clicked();
            no = ui.button("Yanmadı").clicked();
            yes = ui.button("Yandı").clicked();
        });
        if !(yes || no || stop) {
            return;
        }
        if !yes {
            self.core.set_zone(&key, conf);
        }
        let s = self.search.as_mut().unwrap();
        s.found += yes as usize;
        s.left.remove(0);
        if !stop && !s.left.is_empty() {
            self.probe(snap);
            return;
        }
        self.core.engine.stop_identifying();
        if s.found == 0 && !stop {
            self.error = Some(
                "Hiçbir girişte fan yanmadı. Fanların ışık kablosu anakarta bağlı olmayabilir; kasadaki bir kumandaya veya düğmeye gidiyorsa programla yönetilemez."
                    .into(),
            );
        }
        self.search = None;
    }

    /// Sıradaki girişe geçici LED sayısı verir.
    fn probe(&self, snap: &Snapshot) {
        let Some((key, _, conf)) = self.search.as_ref().and_then(|s| s.left.first()) else { return };
        let max = snap.zones.iter().find(|z| z.key == *key).map_or(PROBE_LEDS, |z| z.max_leds);
        self.core.set_zone(key, ZoneConf { fans: 1, leds: PROBE_LEDS.min(max), ..*conf });
    }
}
