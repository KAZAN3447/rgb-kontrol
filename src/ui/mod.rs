//! Ana pencere.

mod devices;
mod find;
mod setup;
mod stage;
mod theme;
mod widgets;

use crate::color::Color;
use crate::config::{Effect, Group, Groups, Scene};
use crate::core::{Core, Status};
use crate::effects::{Led, color_at, cycles_per_sec};
use crate::engine::Snapshot;
use crate::platform;
use eframe::egui::ecolor::{hsv_from_rgb, rgb_from_hsv};
use eframe::egui::{self, Align, Color32, Frame, Key, Layout, Margin, RichText, TextEdit, Ui};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use theme::*;
use widgets::*;

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    All,
    One(Group),
}

const SWATCHES: [(Color, &str); 11] = [
    (Color::new(255, 0, 0), "Kırmızı"),
    (Color::new(255, 90, 0), "Turuncu"),
    (Color::new(255, 180, 0), "Sarı"),
    (Color::new(60, 255, 0), "Yeşil"),
    (Color::new(0, 255, 140), "Su yeşili"),
    (Color::new(0, 213, 255), "Camgöbeği"),
    (Color::new(0, 60, 255), "Mavi"),
    (Color::new(130, 0, 255), "Mor"),
    (Color::new(255, 0, 140), "Pembe"),
    (Color::new(255, 255, 255), "Beyaz"),
    (Color::new(0, 0, 0), "Kapalı"),
];

/// Ekranda görünen (sRGB) değerlerle ton, doygunluk, açıklık. Hepsi 0-1.
#[derive(Clone, Copy, Default)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}

impl Hsv {
    fn of(c: Color) -> Hsv {
        let (h, s, v) = hsv_from_rgb([c.r, c.g, c.b].map(|x| x as f32 / 255.0));
        Hsv { h, s, v }
    }
    fn color(self) -> Color {
        let [r, g, b] = rgb_from_hsv((self.h, self.s, self.v)).map(|x| (x * 255.0).round() as u8);
        Color::new(r, g, b)
    }
}

/// Uyarılarda düğmelere ayrılan genişlik.
const NOTICE_ACTIONS: f32 = 250.0;

pub struct Window {
    core: Arc<Core>,
    scope: Scope,
    show_devices: bool,
    show_setup: bool,
    second: bool, // düzenlenen renk
    /// Gri ve siyahta kaybolan ton/doygunluk bilgisi burada yaşar.
    hsv: Hsv,
    hsv_of: Color,
    hex: String,
    profile_name: Option<String>,
    error: Option<String>,
    drafts: HashMap<String, (u32, u32)>,
    autostart: bool,
    search: Option<find::Search>,
}

impl Window {
    pub fn new(cc: &eframe::CreationContext, core: Arc<Core>) -> Window {
        theme::install(&cc.egui_ctx);
        Window {
            core,
            scope: Scope::All,
            show_devices: false,
            show_setup: false,
            second: false,
            hsv: Hsv::default(),
            hsv_of: Color::BLACK,
            hex: String::new(),
            profile_name: None,
            error: None,
            drafts: HashMap::new(),
            autostart: platform::autostart(),
            search: None,
        }
    }

    fn top_bar(&mut self, ui: &mut Ui, status: &Status, ready: bool, accent: Color32) {
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new("RGB Kontrol").font(bold(19.0)));
            ui.add_space(12.0);
            let n = self.core.engine.device_count();
            let (dot, text) = match status {
                Status::Online(name) => (GOOD, format!("{name}, {n} aygıt")),
                Status::Demo => (WARN, "Demo: gerçek donanıma bağlı değil".into()),
                _ if n > 0 => (WARN, format!("OpenRGB bağlı değil, {n} aygıt")),
                Status::Connecting => (MUTED, "Bağlanıyor".into()),
                Status::Offline(_) => (WARN, "Bağlı değil".into()),
            };
            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, dot);
            ui.label(RichText::new(text).color(MUTED));
            if *status == Status::Demo && ui.button("Demodan çık").clicked() {
                self.core.set_demo(false);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if switch(ui, self.core.config().power, "Işıklar", accent).clicked() {
                    self.core.toggle_power();
                }
                ui.add_space(12.0);
                let label = if self.show_devices { "Kasaya dön" } else { "Aygıtlar ve ayarlar" };
                if ready && ui.button(label).clicked() {
                    self.show_devices = !self.show_devices;
                }
            });
        });
    }

    fn panel(&mut self, ui: &mut Ui, snap: &Snapshot, accent: Color32) {
        let mut groups = self.core.config().groups;
        let before = groups;
        let has_other = snap.zones.iter().any(|z| z.group == Group::Diger);
        let tabs_shown = if has_other { 5 } else { 4 };
        let labels = ["Hepsi", "RAM", "Anakart", "Fanlar", "Diğer"];
        let active = match self.scope {
            Scope::All => 0,
            Scope::One(g) => 1 + g as usize,
        };
        if let Some(i) = tabs(ui, &labels[..tabs_shown], active, accent) {
            self.scope = if i == 0 { Scope::All } else { Scope::One(Group::ALL[i - 1]) };
        }
        ui.add_space(6.0);

        let targets: Vec<Group> = match self.scope {
            Scope::All => Group::ALL.into_iter().filter(|g| groups[*g].enabled).collect(),
            Scope::One(g) => vec![g],
        };
        if let Scope::One(g) = self.scope {
            let on = groups[g].enabled;
            if switch(ui, on, "Bu grubu RGB Kontrol yönetsin", accent).clicked() {
                groups[g].enabled = !on;
            }
            if !groups[g].enabled {
                let t = "Bu grup kendi ışık ayarında bırakılıyor.";
                ui.label(RichText::new(t).color(MUTED));
            }
        }
        if targets.is_empty() {
            ui.label("Yönetilen grup yok. Bir sekme seçip grubu aç.");
        } else if targets.len() > 1 || groups[targets[0]].enabled {
            self.scene_controls(ui, &mut groups, &targets, accent);
        }
        if groups != before {
            self.core.set_groups(groups);
        }
    }

    fn scene_controls(&mut self, ui: &mut Ui, groups: &mut Groups, targets: &[Group], accent: Color32) {
        let s = groups[targets[0]].scene;
        // Yalnızca dokunulan alan değişir; grupların öbür ayarları korunur.
        let mut edit = |f: &dyn Fn(&mut Scene)| targets.iter().for_each(|g| f(&mut groups[*g].scene));
        let effects: Vec<Effect> = {
            let cfg = self.core.config().groups;
            targets.iter().map(|g| cfg[*g].scene.effect).collect()
        };
        let mixed = effects.iter().any(|e| *e != effects[0]);
        if mixed {
            let t = "Gruplar farklı efektlerde. Burada seçtiğin efekt hepsine uygulanır.";
            ui.label(RichText::new(t).color(MUTED).size(13.5));
        }

        let time = ui.input(|i| i.time);
        let w = (ui.available_width() - 8.0) / 2.0;
        for pair in Effect::ALL.chunks(2) {
            ui.horizontal(|ui| {
                for &e in pair {
                    let sample = Scene { effect: e, brightness: 100, ..s };
                    let phase = time * cycles_per_sec(s.speed);
                    let dots: Vec<Color> = (0..14u32)
                        .map(|i| color_at(&sample, Led { seg: 0, pos: i as f32 / 14.0, seed: i * 31 }, phase))
                        .collect();
                    if effect_tile(ui, w, e.label(), !mixed && e == s.effect, &dots, accent) {
                        edit(&|s| s.effect = e);
                    }
                }
            });
        }
        ui.add_space(4.0);

        let colors = effects.iter().map(|e| e.colors()).max().unwrap_or(0);
        if colors > 0 {
            self.color_controls(ui, s, colors, &mut edit, accent);
        }

        let mut v = s.brightness as f32;
        if slider(ui, "Parlaklık", &mut v, 100.0, format!("%{}", s.brightness), Track::Plain(accent)) {
            edit(&|s| s.brightness = v.round() as u8);
        }
        if effects.iter().any(|e| *e != Effect::Sabit) {
            let mut v = s.speed as f32;
            if slider(ui, "Hız", &mut v, 100.0, s.speed.to_string(), Track::Plain(accent)) {
                edit(&|s| s.speed = v.round().max(1.0) as u8);
            }
        }
        if effects.iter().any(|e| e.directional()) && switch(ui, s.reverse, "Ters yönde aksın", accent).clicked() {
            edit(&|x| x.reverse = !s.reverse);
        }
    }

    fn color_controls(
        &mut self,
        ui: &mut Ui,
        s: Scene,
        colors: usize,
        edit: &mut dyn FnMut(&dyn Fn(&mut Scene)),
        accent: Color32,
    ) {
        self.second &= colors > 1;
        if colors > 1 {
            let picked = tabs(ui, &["Ana renk", "İkinci renk"], self.second as usize, accent);
            self.second = picked.map_or(self.second, |i| i == 1);
        }
        let second = self.second;
        let current = if second { s.color2 } else { s.color1 };
        if current != self.hsv_of {
            let h = Hsv::of(current);
            // Siyahta ton, gride ton kaybolur; önceki değeri tut.
            self.hsv = Hsv {
                h: if h.s > 0.0 && h.v > 0.0 { h.h } else { self.hsv.h },
                s: if h.v > 0.0 { h.s } else { self.hsv.s },
                v: h.v,
            };
            self.hsv_of = current;
            self.hex = current.hex();
        } else if self.hex.is_empty() {
            self.hex = current.hex();
        }
        let mut next = current;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.6;
            let n = if second { SWATCHES.len() } else { SWATCHES.len() - 1 };
            for (c, name) in &SWATCHES[..n] {
                if swatch(ui, *c, name, *c == current) {
                    next = *c;
                }
            }
        });
        let h = self.hsv;
        let paint = |h: f32, s: f32, v: f32| solid(Hsv { h, s, v }.color());
        let hues: Vec<Color32> = (0..=12).map(|i| paint(i as f32 / 12.0, 1.0, 1.0)).collect();
        let sats: Vec<Color32> = (0..=6).map(|i| paint(h.h, i as f32 / 6.0, 1.0)).collect();
        let vals: Vec<Color32> = (0..=6).map(|i| paint(h.h, h.s, i as f32 / 6.0)).collect();
        let mut moved = false;
        moved |= slider(ui, "Ton", &mut self.hsv.h, 1.0, format!("{:.0}°", h.h * 360.0), Track::Gradient(&hues));
        moved |= slider(ui, "Doygunluk", &mut self.hsv.s, 1.0, format!("%{:.0}", h.s * 100.0), Track::Gradient(&sats));
        if second {
            moved |=
                slider(ui, "Açıklık", &mut self.hsv.v, 1.0, format!("%{:.0}", h.v * 100.0), Track::Gradient(&vals));
        }
        if moved {
            if !second || self.hsv.v == 0.0 && h.v == 0.0 {
                self.hsv.v = 1.0; // ana rengin koyuluğu Parlaklık ayarının işi
            }
            next = self.hsv.color();
            self.hsv_of = next;
            self.hex = next.hex();
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Renk kodu").color(MUTED));
            let r = ui.add(TextEdit::singleline(&mut self.hex).desired_width(86.0).char_limit(7));
            if r.changed()
                && let Some(c) = Color::parse(&self.hex)
            {
                next = c;
                self.hsv = Hsv::of(c);
                self.hsv_of = c; // yazarken metni yeniden biçimlendirme
            }
            if r.lost_focus() {
                self.hex = next.hex();
            }
        });
        if next != current {
            edit(&|s| {
                if second { s.color2 = next } else { s.color1 = next }
            });
        }
    }

    fn profiles(&mut self, ui: &mut Ui) {
        let cfg = self.core.config();
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new("Profiller").color(MUTED));
                for p in &cfg.profiles {
                    let on = Group::ALL
                        .into_iter()
                        .filter(|g| cfg.groups[*g].enabled)
                        .all(|g| p.groups[g].scene == cfg.groups[g].scene);
                    let r = ui.selectable_label(on, &p.name);
                    if r.clicked() {
                        self.core.load_profile(&p.name);
                    }
                    r.on_hover_text("Silmek için sağ tıkla").context_menu(|ui| {
                        if ui.button("Profili sil").clicked() {
                            self.core.delete_profile(&p.name);
                            ui.close();
                        }
                    });
                }
                let Some(name) = &mut self.profile_name else {
                    if ui.button("Bu görünümü kaydet").clicked() {
                        self.profile_name = Some(String::new());
                    }
                    return;
                };
                let r = ui.add(TextEdit::singleline(name).hint_text("Profil adı").desired_width(140.0).char_limit(24));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if !r.has_focus() && !enter && name.is_empty() {
                    r.request_focus();
                }
                let clean = name.trim().to_owned();
                let save = ui.add_enabled(!clean.is_empty(), egui::Button::new("Kaydet")).clicked();
                if (save || enter) && !clean.is_empty() {
                    self.core.save_profile(&clean);
                    self.profile_name = None;
                } else if ui.button("Vazgeç").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.profile_name = None;
                }
            });
        });
    }

    /// Kullanıcının bir şey yapmasını gerektiren durumlar.
    fn notices(&mut self, ui: &mut Ui, snap: &Snapshot, status: &Status) {
        if let Some(e) = self.core.take_error() {
            self.error = Some(e);
        }
        let mut close = false;
        if let Some(e) = &self.error {
            notice(ui, WARN, e, |ui| close = ui.button("Kapat").clicked());
        }
        if close {
            self.error = None;
        }
        if *status == Status::Demo || snap.zones.is_empty() && !matches!(status, Status::Online(_)) {
            return;
        }
        let d = self.core.diag();
        if !d.conflicts.is_empty() {
            let t = format!(
                "{} açık. Aynı ışıkları yönettiği için renkler titreyebilir veya geri dönebilir; kapatman önerilir.",
                d.conflicts.join(", ")
            );
            notice(ui, WARN, &t, |_| {});
        }
        if !matches!(status, Status::Online(_)) {
            let t = "RAM ve diğer aygıtlar için OpenRGB gerekiyor, şu an bağlı değil.";
            let label = if self.show_setup { "Kasaya dön" } else { "Kurulum adımları" };
            let mut hit = false;
            notice(ui, MUTED, t, |ui| hit = ui.button(label).clicked());
            self.show_setup ^= hit;
        } else if !snap.zones.iter().any(|z| z.group == Group::Ram) {
            let t = if cfg!(windows) && !d.pawnio {
                "RAM bulunamadı. RAM ışıkları için PawnIO sürücüsü gerekiyor; kurduktan sonra OpenRGB'yi yeniden başlat."
            } else {
                "RAM bulunamadı. OpenRGB yönetici olarak veya sistem hizmeti olarak çalışmalı."
            };
            let mut link = false;
            let mut scan = false;
            notice(ui, MUTED, t, |ui| {
                scan = ui.button("Yeniden tara").clicked();
                link = cfg!(windows) && !d.pawnio && ui.button("PawnIO sayfası").clicked();
            });
            if scan {
                self.core.rescan();
            }
            if link {
                self.open(setup::PAWNIO_URL);
            }
        }
    }

    fn open(&self, url: &str) {
        if let Err(e) = platform::open_url(url) {
            self.core.report(e);
        }
    }
}

fn notice(ui: &mut Ui, color: Color32, text: &str, actions: impl FnOnce(&mut Ui)) {
    Frame::new().fill(PANEL).corner_radius(6).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
        // Düğmeler sağda; yükseklik sınırlanmazsa ortalama bütün pencereyi kaplar.
        let color = if color == MUTED { TEXT } else { color };
        let font = egui::TextStyle::Body.resolve(ui.style());
        let galley = ui.painter().layout(text.into(), font, color, ui.available_width() - NOTICE_ACTIONS);
        let size = egui::vec2(ui.available_width(), galley.size().y.max(30.0));
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_size(size);
            actions(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.label(galley));
        });
    });
    ui.add_space(4.0);
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let status = self.core.status();
        let snap = self.core.engine.snapshot();
        let online = matches!(status, Status::Online(_) | Status::Demo);
        // Doğrudan sürülen anakart OpenRGB olmadan da yönetilebilir.
        let ready = online || (!snap.zones.is_empty() && !self.show_setup);
        let cfg = self.core.config();
        let lead = match self.scope {
            Scope::One(g) => g,
            Scope::All => Group::ALL.into_iter().find(|g| cfg.groups[*g].enabled).unwrap_or(Group::Ram),
        };
        let accent = theme::accent(cfg.groups[lead].scene.color1);
        let bar = |fill, m| Frame::new().fill(fill).inner_margin(m);

        egui::Panel::top("ust")
            .exact_size(56.0)
            .frame(bar(PANEL, Margin::symmetric(18, 0)))
            .show(ui, |ui| self.top_bar(ui, &status, ready, accent));
        if !ready {
            egui::CentralPanel::default().frame(bar(BG, Margin::same(24))).show(ui, |ui| {
                self.notices(ui, &snap, &status);
                self.setup_view(ui, &status);
            });
        } else {
            egui::Panel::right("denetim")
                .exact_size(372.0)
                .resizable(false)
                .frame(bar(PANEL, Margin::symmetric(18, 10)))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| self.panel(ui, &snap, accent));
                });
            egui::Panel::bottom("profiller")
                .exact_size(58.0)
                .frame(bar(PANEL, Margin::symmetric(18, 0)))
                .show(ui, |ui| self.profiles(ui));
            egui::CentralPanel::default().frame(bar(BG, Margin::same(16))).show(ui, |ui| {
                self.notices(ui, &snap, &status);
                self.find_fans(ui, &snap);
                if self.show_devices {
                    self.devices_view(ui, &snap);
                } else {
                    let sel = match self.scope {
                        Scope::All => None,
                        Scope::One(g) => Some(g),
                    };
                    match stage::show(ui, &snap, sel, accent) {
                        Some(stage::Hit::Group(g)) => self.scope = Scope::One(g),
                        Some(stage::Hit::Setup) => self.show_devices = true,
                        None => {}
                    }
                }
            });
        }
        ui.ctx().request_repaint_after(Duration::from_millis(if ready { 33 } else { 300 }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_matches_what_the_user_sees() {
        let h = Hsv::of(Color::new(0xff, 0x7a, 0x1a));
        assert_eq!((h.h * 360.0).round(), 25.0);
        for (c, _) in SWATCHES {
            assert_eq!(Hsv::of(c).color(), c);
        }
    }
}
