//! Equipment filters shared by browser searches and opt-in listing snapshots.
pub mod editor;
pub mod live;
use crate::item::{Item, Rarity};
use serde_json::{Value, json};
use std::fmt::Write;
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

#[derive(Clone)]
pub struct Search {
    instant: bool,
    rare_wand: bool,
    tolerance: u32,
    base: String,
    unique: Option<String>,
    corrupted: bool,
    filters: Vec<Filter>,
    // Text without a unique trade field stays local and cannot enter a query.
    view_only: Vec<(String, crate::item::ModInfo)>,
}
#[derive(Clone)]
struct Filter {
    range: String,
    info: crate::item::ModInfo,
    label: String,
    text: String,
    field: Field,
    roll: f64,
    min: f64,
    selected: bool,
    default_on: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Pseudo(&'static str),
    Equipment(&'static str),
    Skill(&'static str),
    Stat(&'static str, u32),
}

// Only exact, single-value explicit lines. Local and global modifiers with
// identical wording must not be interchanged.
fn affix(line: &str, weapon: bool) -> Option<Filter> {
    let line = line.trim_end_matches(" (augmented)");
    let s = line.strip_prefix('+').unwrap_or(line);
    let i = s.find(|c: char| !c.is_ascii_digit())?;
    let n = s[..i]
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=100000).contains(n))?;
    let (label, id) = match &s[i..] {
        " to maximum Life" => ("Life", 3299347043),
        " to maximum Mana" => ("Mana", 1050105434),
        "% increased Movement Speed" => ("Move %", 2250533757),
        "% to Fire Resistance" => ("Fire res", 3372524247),
        "% to Cold Resistance" => ("Cold res", 4220027924),
        "% to Lightning Resistance" => ("Light res", 1671376347),
        "% to Chaos Resistance" => ("Chaos res", 2923486259),
        " to Strength" => ("Str", 4080418644),
        " to Dexterity" => ("Dex", 3261801346),
        " to Intelligence" => ("Int", 328541901),
        "% increased Rarity of Items found" => ("Rarity %", 3917489142),
        "% increased Spell Damage" => ("Spell %", 2974417149),
        "% increased Cast Speed" => ("Cast %", 2891184298),
        "% increased Attack Speed" if weapon => ("Attack %", 210067635),
        "% increased Attack Speed" => ("Attack %", 681332047),
        "% increased Elemental Damage with Attacks" => ("Ele %", 387439868),
        " to Level of all Spell Skills" => ("Spell lvl", 124131830),
        " to Level of all Melee Skills" => ("Melee lvl", 9187492),
        " to Level of all Projectile Skills" => ("Proj lvl", 1202301673),
        " to Level of all Minion Skills" => ("Minion lvl", 2162097452),
        " to Level of all Fire Spell Skills" => ("Fire lvl", 591105508),
        " to Level of all Cold Spell Skills" => ("Cold lvl", 2254480358),
        " to Level of all Lightning Spell Skills" => ("Lightning lvl", 1545858329),
        " to Level of all Chaos Spell Skills" => ("Chaos lvl", 4226189338),
        " to Level of all Physical Spell Skills" => ("Phys lvl", 1600707273),
        _ => return None,
    };
    Some(Filter::new(
        label,
        line,
        Field::Stat("explicit", id),
        n as f64,
    ))
}
impl Filter {
    fn new(label: &str, text: &str, field: Field, roll: f64) -> Self {
        let mut f = Self {
            range: String::new(),
            info: Default::default(),
            label: label.into(),
            text: text.into(),
            field,
            roll,
            min: 0.,
            selected: false,
            default_on: false,
        };
        f.preset(80);
        f
    }
    fn precision(&self) -> f64 {
        if self.roll.fract() == 0. {
            1.
        } else if (self.roll * 10.).fract() == 0. {
            10.
        } else {
            100.
        }
    }
    fn preset(&mut self, percent: u32) {
        let p = self.precision();
        self.min = if self.label.ends_with("lvl")
            || self.text.contains(" to Level of ")
            || matches!(
                self.field,
                Field::Equipment("rune_sockets") | Field::Skill(_)
            )
            || percent == 100
            || self.roll == 0.
        {
            self.roll
        } else {
            ((self.roll * p * percent as f64 / 100. + 1e-8)
                .floor()
                .max(1.))
                / p
        };
    }
}
fn dps(item: &Item<'_>) -> Option<u32> {
    let mut speed = None;
    let mut hit = 0u32;
    let elemental = item
        .properties
        .iter()
        .any(|(k, _)| *k == "Elemental Damage");
    for &(k, v) in &item.properties {
        let v = v.trim_end_matches(" (augmented)");
        match k {
            "Attacks per Second" | "Attacks per Second (augmented)" => {
                speed = Some(v.parse::<f64>().ok()?)
            }
            "Fire Damage" | "Cold Damage" | "Lightning Damage" if elemental => continue,
            "Physical Damage" | "Elemental Damage" | "Fire Damage" | "Cold Damage"
            | "Lightning Damage" | "Chaos Damage" => {
                for part in v.split(',') {
                    let (low, high) = part
                        .trim()
                        .trim_end_matches(" (augmented)")
                        .split_once('-')?;
                    let (lo, hi) = (
                        low.trim().parse::<u32>().ok()?,
                        high.trim().parse::<u32>().ok()?,
                    );
                    if hi < lo || hi > 100000 {
                        return None;
                    }
                    hit = hit.checked_add(lo + hi)?;
                }
            }
            _ => {}
        }
    }
    let value = hit as f64 * speed? / 2.;
    (1.0..=100000.0).contains(&value).then_some(value as u32)
}
impl Search {
    pub fn new(item: &Item<'_>, kind: &str) -> Option<Self> {
        if item.unidentified
            || !matches!(item.rarity, Rarity::Rare | Rarity::Unique)
            || kind == "UniqueTablets"
        {
            return None;
        }
        let base = item.base?;
        if base.len() > 100
            || !base
                .chars()
                .all(|c| c.is_alphabetic() || " -'’".contains(c))
        {
            return None;
        }
        let rare_wand = item.class == "Wands" && item.rarity == Rarity::Rare;
        let mut search = Self {
            base: base.into(),
            unique: (item.rarity == Rarity::Unique).then(|| item.name.to_owned()),
            corrupted: item.corrupted,
            filters: vec![],
            view_only: vec![],
            rare_wand,
            instant: true,
            tolerance: if rare_wand { 90 } else { 80 },
        };
        let weapon = kind == "UniqueWeapons";
        if weapon && let Some(n) = dps(item) {
            search.filters.push(Filter::new(
                "DPS",
                "Weapon DPS",
                Field::Equipment("dps"),
                n as f64,
            ));
        }
        for &(name, v) in &item.properties {
            let (label, key) = match name {
                "Armour" => ("Armour", "ar"),
                "Evasion Rating" => ("Evasion", "ev"),
                "Energy Shield" => ("ES", "es"),
                _ => continue,
            };
            if let Ok(n @ 1..=100000) = v.trim_end_matches(" (augmented)").parse::<u32>() {
                search
                    .filters
                    .push(Filter::new(label, name, Field::Equipment(key), n as f64));
            }
        }
        search.add_optional(item, kind);
        search.filters.sort_by_key(|f| match f.label.as_str() {
            "DPS" | "Move %" => 0,
            l if l.ends_with("lvl") => 0,
            "Life" | "ES" | "Spell %" => 1,
            "Armour" | "Evasion" | "Chaos res" | "Attack %" | "Cast %" => 2,
            _ => 3,
        });
        for f in &mut search.filters {
            f.preset(search.tolerance);
        }
        if search.unique.is_none() {
            // Rank all recognized explicit rolls, not just the short-label set.
            search.filters.sort_by_key(|f| match f.field {
                Field::Stat("explicit", _) if f.text.contains(" to Level of ") => 0,
                Field::Equipment("dps") => 0,
                Field::Stat("explicit", 967627487 | 3973629633 | 274716455) if rare_wand => 1,
                Field::Stat("explicit", _) if f.roll > 0. => 2,
                Field::Equipment("ar" | "ev" | "es") => 2,
                _ => 3,
            });
            for f in search
                .filters
                .iter_mut()
                .filter(|f| {
                    matches!(
                        f.field,
                        Field::Equipment("dps" | "ar" | "ev" | "es") | Field::Stat("explicit", _)
                    ) && f.roll > 0.
                })
                .take(if rare_wand { 4 } else { 3 })
            {
                f.default_on = true;
                f.selected = true;
            }
        }
        search.add_totals();
        Some(search)
    }
    pub fn hint(&self) -> String {
        if !self.can_broaden() {
            return "Ctrl+F7 · Open PoE 2 Trade in browser".into();
        }
        "Ctrl+F7 · Compare on Trade   Ctrl+F6 · Base only".into()
    }
    pub fn can_broaden(&self) -> bool {
        self.filters.iter().any(|f| f.selected)
    }
    pub fn criteria(&self) -> String {
        if !self.can_broaden() {
            return "Same base, rarity and corruption · No stat filters".into();
        }
        self.filters
            .iter()
            .filter(|f| f.selected)
            .map(|f| {
                if f.roll == 0. {
                    f.label.clone()
                } else {
                    format!("{} ≥{}", f.label, f.min)
                }
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
    fn query(&self, broad: bool) -> Value {
        let mut stats = vec![];
        let mut equipment = json!({});
        if !broad {
            for f in self.filters.iter().filter(|f| f.selected) {
                let min = if f.min.fract() == 0. {
                    json!(f.min as u32)
                } else {
                    json!(f.min)
                };
                match f.field {
                    Field::Equipment(key) => equipment[key] = json!({"min":min}),
                    Field::Skill(id) | Field::Pseudo(id) => {
                        stats.push(json!({"id":id,"value":{"min":min}}))
                    }
                    Field::Stat(source, id) => {
                        let mut stat = json!({"id":format!("{source}.stat_{id}")});
                        if f.roll > 0. {
                            stat["value"] = json!({"min":min})
                        }
                        stats.push(stat);
                    }
                }
            }
        }
        let rarity = if self.unique.is_some() {
            "unique"
        } else {
            "rare"
        };
        let mut q = json!({"status":{"option":"available"},"type":self.base,
            "stats":[{"type":"and","filters":stats}],
            "filters":{"type_filters":{"filters":{"rarity":{"option":rarity}}},
            "misc_filters":{"filters":{"corrupted":{"option":self.corrupted.to_string()}}}}});
        if self.rare_wand && !broad && self.can_broaden() {
            q.as_object_mut().unwrap().remove("type");
            q["filters"]["type_filters"]["filters"]["category"] = json!({"option":"weapon.wand"});
        }
        if self.instant {
            q["status"]["option"] = json!("securable");
        }
        if let Some(name) = &self.unique {
            q["name"] = json!(name)
        }
        if equipment != json!({}) {
            q["filters"]["equipment_filters"] = json!({"filters":equipment})
        }
        json!({"query":q,"sort":{"price":"asc"}})
    }
    fn url(&self, league: &str, broad: bool) -> Option<String> {
        if league.is_empty()
            || !league.chars().any(char::is_alphanumeric)
            || (broad && !self.can_broaden())
        {
            return None;
        }
        let url = format!(
            "https://www.pathofexile.com/trade2/search/poe2/{}?q={}",
            encode(league),
            encode(&self.query(broad).to_string())
        );
        (url.len() < 2000).then_some(url)
    }
    pub fn open(&self, league: &str, broad: bool) -> Option<bool> {
        let url = self
            .url(league, broad)?
            .encode_utf16()
            .chain([0])
            .collect::<Vec<_>>();
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                windows_sys::w!("open"),
                url.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        Some(result as isize > 32)
    }
}
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char)
        } else {
            write!(out, "%{b:02X}").unwrap()
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::parse;
    fn search(s: &str, kind: &str) -> Search {
        Search::new(&parse(s).unwrap(), kind).unwrap()
    }
    #[test]
    fn boots_filters_and_broader_search() {
        let s = search(
            "Item Class: Boots\nRarity: Rare\nPrivate Name\nIron Greaves\n--------\nArmour: 500 (augmented)\n--------\nItem Level: 80\n--------\n+45% to Cold Resistance (implicit)\n--------\n+40% to Fire Resistance (rune)\n30% increased Movement Speed\n+120 to maximum Life\n+22 to Strength",
            "UniqueArmours",
        );
        assert_eq!(s.criteria(), "Move % ≥24 · Life ≥96 · Armour ≥400");
        let q = &s.query(false)["query"];
        assert_eq!(
            q["filters"]["equipment_filters"]["filters"]["ar"]["min"],
            400
        );
        assert_eq!(
            q["stats"][0]["filters"][0]["id"],
            "explicit.stat_2250533757"
        );
        assert_eq!(q["stats"][0]["filters"].as_array().unwrap().len(), 2);
        let broad = &s.query(true)["query"];
        assert!(broad["filters"]["equipment_filters"].is_null());
        assert_eq!(broad["stats"][0]["filters"], json!([]));
        assert_eq!(broad["type"], "Iron Greaves");
        assert_eq!(
            broad["filters"]["type_filters"]["filters"]["rarity"]["option"],
            "rare"
        );
        let url = s.url("Conquerors of Wraeclast", false).unwrap();
        assert!(url.starts_with(
            "https://www.pathofexile.com/trade2/search/poe2/Conquerors%20of%20Wraeclast?q=%7B"
        ));
        assert!(!url.contains("Private"));
        assert!(!url.contains("Resistance"));
    }
    #[test]
    fn elemental_and_physical_weapon() {
        let s = search(
            "Item Class: Bows\nRarity: Rare\nStorm Edge\nShort Bow\n--------\nPhysical Damage: 100-200 (augmented)\nElemental Damage: 10-20, 20-50 (augmented)\nAttacks per Second: 1.50 (augmented)\n--------\nItem Level: 80\n--------\n+3 to Level of all Projectile Skills\n18% increased Attack Speed",
            "UniqueWeapons",
        );
        assert_eq!(s.criteria(), "DPS ≥240 · Proj lvl ≥3 · Attack % ≥14");
        assert_eq!(
            s.query(false)["query"]["stats"][0]["filters"][1]["id"],
            "explicit.stat_210067635"
        );
    }
    #[test]
    fn exact_unique_corruption_and_safe_encoding() {
        let s = search(
            "Item Class: One Hand Maces\nRarity: Unique\nTrenchtimbre\nRuneforged Spiked Club\n--------\nItem Level: 80\n--------\nCorrupted",
            "UniqueWeapons",
        );
        let q = &s.query(false)["query"];
        assert_eq!(q["name"], "Trenchtimbre");
        assert_eq!(q["type"], "Runeforged Spiked Club");
        assert_eq!(
            q["filters"]["misc_filters"]["filters"]["corrupted"]["option"],
            "true"
        );
        assert!(s.url("Standard", true).is_none());
        assert_eq!(encode("&?# /é"), "%26%3F%23%20%2F%C3%A9");
        assert!(s.url("..", false).is_none());
    }
    #[test]
    fn unknown_mods_and_unidentified_items() {
        let s = search(
            "Item Class: Rings\nRarity: Rare\nSun Grasp\nGold Ring\n--------\nItem Level: 80\n--------\n+20% to Fire Resistance (implicit)\n+50 to maximum Life (rune)\n+70 to Something Else",
            "UniqueAccessories",
        );
        assert!(!s.can_broaden());
        assert!(s.url("Standard", false).is_some());
        assert!(
            Search::new(
                &parse("Item Class: Rings\nRarity: Unique\nGold Ring\n--------\nUnidentified")
                    .unwrap(),
                "UniqueAccessories"
            )
            .is_none()
        );
    }
}
