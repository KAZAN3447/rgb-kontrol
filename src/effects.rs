//! Efektlerin matematiği: bir LED'in belirli bir andaki rengi.

use crate::color::Color;
use crate::config::{Effect, Scene};
use std::f32::consts::{PI, TAU};

/// Bir LED'in efekt içindeki yeri: hangi parçada (RAM modülü, fan) ve parçanın neresinde (0-1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Led {
    pub seg: u32,
    pub pos: f32,
    pub seed: u32,
}

/// Komşu parçalar arasındaki faz farkı; dalga parçadan parçaya akar.
const SEG_SHIFT: f32 = 0.12;

/// Hız ayarını (1-100) saniyedeki tura çevirir: 25 saniyede birden saniyede bire.
pub fn cycles_per_sec(speed: u8) -> f64 {
    0.04 * 25f64.powf((speed.max(1) as f64 - 1.0) / 99.0)
}

type V = [f32; 3];

fn v(c: Color) -> V {
    [c.r as f32, c.g as f32, c.b as f32]
}

fn mix(a: V, b: V, t: f32) -> V {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn hue(h: f32) -> V {
    let h = h.rem_euclid(1.0) * 6.0;
    [5.0, 3.0, 1.0].map(|n| {
        let k = (n + h) % 6.0;
        255.0 * (1.0 - k.min(4.0 - k).clamp(0.0, 1.0))
    })
}

/// Tekrarlanabilir 0-1 arası sözde rastgele sayı.
fn hash(a: u32, b: i64) -> f32 {
    let mut x = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x & 0xFF_FFFF) as f32 / 0x100_0000 as f32
}

fn noise(seed: u32, t: f64) -> f32 {
    let i = t.floor();
    let f = (t - i) as f32;
    let f = f * f * (3.0 - 2.0 * f);
    let (a, b) = (hash(seed, i as i64), hash(seed, i as i64 + 1));
    a + (b - a) * f
}

pub fn color_at(s: &Scene, led: Led, phase: f64) -> Color {
    let (c1, c2) = (v(s.color1), v(s.color2));
    let turn = phase.rem_euclid(1.0) as f32;
    let place = led.pos + led.seg as f32 * SEG_SHIFT;
    // Yön ters çevrilince konum aynalanır, zaman ileri akmaya devam eder.
    let place = if s.reverse { -place } else { place };
    let c = match s.effect {
        Effect::Sabit => c1,
        Effect::Nefes => mix(c2, c1, 0.5 - 0.5 * (TAU * turn).cos()),
        Effect::Dongu => hue(turn),
        Effect::Gokkusagi => hue(place - turn),
        Effect::Dalga => mix(c2, c1, 0.5 + 0.5 * (TAU * (place - turn)).cos()),
        Effect::Kuyruk => {
            let behind = (turn - place).rem_euclid(1.0);
            mix(c2, c1, (1.0 - behind / 0.65).max(0.0).powi(2))
        }
        Effect::Ates => {
            let h = 0.65 * noise(led.seed, phase * 9.0) + 0.35 * noise(led.seed + 7919, phase * 21.0);
            if h < 0.5 { mix([0.0; 3], c1, 0.15 + 1.7 * h) } else { mix(c1, c2, (h - 0.5) * 2.0) }
        }
        Effect::Parilti => {
            let t = phase * 3.0 + hash(led.seed, 1) as f64;
            let k = t.floor();
            let lit = hash(led.seed, k as i64 + 2) > 0.55;
            mix(c2, c1, if lit { (PI * (t - k) as f32).sin().powi(2) } else { 0.0 })
        }
    };
    scale(c, s.brightness)
}

/// Animasyon gönderilemeyen aygıtlara yazılacak tek renk.
pub fn still(s: &Scene) -> Color {
    scale(v(s.color1), s.brightness)
}

fn scale(c: V, brightness: u8) -> Color {
    let [r, g, b] = c.map(|x| (x * brightness as f32 / 100.0).round().clamp(0.0, 255.0) as u8);
    Color::new(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(effect: Effect) -> Scene {
        Scene { effect, color1: Color::new(200, 100, 50), color2: Color::BLACK, brightness: 100, ..Scene::default() }
    }

    const LED: Led = Led { seg: 0, pos: 0.0, seed: 3 };

    #[test]
    fn hue_primaries() {
        assert_eq!(hue(0.0), [255.0, 0.0, 0.0]);
        assert_eq!(hue(1.0 / 3.0).map(f32::round), [0.0, 255.0, 0.0]);
        assert_eq!(hue(2.0 / 3.0).map(f32::round), [0.0, 0.0, 255.0]);
    }

    #[test]
    fn static_is_exact_and_brightness_scales() {
        let mut s = scene(Effect::Sabit);
        assert_eq!(color_at(&s, LED, 0.4), s.color1);
        s.brightness = 50;
        assert_eq!(color_at(&s, LED, 0.4), Color::new(100, 50, 25));
        s.brightness = 0;
        assert_eq!(color_at(&s, LED, 0.4), Color::BLACK);
    }

    #[test]
    fn breathing_goes_from_second_to_first_color() {
        let s = scene(Effect::Nefes);
        assert_eq!(color_at(&s, LED, 0.0), s.color2);
        assert_eq!(color_at(&s, LED, 0.5), s.color1);
    }

    #[test]
    fn comet_head_moves_with_phase_in_both_directions() {
        let ring: Vec<Led> = (0..12).map(|i| Led { seg: 0, pos: i as f32 / 12.0, seed: i }).collect();
        let head = |s: &Scene, phase: f64| (0..12).max_by_key(|&i| color_at(s, ring[i], phase).sum()).unwrap();
        let mut s = scene(Effect::Kuyruk);
        assert_eq!((head(&s, 0.01), head(&s, 0.26), head(&s, 0.51)), (0, 3, 6));
        s.reverse = true;
        assert_eq!((head(&s, 0.01), head(&s, 0.26), head(&s, 0.51)), (0, 9, 6));
    }

    #[test]
    fn speed_range() {
        assert!((cycles_per_sec(1) - 0.04).abs() < 1e-9);
        assert!((cycles_per_sec(100) - 1.0).abs() < 1e-9);
    }
}
