//! OpenRGB aygıtlarını RAM / anakart / fan gruplarına ve efekt konumlarına eşler.

use crate::config::{Group, ZoneConf};
use crate::effects::Led;
use crate::openrgb::*;
use std::collections::{BTreeMap, HashMap};

/// Arayüzün ve efektlerin gördüğü ışık bölgesi.
#[derive(Clone, Debug)]
pub struct ZoneView {
    pub key: String,
    pub device: String,
    pub name: String,
    pub group: Group,
    /// Aygıttaki LED sayısı.
    pub led_count: u32,
    pub max_leds: u32,
    pub resizable: bool,
    /// Fan veya parça sayısı.
    pub segments: u32,
    pub drive: Drive,
    pub conf: ZoneConf,
    pub leds: Vec<Led>,
    pub dev: usize,
    pub index: usize,
    /// Bölgenin aygıt renk dizisindeki başlangıcı.
    pub start: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drive {
    /// Uygun mod yok.
    None,
    /// Her kareyi yaz.
    Live,
    /// Yalnızca renk değişince yaz.
    Still,
}

/// Renklerin yazılacağı mod. "Direct" ve "Custom" dışındaki modlar bazı kartlarda her
/// yazışta kalıcı belleğe kaydedilir; bu yüzden onlara animasyon gönderilmez.
pub fn pick_mode(d: &Device) -> (usize, Drive) {
    let find =
        |name: &str, flags: u32| d.modes.iter().position(|m| m.name.eq_ignore_ascii_case(name) && m.flags & flags != 0);
    if let Some(i) = find("Direct", FLAG_PER_LED).or_else(|| find("Custom", FLAG_PER_LED)) {
        return (i, Drive::Live);
    }
    match find("Static", FLAG_PER_LED | FLAG_MODE_SPECIFIC) {
        Some(i) => (i, Drive::Still),
        None => (0, Drive::None),
    }
}

/// Anakartlardaki fan/şerit başlıklarının OpenRGB'deki adları: ASUS "Aura Addressable 1",
/// MSI "JRAINBOW1", Gigabyte "D_LED1", ASRock "Addressable Header 1"...
const HEADER_NAMES: [&str; 13] = [
    "header",
    "addressable",
    "argb",
    "hdr",
    "led_c",
    "d_led",
    "strip",
    "jrgb",
    "jrainbow",
    "jcorsair",
    "jaf",
    "channel",
    "fan",
];

fn auto_group(d: &Device, z: &Zone) -> Group {
    match d.kind {
        TYPE_DRAM => Group::Ram,
        TYPE_MOTHERBOARD => {
            let name = z.name.to_lowercase();
            if z.resizable || HEADER_NAMES.iter().any(|h| name.contains(h)) { Group::Fan } else { Group::Anakart }
        }
        TYPE_COOLER | TYPE_CASE | TYPE_LEDSTRIP => Group::Fan,
        _ => Group::Diger,
    }
}

pub fn build(devs: &[Device], conf: &BTreeMap<String, ZoneConf>) -> Vec<ZoneView> {
    let mut out = Vec::new();
    let mut seen: HashMap<&str, u32> = HashMap::new();
    let mut segs: HashMap<Group, u32> = HashMap::new();
    for (dev, d) in devs.iter().enumerate() {
        let nth = seen.entry(&d.name).or_default();
        *nth += 1;
        let (_, drive) = pick_mode(d);
        let mut start = 0;
        for (index, z) in d.zones.iter().enumerate() {
            let key = format!("{}#{nth}/{index}", d.name);
            let conf = conf.get(&key).copied().unwrap_or_default();
            let n = z.color_count();
            let group = conf.group.unwrap_or_else(|| auto_group(d, z));
            let segments = conf.fans.clamp(1, n.max(1) as u32);
            let base = segs.entry(group).or_default();
            let leds = place(n, segments as usize, *base);
            *base += segments;
            out.push(ZoneView {
                key,
                device: d.name.clone(),
                name: z.name.clone(),
                group,
                led_count: z.leds_count,
                max_leds: z.leds_max,
                resizable: z.resizable,
                segments,
                drive,
                conf,
                leds,
                dev,
                index,
                start,
            });
            start += n;
        }
    }
    out
}

/// n LED'i parçalara böler; tam bölünmese de her LED bir parçaya düşer.
fn place(n: usize, segments: usize, base: u32) -> Vec<Led> {
    (0..n)
        .map(|i| {
            let s = i * segments / n;
            let lo = (s * n).div_ceil(segments);
            let hi = ((s + 1) * n).div_ceil(segments);
            let seg = base + s as u32;
            Led { seg, pos: (i - lo) as f32 / (hi - lo) as f32, seed: seg * 1000 + i as u32 }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(name: &str, min: u32, max: u32, count: u32) -> Zone {
        Zone {
            name: name.into(),
            leds_min: min,
            leds_max: max,
            leds_count: count,
            resizable: min != max,
            effects_only: false,
        }
    }

    fn mode(name: &str, flags: u32) -> Mode {
        Mode { name: name.into(), flags, ..Mode::default() }
    }

    #[test]
    fn groups_by_type_and_header_name() {
        let board = Device {
            kind: TYPE_MOTHERBOARD,
            name: "Kart".into(),
            zones: vec![
                zone("Aura Mainboard", 5, 5, 5),
                zone("Aura Addressable 1", 0, 120, 24),
                zone("JRGB1", 1, 1, 1),
                zone("IO Cover", 4, 4, 4),
            ],
            ..Device::default()
        };
        let stick = |n: &str| Device {
            kind: TYPE_DRAM,
            name: n.into(),
            zones: vec![zone("DRAM", 8, 8, 8)],
            ..Device::default()
        };
        let mut conf = BTreeMap::new();
        conf.insert("Kart#1/1".to_string(), ZoneConf { group: None, fans: 2, leds: 12 });
        conf.insert("Kart#1/3".to_string(), ZoneConf { group: Some(Group::Fan), fans: 0, leds: 0 });
        let z = build(&[board, stick("ENE"), stick("ENE")], &conf);
        let groups: Vec<_> = z.iter().map(|z| z.group).collect();
        use Group::*;
        assert_eq!(groups, [Anakart, Fan, Fan, Fan, Ram, Ram]);
        assert_eq!(z[2].start, 29);
        // Aynı adlı iki modül ayrı anahtar ve ardışık parça alır.
        assert_eq!((z[4].key.as_str(), z[5].key.as_str()), ("ENE#1/0", "ENE#2/0"));
        assert_eq!((z[4].leds[0].seg, z[5].leds[0].seg), (0, 1));
        // İki fan: 12. LED ikinci fanın başıdır.
        assert_eq!((z[1].leds[11].seg, z[1].leds[12].seg, z[1].leds[12].pos), (0, 1, 0.0));
    }

    #[test]
    fn uneven_split_covers_every_segment() {
        let l = place(10, 3, 0);
        assert!(l.iter().all(|l| (0.0..1.0).contains(&l.pos)));
        assert_eq!((0..3).map(|s| l.iter().filter(|l| l.seg == s).count()).collect::<Vec<_>>(), [4, 3, 3]);
    }

    #[test]
    fn static_only_devices_never_get_animation() {
        let d = |modes| Device { modes, ..Device::default() };
        assert_eq!(pick_mode(&d(vec![mode("Static", FLAG_PER_LED), mode("Direct", FLAG_PER_LED)])), (1, Drive::Live));
        assert_eq!(pick_mode(&d(vec![mode("Off", 0), mode("Static", FLAG_MODE_SPECIFIC)])), (1, Drive::Still));
        assert_eq!(pick_mode(&d(vec![mode("Rainbow", 0)])).1, Drive::None);
    }
}
