//! Renkler, yazı tipleri ve ortak stil. Tek canlı renk ışıkların kendisi; arayüz nötr kalır.

use crate::color::Color;
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x17, 0x18, 0x1a);
pub const PANEL: Color32 = Color32::from_rgb(0x20, 0x22, 0x24);
pub const RAISED: Color32 = Color32::from_rgb(0x2c, 0x2f, 0x32);
pub const LINE: Color32 = Color32::from_rgb(0x3d, 0x41, 0x45);
pub const TEXT: Color32 = Color32::from_rgb(0xec, 0xea, 0xe5);
pub const MUTED: Color32 = Color32::from_rgb(0xa6, 0xa8, 0xaa);
pub const WARN: Color32 = Color32::from_rgb(0xf2, 0xb8, 0x4b);
pub const GOOD: Color32 = Color32::from_rgb(0x6f, 0xcf, 0x8b);

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("kalin".into()))
}

pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn solid(c: Color) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// LED'in ekranda görünen rengi. Kısık bir LED göze ekrandaki karşılığından parlak gelir;
/// tonu bozmadan yalnızca parlaklığı yükselt.
pub fn seen(c: Color) -> Color32 {
    let m = c.r.max(c.g).max(c.b) as f32 / 255.0;
    if m == 0.0 {
        return Color32::BLACK;
    }
    let k = m.powf(1.0 / 1.9) / m;
    let f = |v: u8| (v as f32 * k).min(255.0) as u8;
    Color32::from_rgb(f(c.r), f(c.g), f(c.b))
}

/// Seçim vurgusu: etkin ışık rengi, koyuysa okunacak kadar açılmış hâli.
pub fn accent(c: Color) -> Color32 {
    let lum = 0.3 * c.r as f32 + 0.59 * c.g as f32 + 0.11 * c.b as f32;
    let t = ((120.0 - lum) / 255.0).clamp(0.0, 0.6);
    let f = |v: u8| (v as f32 + (255.0 - v as f32) * t) as u8;
    Color32::from_rgb(f(c.r), f(c.g), f(c.b))
}

pub fn install(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("plex", include_bytes!("../../assets/fonts/IBMPlexSans-Regular.ttf"));
    add("plex-kalin", include_bytes!("../../assets/fonts/IBMPlexSans-SemiBold.ttf"));
    f.families.insert(FontFamily::Name("kalin".into()), vec!["plex-kalin".into()]);
    f.families.insert(FontFamily::Proportional, vec!["plex".into()]);
    f.families.insert(FontFamily::Monospace, vec!["plex".into()]);
    ctx.set_fonts(f);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, bold(20.0)),
            (TextStyle::Body, body(14.5)),
            (TextStyle::Button, body(14.5)),
            (TextStyle::Small, body(13.0)),
            (TextStyle::Monospace, FontId::monospace(14.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = BG;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = Color32::from_rgb(0x50, 0x55, 0x5a);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        let r = CornerRadius::same(6);
        for (w, fill, line) in [
            (&mut v.widgets.noninteractive, PANEL, LINE),
            (&mut v.widgets.inactive, RAISED, RAISED),
            (&mut v.widgets.hovered, LINE, LINE),
            (&mut v.widgets.active, LINE, TEXT),
            (&mut v.widgets.open, RAISED, LINE),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
            w.corner_radius = r;
            w.expansion = 0.0;
        }
    });
}
