//! OpenRGB'ye bağlanılamadığında gösterilen kurulum adımları.

use super::Window;
use super::theme::*;
use crate::core::Status;
use eframe::egui::{self, Align2, Frame, Margin, RichText, Sense, Stroke, Ui, vec2};

pub const PAWNIO_URL: &str = "https://pawnio.eu/";
pub const OPENRGB_URL: &str = "https://openrgb.org/releases.html";

impl Window {
    pub(super) fn setup_view(&mut self, ui: &mut Ui, status: &Status) {
        let d = self.core.diag();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(620.0);
                ui.add_space(20.0);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.label(RichText::new("Donanıma bağlan").font(bold(26.0)));
                    ui.label(
                        RichText::new(
                            "RGB Kontrol RAM'e ve çoğu aygıta OpenRGB üzerinden ulaşır. Kurulum tamamlanınca bağlantı kendiliğinden kurulur.",
                        )
                        .color(MUTED),
                    );
                    ui.add_space(10.0);
                    let mut n = 0;
                    if cfg!(windows) {
                        n += 1;
                        let t = "RAM ve bazı anakartlar için gereken sürücü. Kurulumdan sonra bilgisayarı yeniden başlatman istenebilir.";
                        if step(ui, n, "PawnIO sürücüsünü kur", t, d.pawnio, Some("İndirme sayfası")) {
                            self.open(PAWNIO_URL);
                        }
                    }
                    n += 1;
                    let t = "1.0 veya üstünü (.msi) seç. Kurulumda \"Install System Service\" seçeneğini işaretle; böylece her açılışta izin sormadan çalışır.";
                    let have = d.openrgb.is_some() || d.service;
                    if step(ui, n, "OpenRGB'yi kur", t, have, Some("İndirme sayfası")) {
                        self.open(OPENRGB_URL);
                    }
                    let (t, action) = if d.service_running {
                        ("OpenRGB hizmeti çalışıyor, bağlantı kuruluyor.", None)
                    } else if have {
                        ("Windows yönetici izni isteyecek; RAM'e erişim için gerekli.", Some("OpenRGB'yi başlat"))
                    } else {
                        ("Önceki adım bitince buradan başlatabilirsin.", None)
                    };
                    if step(ui, n + 1, "OpenRGB'yi başlat", t, false, action) {
                        self.core.start_openrgb();
                    }
                    ui.add_space(6.0);
                    if let Status::Offline(e) = status {
                        ui.label(RichText::new(format!("Son deneme: {e}. Birkaç saniyede bir yeniden deneniyor.")).color(MUTED));
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Donanımsız dene").clicked() {
                            self.core.set_demo(true);
                        }
                        ui.label(RichText::new("Sahte bir kasayla arayüzü gez.").color(MUTED));
                    });
                });
            });
        });
    }
}

fn step(ui: &mut Ui, n: u32, title: &str, text: &str, done: bool, action: Option<&str>) -> bool {
    let mut hit = false;
    Frame::new().fill(PANEL).corner_radius(8).inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            let p = ui.painter();
            if done {
                p.circle_filled(r.center(), 13.0, GOOD);
                let c = r.center();
                let tick = vec![c + vec2(-5.5, 0.5), c + vec2(-1.5, 4.5), c + vec2(6.0, -4.0)];
                p.add(egui::Shape::line(tick, Stroke::new(2.5, BG)));
            } else {
                p.circle_stroke(r.center(), 13.0, Stroke::new(1.5, MUTED));
                p.text(r.center(), Align2::CENTER_CENTER, n, bold(14.0), TEXT);
            }
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).font(bold(16.0)));
                ui.label(RichText::new(if done { "Kurulu." } else { text }).color(MUTED));
                if let Some(a) = action.filter(|_| !done) {
                    ui.add_space(4.0);
                    hit = ui.button(a).clicked();
                }
            });
        });
    });
    hit
}
