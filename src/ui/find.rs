//! Fanları bulmak için kullanıcıyla yapılan denemeler.
//!
//! NZXT kartında önce hangi komutun fanı yaktığı renklerle bulunur. Sonra LED sayısı bilinmeyen
//! girişler sırayla yakılıp fanın nereye bağlı olduğu sorulur.

use super::theme::*;
use super::{Group, Snapshot, Window, notice};
use crate::config::{Method, NzxtMethods, ZoneConf};
use crate::layout::{Drive, ZoneView};
use crate::nzxt::{self, Busy};
use eframe::egui::{Button, Frame, Margin, RichText, Ui};

/// Girişte kaç LED olduğu bilinmediğinden hepsine yetecek kadar gönderilir; fazlası boşa gider.
const PROBE_LEDS: u32 = 40;

pub(super) enum Search {
    /// Her yöntem ayrı renkle yanıyor; görülen renkler (fan, anakart).
    Colors([bool; 3], [bool; 3]),
    /// NZXT CAM fanı yakarken kartın onayları dinleniyor.
    Listen,
    Headers(Headers),
}

pub(super) struct Headers {
    /// Denenecek girişler ve eski ayarları.
    left: Vec<(String, String, ZoneConf)>,
    total: usize,
    found: usize,
}

/// Doğrudan yöntem çalışıyorsa animasyon mümkündür, önce o seçilir.
fn best(seen: [bool; 3]) -> Option<Method> {
    [1, 0, 2].into_iter().find(|&i| seen[i]).map(|i| nzxt::TEST[i].0)
}

fn is_empty_header(z: &ZoneView) -> bool {
    z.group == Group::Fan && z.resizable && z.led_count == 0 && z.max_leds > 0 && z.drive != Drive::None
}

impl Window {
    pub(super) fn find_fans(&mut self, ui: &mut Ui, snap: &Snapshot) {
        match &self.search {
            None => self.offer_search(ui, snap),
            Some(Search::Colors(..)) => self.color_test(ui, snap),
            Some(Search::Listen) => self.listen(ui),
            Some(Search::Headers(_)) => self.try_headers(ui, snap),
        }
    }

    fn offer_search(&mut self, ui: &mut Ui, snap: &Snapshot) {
        let any_fan = snap.zones.iter().any(|z| z.group == Group::Fan && z.led_count > 0);
        if !snap.zones.iter().any(is_empty_header) || (any_fan && !self.show_devices) {
            return;
        }
        let t = if any_fan { "Görünmeyen fan varsa yeniden aranabilir." } else { "Fan henüz bulunamadı." };
        let mut start = false;
        notice(ui, MUTED, t, |ui| start = ui.button("Fanları bul").clicked());
        if !start {
            return;
        }
        self.error = None;
        if snap.zones.iter().any(|z| z.device.starts_with(nzxt::NAME)) {
            if self.core.diag().conflicts.contains(&"NZXT CAM") {
                self.error =
                    Some("Önce NZXT CAM'den tamamen çık (saatin yanındaki simgesi), sonra yeniden dene.".into());
                return;
            }
            self.core.set_board_busy(Busy::Testing);
            self.search = Some(Search::Colors([false; 3], [false; 3]));
        } else {
            self.start_headers(snap);
        }
    }

    fn color_test(&mut self, ui: &mut Ui, snap: &Snapshot) {
        let Some(Search::Colors(fan, board)) = &mut self.search else { return };
        let (mut done, mut cancel) = (false, false);
        card(ui, |ui| {
            ui.label(RichText::new("Fan testi").font(bold(16.0)));
            ui.label("Işıklar 2-3 saniyede bir renk değiştiriyor. 10 saniye izle, gördüğün renklerin hepsini seç.");
            for (title, seen) in [("Kasa fanı", &mut *fan), ("Anakart", &mut *board)] {
                ui.horizontal(|ui| {
                    ui.add_sized([90.0, 28.0], eframe::egui::Label::new(title));
                    for ((name, (_, color)), on) in ["Kırmızı", "Yeşil", "Mavi"].iter().zip(nzxt::TEST).zip(seen) {
                        let text = if *on { format!("{name} (gördüm)") } else { name.to_string() };
                        let mut b = Button::new(text).selected(*on);
                        if *on {
                            b = b.stroke(eframe::egui::Stroke::new(1.5, seen_color(color)));
                        }
                        if ui.add(b).clicked() {
                            *on = !*on;
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                let label = if fan.contains(&true) { "Devam" } else { "Fanda hiçbirini görmedim" };
                done = ui.button(label).clicked();
                cancel = ui.button("Vazgeç").clicked();
            });
        });
        let (fan, board) = (*fan, *board);
        if !(done || cancel) {
            return;
        }
        if cancel {
            self.core.set_board_busy(Busy::No);
            self.search = None;
            return;
        }
        crate::log(format!("fan testi cevabı (kırmızı, yeşil, mavi): fan {fan:?}, anakart {board:?}"));
        let old = self.core.config().nzxt;
        self.core.set_nzxt_methods(NzxtMethods {
            onboard: best(board).unwrap_or(old.onboard),
            headers: best(fan).unwrap_or(old.headers),
        });
        if best(fan).is_some() {
            self.core.set_board_busy(Busy::No);
            self.start_headers(snap);
        } else {
            self.core.set_board_busy(Busy::Listening);
            self.search = Some(Search::Listen);
        }
    }

    fn listen(&mut self, ui: &mut Ui) {
        let (mut done, mut cancel) = (false, false);
        card(ui, |ui| {
            ui.label(RichText::new("Fanı NZXT CAM nasıl yakıyor, ona bakalım").font(bold(16.0)));
            ui.label("1. NZXT CAM'i aç ve fanın rengini kırmızı yap, birkaç saniye bekle.");
            ui.label("2. Sonra rengi mavi yap, birkaç saniye daha bekle.");
            ui.label("3. Buraya dönüp Bitti'ye bas. Günlük kopyalanır; sohbete yapıştırman yeter.");
            ui.horizontal(|ui| {
                done = ui.button("Bitti").clicked();
                cancel = ui.button("Vazgeç").clicked();
            });
        });
        if done || cancel {
            self.core.set_board_busy(Busy::No);
            self.search = None;
        }
        if done {
            // Dinleyen iş parçacığı son satırlarını yazsın.
            std::thread::sleep(std::time::Duration::from_millis(300));
            ui.ctx().copy_text(crate::log_text());
            self.error = Some("Günlük kopyalandı. Sohbete Ctrl+V ile yapıştır.".into());
        }
    }

    fn start_headers(&mut self, snap: &Snapshot) {
        let mut left: Vec<_> = snap
            .zones
            .iter()
            .filter(|z| is_empty_header(z))
            .map(|z| (z.key.clone(), format!("{} / {}", z.device, z.name), z.conf))
            .collect();
        // NZXT kartında 3 pinli ARGB girişleri sondadır; üçüncü parti fanlar oraya takılır.
        left.reverse();
        self.search = Some(Search::Headers(Headers { total: left.len(), left, found: 0 }));
        self.probe(snap);
    }

    fn try_headers(&mut self, ui: &mut Ui, snap: &Snapshot) {
        let Some(Search::Headers(s)) = &mut self.search else { return };
        let Some((key, name, conf)) = s.left.first().cloned() else {
            self.search = None;
            return;
        };
        // Tanıma ışığı birkaç saniyede söner; cevap gelene kadar yenile.
        self.core.engine.keep_identifying(&key);
        let t = format!("{}/{}: {name}. Fanlar beyaz yanıyor mu?", s.total - s.left.len() + 1, s.total);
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
        crate::log(format!("{name}: {}", if yes { "yandı" } else { "yanmadı" }));
        s.found += yes as usize;
        s.left.remove(0);
        if !stop && !s.left.is_empty() {
            self.probe(snap);
            return;
        }
        if s.found == 0 && !stop {
            self.error = Some(
                "Hiçbir girişte fan yanmadı. Aygıtlar ve ayarlar sayfasındaki \"Günlüğü kopyala\" ile ayrıntıları gönderebilirsin."
                    .into(),
            );
        }
        self.core.engine.stop_identifying();
        self.search = None;
    }

    /// Sıradaki girişe geçici LED sayısı verir.
    fn probe(&self, snap: &Snapshot) {
        let Some(Search::Headers(s)) = &self.search else { return };
        let Some((key, _, conf)) = s.left.first() else { return };
        let max = snap.zones.iter().find(|z| z.key == *key).map_or(PROBE_LEDS, |z| z.max_leds);
        self.core.set_zone(key, ZoneConf { fans: 1, leds: PROBE_LEDS.min(max), ..*conf });
    }
}

fn seen_color(c: crate::color::Color) -> eframe::egui::Color32 {
    eframe::egui::Color32::from_rgb(c.r.max(70), c.g.max(70), c.b.max(70))
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(PANEL).corner_radius(6).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(4.0);
}
