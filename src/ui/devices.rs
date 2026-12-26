//! Aygıt listesi: hangi başlık hangi gruba ait, kaç fan ve LED bağlı.

use super::theme::*;
use super::widgets::switch;
use super::{Group, Snapshot, Window};
use crate::config::ZoneConf;
use crate::layout::{Drive, ZoneView};
use crate::platform;
use eframe::egui::{self, Align, ComboBox, DragValue, Frame, Layout, Margin, RichText, Ui};

impl Window {
    pub(super) fn devices_view(&mut self, ui: &mut Ui, snap: &Snapshot) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Aygıtlar").font(bold(20.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Yeniden tara").clicked() {
                        self.core.rescan();
                    }
                });
            });
            let t = "Hangi parçanın hangisi olduğunu bulmak için \"Yak\"a bas: o parça birkaç saniye beyaz yanar.";
            ui.label(RichText::new(t).color(MUTED));
            let mut last = usize::MAX;
            for z in snap.zones.iter() {
                if z.dev != last {
                    last = z.dev;
                    ui.add_space(8.0);
                    ui.label(RichText::new(&z.device).font(bold(15.0)));
                }
                Frame::new().fill(PANEL).corner_radius(6).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                    ui.push_id(&z.key, |ui| self.zone_row(ui, z));
                });
            }
            ui.add_space(16.0);
            ui.label(RichText::new("Ayarlar").font(bold(20.0)));
            if ui.button("Günlüğü kopyala").on_hover_text("Bir sorun olursa ayrıntıları paylaşmak için").clicked()
            {
                ui.ctx().copy_text(crate::log_text());
            }
            if platform::HAS_TRAY {
                if switch(ui, self.autostart, "Windows'la birlikte başlat", GOOD).clicked() {
                    match platform::set_autostart(!self.autostart) {
                        Ok(()) => self.autostart = platform::autostart(),
                        Err(e) => self.core.report(e),
                    }
                }
                let t = "Pencereyi kapatınca efektler sürer. Tamamen çıkmak için saatin yanındaki simgeye sağ tıkla.";
                ui.label(RichText::new(t).color(MUTED));
            } else {
                ui.label(RichText::new("Pencere kapanınca uygulama da kapanır.").color(MUTED));
            }
        });
    }

    fn zone_row(&mut self, ui: &mut Ui, z: &ZoneView) {
        ui.horizontal(|ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.label(&z.name);
                let note = match z.drive {
                    Drive::None => " (dışarıdan kontrol edilemiyor)",
                    Drive::Still => " (yalnızca sabit renk)",
                    Drive::Live => "",
                };
                ui.label(RichText::new(format!("{} LED{note}", z.led_count)).color(MUTED).size(13.0));
            });
            if z.drive == Drive::None {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Yak").clicked() {
                    self.core.engine.identify(&z.key);
                }
                let mut group = z.group;
                ComboBox::from_id_salt("grup").selected_text(group.label()).width(100.0).show_ui(ui, |ui| {
                    for g in Group::ALL {
                        ui.selectable_value(&mut group, g, g.label());
                    }
                });
                if group != z.group {
                    self.core.set_zone(&z.key, ZoneConf { group: Some(group), ..z.conf });
                }
            });
        });
        if z.group == Group::Fan && (z.resizable || z.led_count > 1) {
            self.fan_row(ui, z);
        }
    }

    fn fan_row(&mut self, ui: &mut Ui, z: &ZoneView) {
        let saved = (z.conf.fans.max(1), if z.conf.leds > 0 { z.conf.leds } else { z.led_count });
        let mut draft = self.drafts.get(&z.key).copied().unwrap_or(saved);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Fan sayısı").color(MUTED));
            ui.add(DragValue::new(&mut draft.0).range(1..=32).speed(0.05));
            if z.resizable {
                ui.add_space(8.0);
                ui.label(RichText::new("Fan başına LED").color(MUTED));
                ui.add(DragValue::new(&mut draft.1).range(0..=z.max_leds).speed(0.1));
                ui.label(RichText::new(format!("Toplam {}", draft.0 * draft.1)).color(MUTED));
            }
            let (fans, leds) = draft;
            let too_many = z.resizable && fans * leds > z.max_leds;
            let ok = (fans, leds) != saved && !too_many && (!z.resizable || leds > 0);
            if ui.add_enabled(ok, egui::Button::new("Uygula")).clicked() {
                let leds = if z.resizable { leds } else { 0 };
                self.core.set_zone(&z.key, ZoneConf { fans, leds, ..z.conf });
                self.drafts.remove(&z.key);
            } else {
                self.drafts.insert(z.key.clone(), draft);
            }
            if too_many {
                ui.label(RichText::new(format!("En fazla {}", z.max_leds)).color(WARN));
            }
        });
        if z.resizable && z.led_count == 0 {
            let t = "Fan kutusunda veya ürün sayfasında yazar; bilmiyorsan 8, 12 veya 16 dene.";
            ui.label(RichText::new(t).color(MUTED).size(13.0));
        }
    }
}
