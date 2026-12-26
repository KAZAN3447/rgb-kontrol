//! Kullanıcı ayarları ve diske yazılması.

use crate::color::Color;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ops::{Index, IndexMut};
use std::path::Path;
use std::{fs, io};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Ram,
    Anakart,
    Fan,
    Diger,
}

impl Group {
    pub const ALL: [Group; 4] = [Group::Ram, Group::Anakart, Group::Fan, Group::Diger];

    pub fn label(self) -> &'static str {
        match self {
            Group::Ram => "RAM",
            Group::Anakart => "Anakart",
            Group::Fan => "Fanlar",
            Group::Diger => "Diğer",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Sabit,
    Nefes,
    Dongu,
    Gokkusagi,
    Dalga,
    Kuyruk,
    Ates,
    Parilti,
}

impl Effect {
    pub const ALL: [Effect; 8] = [
        Effect::Sabit,
        Effect::Nefes,
        Effect::Dongu,
        Effect::Gokkusagi,
        Effect::Dalga,
        Effect::Kuyruk,
        Effect::Ates,
        Effect::Parilti,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Effect::Sabit => "Sabit",
            Effect::Nefes => "Nefes",
            Effect::Dongu => "Renk döngüsü",
            Effect::Gokkusagi => "Gökkuşağı",
            Effect::Dalga => "Dalga",
            Effect::Kuyruk => "Kuyruklu yıldız",
            Effect::Ates => "Ateş",
            Effect::Parilti => "Parıltı",
        }
    }

    /// Efektin kullandığı renk sayısı.
    pub fn colors(self) -> usize {
        match self {
            Effect::Dongu | Effect::Gokkusagi => 0,
            Effect::Sabit => 1,
            _ => 2,
        }
    }

    pub fn directional(self) -> bool {
        matches!(self, Effect::Gokkusagi | Effect::Dalga | Effect::Kuyruk)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub effect: Effect,
    pub color1: Color,
    pub color2: Color,
    pub speed: u8,      // 1-100
    pub brightness: u8, // 0-100
    #[serde(default)]
    pub reverse: bool,
}

impl Scene {
    const fn new(effect: Effect, color1: Color, color2: Color, speed: u8, brightness: u8) -> Self {
        Scene { effect, color1, color2, speed, brightness, reverse: false }
    }
}

impl Default for Scene {
    fn default() -> Self {
        Scene::new(Effect::Sabit, Color::new(255, 122, 26), Color::BLACK, 40, 80)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupConf {
    pub enabled: bool,
    pub scene: Scene,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Groups {
    ram: GroupConf,
    anakart: GroupConf,
    fan: GroupConf,
    diger: GroupConf,
}

impl Groups {
    fn of(ram: Scene, anakart: Scene, fan: Scene) -> Self {
        let on = |scene| GroupConf { enabled: true, scene };
        // Klavye, fare gibi aygıtlara kullanıcı istemeden dokunma.
        let diger = GroupConf { enabled: false, scene: ram };
        Groups { ram: on(ram), anakart: on(anakart), fan: on(fan), diger }
    }
}

impl Default for Groups {
    fn default() -> Self {
        Groups::of(Scene::default(), Scene::default(), Scene::default())
    }
}

impl Index<Group> for Groups {
    type Output = GroupConf;
    fn index(&self, g: Group) -> &GroupConf {
        match g {
            Group::Ram => &self.ram,
            Group::Anakart => &self.anakart,
            Group::Fan => &self.fan,
            Group::Diger => &self.diger,
        }
    }
}

impl IndexMut<Group> for Groups {
    fn index_mut(&mut self, g: Group) -> &mut GroupConf {
        match g {
            Group::Ram => &mut self.ram,
            Group::Anakart => &mut self.anakart,
            Group::Fan => &mut self.fan,
            Group::Diger => &mut self.diger,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoneConf {
    /// None: tür ve ada göre otomatik.
    pub group: Option<Group>,
    pub fans: u32,
    /// Fan başına LED.
    pub leds: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub groups: Groups,
}

/// NZXT anakartında bir ışığa renk göndermenin yolu; fan testi hangisinin çalıştığını bulur.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Method {
    /// Duran renk belleğe, hareketli renk doğrudan.
    #[default]
    Auto,
    /// Yalnızca bellek. Kalıcı yazıldığı için animasyon gönderilmez.
    Buffer,
    Direct,
    /// Kartın kendi "sabit renk" efekti.
    Effect,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NzxtMethods {
    pub onboard: Method,
    pub headers: Method,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub address: String,
    pub power: bool,
    pub groups: Groups,
    pub zones: BTreeMap<String, ZoneConf>,
    pub profiles: Vec<Profile>,
    pub nzxt: NzxtMethods,
}

impl Default for Config {
    fn default() -> Self {
        use Effect::*;
        let c = Color::new;
        let rainbow = Scene::new(Gokkusagi, c(255, 0, 0), Color::BLACK, 35, 80);
        let fire = Scene::new(Ates, c(255, 42, 0), c(255, 176, 0), 45, 85);
        let ember = Scene::new(Nefes, c(255, 42, 0), c(32, 4, 0), 25, 70);
        let ice = Scene::new(Dalga, c(0, 213, 255), c(0, 24, 255), 30, 80);
        let comet = Scene::new(Kuyruk, Color::WHITE, c(0, 26, 102), 50, 85);
        let night = Scene::new(Sabit, c(255, 90, 0), Color::BLACK, 30, 12);
        let p = |name: &str, groups| Profile { name: name.into(), groups };
        Config {
            address: "127.0.0.1:6742".into(),
            power: true,
            nzxt: NzxtMethods::default(),
            groups: Groups::default(),
            zones: BTreeMap::new(),
            profiles: vec![
                p("Gökkuşağı", Groups::of(rainbow, rainbow, rainbow)),
                p("Kor", Groups::of(fire, ember, fire)),
                p("Buz", Groups::of(ice, ice, comet)),
                p("Gece", Groups::of(night, night, night)),
            ],
        }
    }
}

impl Config {
    fn clamp(&mut self) {
        let fix = |gs: &mut Groups| {
            for g in Group::ALL {
                let s = &mut gs[g].scene;
                s.speed = s.speed.clamp(1, 100);
                s.brightness = s.brightness.min(100);
            }
        };
        fix(&mut self.groups);
        self.profiles.iter_mut().for_each(|p| fix(&mut p.groups));
        for z in self.zones.values_mut() {
            z.fans = z.fans.min(32);
            z.leds = z.leds.min(1000);
        }
    }

    /// Ayarları okur. Dosya bozuksa yedeğe alır ve varsayılanla devam eder.
    pub fn load(path: &Path) -> (Config, Option<String>) {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Config::default(), None),
            Err(e) => return (Config::default(), Some(e.to_string())),
        };
        match serde_json::from_str::<Config>(&text) {
            Ok(mut c) => {
                c.clamp();
                (c, None)
            }
            Err(e) => {
                let _ = fs::rename(path, path.with_extension("bozuk.json"));
                (Config::default(), Some(e.to_string()))
            }
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rgbk-{}-{name}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d.join("ayarlar.json")
    }

    #[test]
    fn round_trip() {
        let p = tmp("rt");
        let mut c = Config::default();
        c.zones.insert("Kart#1/2".into(), ZoneConf { group: Some(Group::Fan), fans: 3, leds: 12 });
        c.groups[Group::Ram].scene.color1 = Color::new(1, 2, 3);
        c.save(&p).unwrap();
        assert_eq!(Config::load(&p), (c, None));
    }

    #[test]
    fn missing_and_partial_files_fall_back() {
        let p = tmp("partial");
        let _ = fs::remove_file(&p);
        assert_eq!(Config::load(&p), (Config::default(), None));
        fs::write(&p, r#"{"power":false}"#).unwrap();
        let (c, e) = Config::load(&p);
        assert!(!c.power && e.is_none());
        assert_eq!(c.groups, Groups::default());
    }

    #[test]
    fn broken_file_is_kept_as_backup() {
        let p = tmp("broken");
        fs::write(&p, "{oops").unwrap();
        let (c, e) = Config::load(&p);
        assert_eq!(c, Config::default());
        assert!(e.is_some());
        assert_eq!(fs::read_to_string(p.with_extension("bozuk.json")).unwrap(), "{oops");
    }
}
