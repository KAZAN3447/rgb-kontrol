//! Uygulamaya özgü denetimler.

use super::theme::*;
use crate::color::Color;
use eframe::egui::epaint::{Mesh, Shape};
use eframe::egui::{
    Align2, Color32, CornerRadius, Key, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2,
    vec2,
};

fn focus_ring(ui: &Ui, r: &Response, rect: Rect, radius: u8) {
    if r.has_focus() {
        let s = Stroke::new(2.0, TEXT);
        ui.painter().rect_stroke(rect.expand(3.0), CornerRadius::same(radius + 3), s, StrokeKind::Middle);
    }
}

/// Soldan sağa renk geçişli dolgu.
pub fn gradient(ui: &Ui, rect: Rect, stops: &[Color32]) {
    let mut m = Mesh::default();
    for (i, c) in stops.iter().enumerate() {
        let x = rect.left() + rect.width() * i as f32 / (stops.len() - 1) as f32;
        m.colored_vertex(pos2(x, rect.top()), *c);
        m.colored_vertex(pos2(x, rect.bottom()), *c);
        if i > 0 {
            let k = i as u32 * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k + 1, k);
        }
    }
    ui.painter().add(Shape::mesh(m));
}

pub enum Track<'a> {
    Plain(Color32),
    Gradient(&'a [Color32]),
}

/// Başlıklı kaydırıcı. Ok tuşlarıyla da çalışır. Değer değiştiyse true döner.
pub fn slider(ui: &mut Ui, label: &str, v: &mut f32, max: f32, text: String, track: Track) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click_and_drag());
    let bar =
        Rect::from_min_max(pos2(rect.left() + 9.0, rect.top() + 28.0), pos2(rect.right() - 9.0, rect.top() + 36.0));
    let old = *v;
    if let Some(p) = r.interact_pointer_pos() {
        *v = ((p.x - bar.left()) / bar.width()).clamp(0.0, 1.0) * max;
    }
    if r.has_focus() {
        let step = max / 100.0;
        ui.input(|i| {
            *v += step * (i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32);
        });
        *v = v.clamp(0.0, max);
    }
    let p = ui.painter();
    p.text(rect.left_top(), Align2::LEFT_TOP, label, body(14.0), MUTED);
    p.text(rect.right_top(), Align2::RIGHT_TOP, text, body(14.0), TEXT);
    let x = bar.left() + bar.width() * *v / max;
    match track {
        Track::Plain(c) => {
            p.rect_filled(bar, 4.0, RAISED);
            p.rect_filled(Rect::from_min_max(bar.min, pos2(x, bar.bottom())), 4.0, c);
        }
        Track::Gradient(stops) => gradient(ui, bar, stops),
    }
    let p = ui.painter();
    p.circle(
        pos2(x, bar.center().y),
        if r.hovered() || r.dragged() { 9.0 } else { 8.0 },
        TEXT,
        Stroke::new(3.0, PANEL),
    );
    focus_ring(ui, &r, rect, 4);
    r.widget_info(|| WidgetInfo::slider(true, *v as f64, label));
    old != *v
}

pub fn switch(ui: &mut Ui, on: bool, label: &str, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(label.into(), body(14.5), TEXT);
    let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x + 52.0, 30.0), Sense::click());
    let p = ui.painter();
    p.galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, TEXT);
    let track = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(40.0, 22.0));
    let t = ui.ctx().animate_bool(r.id, on);
    p.rect_filled(track, 11.0, if on { color } else { LINE });
    p.circle_filled(pos2(track.left() + 11.0 + 18.0 * t, track.center().y), 8.0, if on { BG } else { TEXT });
    focus_ring(ui, &r, track, 11);
    r.widget_info(|| WidgetInfo::selected(Role::Switch, true, on, label));
    r
}

/// Yan yana seçenekler. Tıklananın sırasını döner.
pub fn tabs(ui: &mut Ui, labels: &[&str], active: usize, color: Color32) -> Option<usize> {
    let mut hit = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let w = ui.available_width() / labels.len() as f32;
        for (i, l) in labels.iter().enumerate() {
            let (rect, r) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
            let on = i == active;
            let ink = if on || r.hovered() { TEXT } else { MUTED };
            let p = ui.painter();
            p.text(rect.center(), Align2::CENTER_CENTER, l, if on { bold(14.5) } else { body(14.5) }, ink);
            let y = rect.bottom() - 1.0;
            p.hline(rect.x_range(), y, Stroke::new(1.0, LINE));
            if on {
                p.hline(rect.x_range(), y - 0.5, Stroke::new(3.0, color));
            }
            focus_ring(ui, &r, rect.shrink(4.0), 4);
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *l));
            if r.clicked() {
                hit = Some(i);
            }
        }
    });
    hit
}

/// Efekt kutusu: üstte efektin kendisi, altında adı.
pub fn effect_tile(ui: &mut Ui, w: f32, label: &str, on: bool, dots: &[Color], color: Color32) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(w, 54.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, 6.0, if r.hovered() { LINE } else { RAISED });
    if on {
        p.rect_stroke(rect, 6.0, Stroke::new(2.0, color), StrokeKind::Inside);
    }
    let n = dots.len() as f32;
    for (i, c) in dots.iter().enumerate() {
        let x = rect.left() + 16.0 + (rect.width() - 32.0) * i as f32 / (n - 1.0);
        let at = pos2(x, rect.top() + 17.0);
        p.circle_filled(at, 3.6, BG);
        p.circle_filled(at, 3.6, seen(*c));
    }
    p.text(pos2(rect.left() + 12.0, rect.bottom() - 9.0), Align2::LEFT_BOTTOM, label, body(14.0), TEXT);
    focus_ring(ui, &r, rect, 6);
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
    r.clicked()
}

pub fn swatch(ui: &mut Ui, c: Color, name: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let p = ui.painter();
    p.circle(rect.center(), 11.0, solid(c), Stroke::new(1.0, LINE));
    if on {
        p.circle_stroke(rect.center(), 13.0, Stroke::new(2.0, TEXT));
    }
    focus_ring(ui, &r, rect, 13);
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
    r.on_hover_text(name).clicked()
}

/// Toplamsal parıltı: alfa sıfırken ön çarpımlı renk arka plana eklenir.
pub fn glow(p: &eframe::egui::Painter, at: Pos2, radius: f32, c: Color32, strength: f32) {
    let f = |v: u8| (v as f32 * strength) as u8;
    let mut m = Mesh::default();
    m.colored_vertex(at, Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), 0));
    const N: u32 = 18;
    // İki halka: ortada parlak, dışa doğru hızla sönen ışık.
    for (rr, k) in [(0.35, 0.36), (1.0, 0.0)] {
        for i in 0..N {
            let a = std::f32::consts::TAU * i as f32 / N as f32;
            let g = |v: u8| (f(v) as f32 * k) as u8;
            let col = Color32::from_rgba_premultiplied(g(c.r()), g(c.g()), g(c.b()), 0);
            m.colored_vertex(at + vec2(a.cos(), a.sin()) * radius * rr, col);
        }
    }
    for i in 0..N {
        let j = (i + 1) % N;
        m.add_triangle(0, 1 + i, 1 + j);
        m.add_triangle(1 + i, 1 + N + i, 1 + N + j);
        m.add_triangle(1 + i, 1 + N + j, 1 + j);
    }
    p.add(Shape::mesh(m));
}
