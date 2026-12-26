//! Equipment filters shared by browser searches and opt-in listing snapshots.
pub mod live;
use crate::item::{Item, Rarity};
use serde_json::{Value, json};
use std::fmt::Write;
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

pub struct Search {
    base: String,
    unique: Option<String>,
    corrupted: bool,
    filters: Vec<Filter>,
}
struct Filter {
    label: &'static str,
    field: Field,
    min: u32,
}
enum Field {
    Equipment(&'static str),
    Stat(u32),
}

// Only exact, single-value explicit lines. Local and global modifiers with
// identical wording must not be interchanged.
fn affix(line: &str, weapon: bool) -> Option<Filter> {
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
    Some(Filter {
        label,
        field: Field::Stat(id),
        min: if label.ends_with("lvl") { n } else { floor(n) },
    })
}
fn floor(n: u32) -> u32 {
    (n * 8 / 10).max(1)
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
        let mut search = Self {
            base: base.into(),
            unique: (item.rarity == Rarity::Unique).then(|| item.name.to_owned()),
            corrupted: item.corrupted,
            filters: vec![],
        };
        if search.unique.is_some() {
            return Some(search);
        }
        let weapon = kind == "UniqueWeapons";
        if weapon && let Some(n) = dps(item) {
            search.filters.push(Filter {
                label: "DPS",
                field: Field::Equipment("dps"),
                min: floor(n),
            });
        }
        for &(name, v) in &item.properties {
            let (label, key) = match name {
                "Armour" => ("Armour", "ar"),
                "Evasion Rating" => ("Evasion", "ev"),
                "Energy Shield" => ("ES", "es"),
                _ => continue,
            };
            if let Ok(n @ 1..=100000) = v.trim_end_matches(" (augmented)").parse::<u32>() {
                search.filters.push(Filter {
                    label,
                    field: Field::Equipment(key),
                    min: floor(n),
                });
            }
        }
        search
            .filters
            .extend(item.explicit.iter().filter_map(|s| affix(s, weapon)));
        search.filters.sort_by_key(|f| match f.label {
            "DPS" | "Move %" => 0,
            l if l.ends_with("lvl") => 0,
            "Life" | "ES" | "Spell %" => 1,
            "Armour" | "Evasion" | "Chaos res" | "Attack %" | "Cast %" => 2,
            _ => 3,
        });
        let mut seen = std::collections::BTreeSet::new();
        search.filters.retain(|f| seen.insert(f.label));
        search.filters.truncate(3);
        Some(search)
    }
    pub fn hint(&self) -> String {
        if self.filters.is_empty() {
            return "Ctrl+F7 · Open PoE 2 Trade in browser".into();
        }
        "Ctrl+F7 · Compare on Trade   Ctrl+F6 · Base only".into()
    }
    pub fn can_broaden(&self) -> bool {
        !self.filters.is_empty()
    }
    pub fn criteria(&self) -> String {
        if self.filters.is_empty() {
            return "Same base, rarity and corruption · No stat filters".into();
        }
        self.filters
            .iter()
            .map(|f| format!("{} ≥{}", f.label, f.min))
            .collect::<Vec<_>>()
            .join(" · ")
    }
    fn query(&self, broad: bool) -> Value {
        let mut stats = vec![];
        let mut equipment = json!({});
        if !broad {
            for f in &self.filters {
                match f.field {
                    Field::Equipment(key) => equipment[key] = json!({"min":f.min}),
                    Field::Stat(id) => stats
                        .push(json!({"id":format!("explicit.stat_{id}"),"value":{"min":f.min}})),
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
            || (broad && self.filters.is_empty())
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
        assert!(s.filters.is_empty());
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
