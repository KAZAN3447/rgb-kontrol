//! Kasanın canlı görünümü. LED renkleri aygıtlara giden karenin aynısıdır.

use super::theme::*;
use super::widgets::glow;
use crate::color::Color;
use crate::config::Group;
use crate::engine::Snapshot;
use crate::layout::ZoneView;
use eframe::egui::{
    Align2, Color32, CursorIcon, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::f32::consts::TAU;

const W: f32 = 720.0;
const H: f32 = 600.0;
const PCB: Color32 = Color32::from_rgb(0x1f, 0x21, 0x23);
const PART: Color32 = Color32::from_rgb(0x2a, 0x2c, 0x2f);
const EDGE: Color32 = Color32::from_rgb(0x36, 0x39, 0x3c);

pub enum Hit {
    Group(Group),
    /// LED sayısı girilmemiş bir başlık.
    Setup,
}

struct Pen<'a> {
    p: &'a Painter,
    origin: Pos2,
    k: f32,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.k
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.at(x, y), vec2(w, h) * self.k)
    }
    fn block(&self, r: Rect, radius: f32, fill: Color32) {
        self.p.rect(r, radius * self.k, fill, Stroke::new(1.0, EDGE), StrokeKind::Inside);
    }
    /// Noktalar halinde LED şeridi.
    fn strip(&self, r: Rect, colors: &[Color]) {
        let along = r.width().max(r.height());
        let n = colors.len().max(1) as f32;
        let dot = (along / n * 0.34).clamp(1.2 * self.k, 4.5 * self.k);
        for (i, c) in colors.iter().enumerate() {
            let t = (i as f32 + 0.5) / n;
            // Dik şeritlerde ilk LED alttadır.
            let at = if r.width() >= r.height() {
                pos2(r.left() + r.width() * t, r.center().y)
            } else {
                pos2(r.center().x, r.bottom() - r.height() * t)
            };
            self.led(at, dot, *c, 26.0);
        }
    }
    fn led(&self, at: Pos2, dot: f32, c: Color, spread: f32) {
        let s = seen(c);
        if c.sum() > 0 {
            glow(self.p, at, spread * self.k, s, 0.55);
        }
        // Sönük LED, sönmüş gövdesinden koyu görünmesin.
        let body = Color32::from_rgb(s.r().max(EDGE.r()), s.g().max(EDGE.g()), s.b().max(EDGE.b()));
        self.p.circle_filled(at, dot, body);
    }
    fn label(&self, x: f32, y: f32, align: Align2, s: &str, c: Color32) {
        self.p.text(self.at(x, y), align, s, body((14.0 * self.k).max(12.0)), c);
    }
}

pub fn show(ui: &mut Ui, snap: &Snapshot, selected: Option<Group>, accent: Color32) -> Option<Hit> {
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click());
    let area = resp.rect;
    let k = (area.width() / W).min(area.height() / H);
    let origin = area.center() - vec2(W, H) * k / 2.0;
    let pen = Pen { p: &painter, origin, k };
    let of = |g: Group| -> Vec<(&ZoneView, &[Color])> {
        snap.zones.iter().zip(&snap.colors).filter(|(z, _)| z.group == g).map(|(z, c)| (z, c.as_slice())).collect()
    };
    let (ram, board, mut fans, other) = (of(Group::Ram), of(Group::Anakart), of(Group::Fan), of(Group::Diger));
    // Boş girişler fan gibi görünmesin; hiç fan tanımlı değilse biri ayara götürmek için kalır.
    if fans.iter().any(|(z, _)| z.led_count > 0) {
        fans.retain(|(z, _)| z.led_count > 0);
    } else {
        fans.truncate(1);
    }
    let case_h = if other.is_empty() { 572.0 } else { 506.0 };

    painter.rect(
        pen.rect(14.0, 14.0, W - 28.0, case_h),
        14.0 * k,
        Color32::from_rgb(0x1b, 0x1c, 0x1e),
        Stroke::new(1.5, EDGE),
        StrokeKind::Inside,
    );
    let mut hits: Vec<(Rect, Group)> = Vec::new();

    // Anakart: gerçek kart yerleşimi; işlemci ortada, RAM sağında.
    let pcb = pen.rect(44.0, 48.0, 372.0, case_h - 68.0);
    pen.block(pcb, 8.0, PCB);
    pen.block(pen.rect(150.0, 116.0, 96.0, 96.0), 5.0, PART);
    pen.block(pen.rect(170.0, 136.0, 56.0, 56.0), 4.0, EDGE);
    let base = 48.0 + case_h - 68.0;
    for i in 0..2 {
        pen.block(pen.rect(66.0, base - 158.0 + i as f32 * 48.0, 190.0, 11.0), 3.0, PART);
    }
    hits.push((pcb, Group::Anakart));
    // Bilinen yuvalar dolunca kalan bölgeler alt kenara dizilir.
    let slots = [
        pen.rect(64.0, 78.0, 20.0, 168.0),
        pen.rect(290.0, base - 160.0, 96.0, 58.0),
        pen.rect(104.0, 72.0, 170.0, 20.0),
    ];
    let extra = board.len().saturating_sub(slots.len());
    for (i, (_, colors)) in board.iter().enumerate() {
        let r = slots.get(i).copied().unwrap_or_else(|| {
            let j = i - slots.len();
            let w = 330.0 / extra as f32;
            pen.rect(64.0 + j as f32 * w, base - 40.0, (w - 8.0).max(6.0), 16.0)
        });
        pen.block(r, 4.0, PART);
        pen.strip(r.shrink(3.0 * k), colors);
    }

    // RAM: her modül bir çubuk. Modül yoksa boş yuvalar çizilir.
    let n = ram.len().max(2);
    let pitch = (118.0 / n as f32).min(30.0);
    let ram_box = pen.rect(272.0, 78.0, pitch * n as f32 + 8.0, 214.0);
    for i in 0..n {
        let r = pen.rect(276.0 + i as f32 * pitch, 82.0, (pitch - 7.0).max(5.0), 206.0);
        match ram.get(i) {
            Some((_, colors)) => {
                pen.block(r, 3.0, PART);
                pen.strip(r.shrink(4.0 * k), colors);
            }
            None => pen.block(r, 3.0, PCB),
        }
    }
    hits.push((ram_box, Group::Ram));

    // Fanlar: her parça bir fan.
    let cells: Vec<(&ZoneView, &[Color], usize)> =
        fans.iter().flat_map(|(z, c)| (0..z.segments as usize).map(move |s| (*z, *c, s))).collect();
    let fan_box = pen.rect(436.0, 48.0, 240.0, case_h - 68.0);
    if !cells.is_empty() {
        let (bw, bh) = (240.0, case_h - 68.0);
        let cols = (1..=6usize)
            .max_by(|a, b| {
                let size = |c: &usize| (bw / *c as f32).min(bh / cells.len().div_ceil(*c) as f32);
                size(a).total_cmp(&size(b)).then(b.cmp(a))
            })
            .unwrap_or(1);
        let rows = cells.len().div_ceil(cols);
        let size = (bw / cols as f32).min(bh / rows as f32).min(170.0);
        let (ox, oy) = (436.0 + (bw - size * cols as f32) / 2.0, 48.0 + (bh - size * rows as f32) / 2.0);
        for (i, (z, colors, s)) in cells.iter().enumerate() {
            let c = pen.at(ox + ((i % cols) as f32 + 0.5) * size, oy + ((i / cols) as f32 + 0.5) * size);
            let first = z.leds.first().map_or(0, |l| l.seg);
            let ring: Vec<Color> =
                z.leds.iter().zip(*colors).filter(|(l, _)| l.seg == first + *s as u32).map(|(_, c)| *c).collect();
            draw_fan(&pen, c, size * 0.46, &ring);
        }
    }
    hits.push((fan_box, Group::Fan));

    // Diğer aygıtlar kasanın altında birer şerit.
    let shown = other.len().min(3);
    for (i, (z, colors)) in other.iter().take(shown).enumerate() {
        let w = (W - 28.0) / shown as f32;
        let x = 14.0 + i as f32 * w;
        let r = pen.rect(x, 536.0, w - 10.0, 18.0);
        pen.block(r, 4.0, PART);
        pen.strip(r.shrink2(vec2(8.0, 2.0) * k), colors);
        let more =
            if i + 1 == shown && other.len() > shown { format!(" +{}", other.len() - shown) } else { String::new() };
        pen.label(x + 2.0, 560.0, Align2::LEFT_TOP, &format!("{}{more}", z.device), MUTED);
        hits.push((r, Group::Diger));
    }

    // Etkileşim: küçük parça büyüğün üstünde öncelikli.
    let over = resp.hover_pos().and_then(|p| {
        hits.iter()
            .filter(|(r, _)| r.expand(4.0).contains(p))
            .min_by(|a, b| a.0.area().total_cmp(&b.0.area()))
            .map(|(_, g)| *g)
    });
    let ink = |g: Group| {
        if selected == Some(g) || over == Some(g) { TEXT } else { MUTED }
    };
    pen.label(54.0, 44.0, Align2::LEFT_BOTTOM, "Anakart", ink(Group::Anakart));
    pen.label(276.0, 74.0, Align2::LEFT_BOTTOM, "RAM", ink(Group::Ram));
    pen.label(556.0, 44.0, Align2::CENTER_BOTTOM, "Fanlar", ink(Group::Fan));
    if ram.is_empty() {
        pen.label(276.0, 296.0, Align2::LEFT_TOP, "bulunamadı", MUTED);
    }
    if cells.is_empty() {
        pen.label(556.0, 48.0 + (case_h - 68.0) / 2.0, Align2::CENTER_CENTER, "Fan bulunamadı", MUTED);
    }
    for (r, g) in &hits {
        if selected == Some(*g) {
            painter.rect_stroke(r.expand(3.0), 9.0 * k, Stroke::new(1.5, accent), StrokeKind::Middle);
        }
    }
    if over.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let unset = fans.iter().any(|(z, _)| z.resizable && z.led_count == 0);
    if resp.clicked() {
        return over.map(|g| if g == Group::Fan && unset && fans.len() == 1 { Hit::Setup } else { Hit::Group(g) });
    }
    None
}

fn draw_fan(pen: &Pen, c: Pos2, r: f32, ring: &[Color]) {
    let k = pen.k;
    let r = r * k;
    let p = pen.p;
    p.rect(Rect::from_center_size(c, vec2(r, r) * 2.0), r * 0.16, PCB, Stroke::new(1.0, EDGE), StrokeKind::Inside);
    p.circle(c, r * 0.94, Color32::from_rgb(0x18, 0x19, 0x1b), Stroke::new(1.0, EDGE));
    // Kanatlar halkadan yansıyan ortalama renge boyanır.
    let n = ring.len().max(1) as u32;
    let sum = ring.iter().fold([0u32; 3], |a, c| [a[0] + c.r as u32, a[1] + c.g as u32, a[2] + c.b as u32]);
    let avg = seen(Color::new((sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8));
    let tint = |base: u8, v: u8| (base as f32 + v as f32 * 0.17).min(255.0) as u8;
    let blade = Color32::from_rgb(tint(0x2a, avg.r()), tint(0x2c, avg.g()), tint(0x2f, avg.b()));
    let polar = |a: f32, d: f32| c + vec2(a.cos(), a.sin()) * d;
    for i in 0..7 {
        let a = TAU * i as f32 / 7.0;
        // Kıvrımlı kanat, dışbükey dilimler halinde.
        for s in 0..5 {
            let (u0, u1) = (s as f32 / 5.0, (s + 1) as f32 / 5.0);
            let d = |u: f32| r * (0.24 + 0.48 * u);
            let lo = |u: f32| a + 0.75 * u;
            let hi = |u: f32| a + 0.75 * u + 0.5 + 0.12 * u;
            let quad = vec![polar(lo(u0), d(u0)), polar(lo(u1), d(u1)), polar(hi(u1), d(u1)), polar(hi(u0), d(u0))];
            p.add(Shape::convex_polygon(quad, blade, Stroke::NONE));
        }
    }
    p.circle(c, r * 0.27, PART, Stroke::new(1.0, EDGE));
    if ring.is_empty() {
        // LED sayısı bilinmiyor: kesik halka.
        for i in 0..18 {
            let a = TAU * i as f32 / 18.0;
            p.line_segment([polar(a, r * 0.83), polar(a + 0.16, r * 0.83)], Stroke::new(1.5, LINE));
        }
        let f = body((r * 0.24).clamp(11.0, 15.0));
        p.circle_filled(c, r * 0.7, Color32::from_rgb(0x18, 0x19, 0x1b));
        p.text(c, Align2::CENTER_BOTTOM, "LED sayısı", f.clone(), TEXT);
        p.text(c, Align2::CENTER_TOP, "girilmedi", f, TEXT);
        return;
    }
    // Tek renkli (12 V) başlık bütün halkayı birden yakar.
    let n = if ring.len() == 1 { 16 } else { ring.len() };
    let dot = (TAU * 0.83 / n as f32 * r * 0.3).clamp(1.3 * k, 5.0 * k);
    for i in 0..n {
        let a = TAU * i as f32 / n as f32 - TAU / 4.0;
        pen.led(polar(a, r * 0.83), dot, ring[i % ring.len()], (r / k * 0.36).max(12.0));
    }
}
