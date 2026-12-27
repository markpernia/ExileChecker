//! Session-only drafts. The shared trade query changes only on Search.
use super::{Field, Filter, Search};
use crate::item::Item;
pub const PAGE: usize = 9;
pub const TOP: f32 = 158.;
pub const STEP: f32 = 50.;

// Advanced copies can include the tier range directly after the actual roll.
fn roll_text(line: &str) -> (String, String) {
    let mut result = String::new();
    let mut ranges = Vec::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('(') {
        result.push_str(before);
        if before.ends_with(|c: char| c.is_ascii_digit())
            && let Some((range, tail)) = after.split_once(')')
            && let Some((lo, hi)) = range.split_once('-')
            && [lo, hi]
                .iter()
                .all(|v| v.parse::<f64>().is_ok_and(|n| n.is_finite()))
        {
            ranges.push(range);
            rest = tail;
        } else {
            result.push('(');
            rest = after;
        }
    }
    result.push_str(rest);
    (
        result.split_whitespace().collect::<Vec<_>>().join(" "),
        ranges.join(" / "),
    )
}

// English templates from Exiled Exchange 2 (EE2-LICENSE.txt).
// First flag selects local weapon/armour/sceptre (lowercase) or non-local (uppercase).
// Remaining flags identify supported trade namespaces, h denotes enchant.
fn mapped(line: &str, source: &'static str, kind: &str, class: &str) -> Option<Filter> {
    if line.len() > 160 || line.contains('#') {
        return None;
    }
    let line = line.trim_end_matches(" (augmented)");
    let mut pattern = String::new();
    let mut rest = line;
    let mut rolls = Vec::new();
    while let Some(i) = rest.find(|c: char| c.is_ascii_digit()) {
        if rolls.len() == 2 || rest[..i].ends_with('-') {
            return None;
        }
        pattern.push_str(rest[..i].trim_end_matches('+'));
        pattern.push('#');
        rest = &rest[i..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        let n = rest[..end].parse::<f64>().ok()?;
        if !(0.01..=100000.).contains(&n) {
            return None;
        }
        rolls.push(n);
        rest = &rest[end..];
    }
    pattern.push_str(rest);
    let flag = if source == "enchant" {
        'h'
    } else {
        source.chars().next()?
    };
    let mut matches = include_str!("modifiers.txt").lines().filter_map(|row| {
        let (template, flags) = row.split_once('|')?;
        if !template.eq_ignore_ascii_case(&pattern) {
            return None;
        }
        let (flags, id) = flags.split_once('|')?;
        let local = match flags.as_bytes()[0] {
            b'w' => kind == "UniqueWeapons",
            b'W' => kind != "UniqueWeapons",
            b'a' => kind == "UniqueArmours",
            b'A' => kind != "UniqueArmours",
            b's' => class == "Sceptres",
            b'S' => class != "Sceptres",
            _ => true,
        };
        (local && flags[1..].contains(flag)).then_some(id)
    });
    let id = matches.next()?.parse().ok()?;
    if matches.next().is_some() {
        return None;
    }
    let roll = match rolls.as_slice() {
        [] => 0.,
        [n] => *n,
        [a, b] if a <= b => (a + b) / 2.,
        _ => return None,
    };
    let label = pattern
        .trim_start_matches("#% ")
        .trim_start_matches("# ")
        .trim_start_matches("to ")
        .trim_start_matches("increased ");
    let label = match id {
        967627487 => "DoT %",
        3973629633 => "Withered %",
        274716455 => "Spell crit bonus %",
        3695891184 => "Life on kill",
        _ => label,
    };
    Some(Filter::new(label, line, Field::Stat(source, id), roll))
}
fn badge(info: crate::item::ModInfo, unique: bool) -> &'static str {
    match (info.source, info.generation) {
        (Some("fractured"), Some("PREFIX")) => return "FRACTURED PREFIX",
        (Some("fractured"), Some("SUFFIX")) => return "FRACTURED SUFFIX",
        (Some("desecrated"), Some("PREFIX")) => return "DESECRATED PREFIX",
        (Some("desecrated"), Some("SUFFIX")) => return "DESECRATED SUFFIX",
        (Some("crafted"), Some("PREFIX")) => return "CRAFTED PREFIX",
        (Some("crafted"), Some("SUFFIX")) => return "CRAFTED SUFFIX",
        _ => {}
    }
    match info.source {
        Some("rune") => "AUGMENT",
        Some("implicit") => "IMPLICIT",
        Some("enchant") => "ENCHANT",
        Some("fractured") => "FRACTURED",
        Some("desecrated") => "DESECRATED",
        Some("crafted") => "CRAFTED",
        _ => info.generation.unwrap_or(if unique {
            "UNIQUE EXPLICIT"
        } else {
            "EXPLICIT"
        }),
    }
}
impl Search {
    pub(super) fn add_totals(&mut self) {
        let groups: &[(&str, &str, &[u32])] = &[
            (
                "Total maximum Life",
                "pseudo.pseudo_total_life",
                &[3299347043],
            ),
            (
                "Total maximum Mana",
                "pseudo.pseudo_total_mana",
                &[1050105434],
            ),
            (
                "Total Fire Resistance",
                "pseudo.pseudo_total_fire_resistance",
                &[3372524247, 2901986750, 2915988346, 3441501978, 378817135],
            ),
            (
                "Total Cold Resistance",
                "pseudo.pseudo_total_cold_resistance",
                &[4220027924, 2901986750, 2915988346, 4277795662, 3393628375],
            ),
            (
                "Total Lightning Resistance",
                "pseudo.pseudo_total_lightning_resistance",
                &[1671376347, 2901986750, 3441501978, 4277795662, 3465022881],
            ),
            (
                "Total Chaos Resistance",
                "pseudo.pseudo_total_chaos_resistance",
                &[2923486259, 378817135, 3393628375, 3465022881],
            ),
        ];
        for &(name, id, ids) in groups {
            // Never report a partial total for duplicate, negative or unknown rolls.
            let stat = name.trim_start_matches("Total ");
            if self.view_only.iter().any(|(s, _)| {
                s.contains(stat) || (stat.ends_with("Resistance") && s.contains("Resistance"))
            }) {
                continue;
            }
            let mut parts = self
                .filters
                .iter()
                .filter(|f| matches!(f.field, Field::Stat(_,n) if ids.contains(&n)));
            let Some(first) = parts.next() else { continue };
            let mut tier = first.info.tier;
            let mut roll = first.roll;
            for other in parts {
                roll += other.roll;
                tier = None;
            }
            let mut total = Filter::new(name, name, Field::Pseudo(id), roll);
            total.info.tier = tier;
            total.preset(self.tolerance);
            self.filters.push(total);
        }
    }
    pub(super) fn add_optional(&mut self, item: &Item<'_>, kind: &str) {
        if let Some((_, s)) = item.properties.iter().find(|(k, _)| *k == "Sockets") {
            let n = s.split_whitespace().count();
            if (1..=12).contains(&n)
                && s.split_whitespace()
                    .all(|t| t.len() == 1 && t.as_bytes()[0].is_ascii_alphabetic())
            {
                self.filters.push(Filter::new(
                    "Sockets",
                    "Augment sockets",
                    Field::Equipment("rune_sockets"),
                    n as f64,
                ));
            }
        }
        let lines = item
            .explicit
            .iter()
            .map(|&line| (line, "explicit"))
            .chain(item.implicit.iter().map(|&line| (line, "implicit")))
            .chain(item.augments.iter().map(|&line| (line, "rune")));
        for (original, default) in lines {
            let mut info = item.header(original).unwrap_or_default();
            let (normalized, range) = roll_text(original);
            let line = crate::item::modifier_text(&normalized);
            let (line, source) = [
                (" (rune)", "rune"),
                (" (added rune)", "rune"),
                (" (augment)", "rune"),
                (" (soul core)", "rune"),
                (" (enchant)", "enchant"),
                (" (fractured)", "fractured"),
                (" (desecrated)", "desecrated"),
                (" (crafted)", "crafted"),
            ]
            .into_iter()
            .find_map(|(suffix, source)| line.strip_suffix(suffix).map(|s| (s, source)))
            .unwrap_or((line, info.source.unwrap_or(default)));
            let line = crate::item::modifier_text(line);
            info.source = Some(source);
            let short = if source == "explicit" {
                super::affix(line, kind == "UniqueWeapons")
            } else {
                None
            };
            if let Some(mut f) = short.or_else(|| mapped(line, source, kind, item.class))
                && !self.filters.iter().any(|a| a.field == f.field)
            {
                f.info = info;
                f.range = range;
                self.filters.push(f)
            } else {
                self.view_only.push((original.to_owned(), info));
            }
        }
        for &(_, value) in item.properties.iter().filter(|(k, _)| *k == "Grants Skill") {
            if let Some((level, name)) = value
                .trim_end_matches(" (implicit)")
                .strip_prefix("Level ")
                .and_then(|v| v.split_once(' '))
                && let Ok(n @ 1..=100) = level.parse::<u32>()
                && let Some((_, id)) = include_str!("skills.txt")
                    .lines()
                    .filter_map(|s| s.split_once('|'))
                    .find(|(s, _)| s.eq_ignore_ascii_case(name))
                && !self.filters.iter().any(|f| f.field == Field::Skill(id))
            {
                self.filters.push(Filter::new(
                    name,
                    &format!("Grants · {value}"),
                    Field::Skill(id),
                    n as f64,
                ));
            } else {
                self.view_only
                    .push((format!("Grants Skill: {value}"), Default::default()));
            }
        }
    }
    pub fn filter_count(&self) -> usize {
        self.filters.len()
    }
    pub fn row_count(&self) -> usize {
        self.filters.len() + self.view_only.len()
    }
    pub fn selected_count(&self) -> usize {
        self.filters.iter().filter(|f| f.selected).count()
    }
    pub fn instant(&self) -> bool {
        self.instant
    }
}
#[derive(Clone)]
pub struct Editor {
    pub search: Search,
    pub page: usize,
    pub live: bool,
    pub warning: String,
}
pub struct Row<'a> {
    pub range: &'a str,
    pub source: &'static str,
    pub tier: Option<u8>,
    pub selectable: bool,
    pub name: &'a str,
    pub value: String,
    pub min: Option<String>,
    pub on: bool,
}
#[derive(Debug, PartialEq)]
pub enum Event {
    Edit,
    Search,
    Cancel,
}
impl Editor {
    pub fn new(search: &Search, live: bool) -> Self {
        Self {
            search: search.clone(),
            page: 0,
            live,
            warning: String::new(),
        }
    }
    pub fn pages(&self) -> usize {
        self.total_rows().div_ceil(PAGE).max(1)
    }
    pub fn total_rows(&self) -> usize {
        self.search.row_count()
    }
    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.search
            .filters
            .iter()
            .map(|f| Row {
                range: &f.range,
                source: match f.field {
                    Field::Equipment(_) => "PROPERTY",
                    Field::Pseudo(_) => "PSEUDO",
                    Field::Skill(_) => "GRANTED SKILL",
                    Field::Stat(_, _) => badge(f.info, self.search.unique.is_some()),
                },
                tier: f.info.tier,
                selectable: true,
                name: &f.text,
                value: if f.roll == 0. {
                    "Fixed".into()
                } else {
                    f.roll.to_string()
                },
                min: (f.roll != 0.).then(|| f.min.to_string()),
                on: f.selected,
            })
            .chain(self.search.view_only.iter().map(|(name, info)| Row {
                range: "",
                source: badge(*info, self.search.unique.is_some()),
                tier: info.tier,
                selectable: false,
                name,
                value: String::new(),
                min: None,
                on: false,
            }))
            .skip(self.page * PAGE)
            .take(PAGE)
    }
    pub fn count(&self) -> usize {
        self.total_rows().clamp(1, PAGE)
    }
    pub fn height(&self) -> f32 {
        TOP + self.count() as f32 * STEP + 79.
    }
    pub fn tolerance(&self) -> u32 {
        self.search.tolerance
    }
    pub fn click(&mut self, x: f32, y: f32, fast: bool) -> Event {
        self.warning.clear();
        let bottom = self.height();
        if (74.0..103.).contains(&y) {
            if (160.0..307.).contains(&x) {
                self.search.instant = false
            }
            if (313.0..465.).contains(&x) {
                self.search.instant = true
            }
        } else if (107.0..134.).contains(&y) {
            for (i, p) in [80, 90, 100].into_iter().enumerate() {
                let left = 160. + i as f32 * 60.;
                if (left..left + 55.).contains(&x) {
                    self.search.tolerance = p;
                    for f in &mut self.search.filters {
                        f.preset(p)
                    }
                }
            }
            if (358.0..398.).contains(&x) {
                self.page = self.page.saturating_sub(1)
            }
            if (430.0..466.).contains(&x) {
                self.page = (self.page + 1).min(self.pages() - 1)
            }
        } else if (TOP..bottom - 79.).contains(&y) && (12.0..467.).contains(&x) {
            let idx = self.page * PAGE + ((y - TOP) / STEP) as usize;
            if let Some(f) = self.search.filters.get_mut(idx) {
                let delta = if (344.0..375.).contains(&x) {
                    -1.
                } else if x >= 435. {
                    1.
                } else {
                    0.
                };
                if delta == 0. || f.roll == 0. {
                    f.selected = !f.selected
                } else {
                    let p = f.precision();
                    f.min = ((f.min * p).round() + delta * if fast { 10. } else { 1. })
                        .clamp(1., 100000. * p)
                        / p;
                    f.selected = true;
                    self.search.tolerance = 0;
                }
            }
        } else if (bottom - 44.0..bottom - 10.).contains(&y) {
            if (14.0..112.).contains(&x) {
                self.search.instant = true;
                self.search.tolerance = if self.search.rare_wand { 90 } else { 80 };
                for f in &mut self.search.filters {
                    f.selected = f.default_on;
                    f.preset(self.search.tolerance);
                }
                self.page = 0;
            } else if (120.0..220.).contains(&x) {
                return Event::Cancel;
            } else if (229.0..466.).contains(&x) {
                return Event::Search;
            }
        }
        Event::Edit
    }
}

#[cfg(test)]
pub(crate) fn sample() -> Editor {
    let item=crate::item::parse("Item Class: One Hand Maces\nRarity: Unique\nTrenchtimbre\nRuneforged Spiked Club\n--------\nPhysical Damage: 28-62\nAttacks per Second: 1.60\n--------\nSockets: S S\n--------\nItem Level: 80\n--------\nAdds 15 to 25 Physical Damage\n28% increased Attack Speed\n+2 to Level of all Minion Skills\nIncreases and Reductions to Minion Attack Speed also affect you\n--------\nCorrupted").unwrap();
    Editor::new(&Search::new(&item, "UniqueWeapons").unwrap(), true)
}
#[cfg(test)]
pub(crate) fn sceptre_sample() -> Editor {
    let text = "Item Class: Sceptres
Rarity: Unique
Sylvan's Effigy
Stoic Sceptre
--------
Sockets: S S
--------
Item Level: 84
--------
Grants Skill: Level 19 Azmerian Wolf
--------
Allies in your Presence deal 40% increased Damage (rune)
Companions in your Presence Gain 20% of Damage as Extra Damage of a random Element (rune)
--------
Allies in your Presence Regenerate 78.4 Life per second
+6 to all Attributes
Companions deal 63% increased damage to your Marked targets
51(50-75)% increased Spirit
You can have any number of Companions of different types — Unscalable Value
--------
Corrupted";
    Editor::new(
        &Search::new(&crate::item::parse(text).unwrap(), "UniqueWeapons").unwrap(),
        true,
    )
}
#[cfg(test)]
pub(crate) fn trenchtimbre_sample() -> Editor {
    let text = "Item Class: One Hand Maces
Rarity: Unique
Trenchtimbre
Runeforged Spiked Club
--------
Quality: +20% (augmented)
Physical Damage: 90-175
Attacks per Second: 1.60
--------
Sockets: S S
--------
Item Level: 79
--------
Minions Gain 20% of their Physical Damage as Extra Lightning Damage (rune)
--------
25% increased Melee Strike Range with this weapon (implicit)
--------
+2 to Level of all Minion Skills
27% increased Attack Speed
Adds 15 to 25 Physical Damage
--------
Increases and Reductions to Minion Attack Speed also affect you — Unscalable Value
--------
Corrupted";
    Editor::new(
        &Search::new(&crate::item::parse(text).unwrap(), "UniqueWeapons").unwrap(),
        true,
    )
}
#[cfg(test)]
pub(crate) fn advanced_sample() -> Editor {
    let text = r#"Item Class: Helmets
Rarity: Rare
Sample Guard
Iron Crown
--------
Evasion Rating: 812 (augmented)
--------
Item Level: 80
--------
+12% to Chaos Resistance (rune)
--------
{ Prefix Modifier "Sample" (Tier: 1) — Life }
+129(120-139) to maximum Life
{ Prefix Modifier "Sample" (Tier: 2) — Mana }
+30(25-35) to maximum Mana
{ Suffix Modifier "Sample" (Tier: 3) — Resistance }
+18(15-20)% to Chaos Resistance"#;
    Editor::new(
        &Search::new(&crate::item::parse(text).unwrap(), "UniqueArmours").unwrap(),
        true,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sceptre_spirit_and_companion_effect() {
        let mut e = sceptre_sample();
        assert_eq!(e.search.filter_count(), 9);
        assert!(e.rows().any(|r| r.name == "51% increased Spirit"
            && r.range == "50-75"
            && r.value == "51"
            && r.tier.is_none()));
        for f in &mut e.search.filters {
            f.selected = true;
        }
        let q = e.search.query(false);
        let stats = q["query"]["stats"][0]["filters"].as_array().unwrap();
        assert!(
            stats
                .iter()
                .any(|r| r["id"] == "explicit.stat_3984865854" && r["value"]["min"] == 40)
        );
        assert!(
            stats
                .iter()
                .any(|r| r["id"] == "explicit.stat_603573028" && r.get("value").is_none())
        );
        assert!(matches!(
            mapped(
                "51% increased Spirit",
                "explicit",
                "UniqueArmours",
                "Body Armours"
            )
            .unwrap()
            .field,
            Field::Stat("explicit", 1416406066)
        ));
    }
    #[test]
    fn unique_body_armour_defences_and_augments() {
        let text = "Item Class: Body Armours
Rarity: Unique
Forgotten Warden
Primal Markings
--------
Energy Shield: 253 (augmented)
Evasion Rating: 827 (augmented)
--------
Sockets: S S S
--------
Item Level: 81
--------
5% of Damage taken bypasses Energy Shield (rune)
10% increased Deflection Rating (rune)
--------
157% increased Evasion and Energy Shield
+28 to Dexterity
Companions have 38% increased maximum Life
14% of Damage from Deflected Hits is taken from Damageable Companion's Life before you
--------
Corrupted";
        let s = crate::market::Lookup::from_item(&crate::item::parse(text).unwrap())
            .trade
            .unwrap();
        assert_eq!(s.filter_count(), 9);
        let e = Editor::new(&s, true);
        assert_eq!(
            e.rows().filter(|r| r.source == "UNIQUE EXPLICIT").count(),
            4
        );
        assert_eq!(e.rows().filter(|r| r.source == "AUGMENT").count(), 2);
    }
    #[test]
    fn fixed_unique_effect_uses_presence_without_a_minimum() {
        let mut e = trenchtimbre_sample();
        assert_eq!(e.search.filter_count(), 8);
        assert_eq!(e.total_rows(), 8);
        let i = e
            .rows()
            .position(|r| {
                r.name.ends_with("also affect you")
                    && r.source == "UNIQUE EXPLICIT"
                    && r.tier.is_none()
                    && r.min.is_none()
            })
            .unwrap();
        e.click(40., TOP + i as f32 * STEP + 10., false);
        assert_eq!(
            e.search.query(false)["query"]["stats"][0]["filters"],
            serde_json::json!([{"id":"explicit.stat_2293111154"}])
        );
    }
    #[test]
    fn unique_modifiers_follow_separate_weapon_and_rune_sections() {
        let text = "Item Class: One Hand Maces
Rarity: Unique
Trenchtimbre
Runeforged Spiked Club
--------
Physical Damage: 90-175
Attacks per Second: 1.60
--------
Sockets: S S
--------
Item Level: 79
--------
25% increased Melee Strike Range with this weapon
--------
Minions Gain 20% of their Physical Damage as Extra Lightning Damage (rune)
--------
Adds 15 to 25 Physical Damage
28% increased Attack Speed
+2 to Level of all Minion Skills
--------
Increases and Reductions to Minion Attack Speed also affect you
--------
You cannot hear the trees.
--------
Corrupted";
        let item = crate::item::parse(text).unwrap();
        let s = Search::new(&item, "UniqueWeapons").unwrap();
        assert_eq!(s.filter_count(), 8);
        assert_eq!(s.row_count(), 8);
        assert!(s.corrupted);
        assert_eq!(s.selected_count(), 0);
        assert!(
            s.filters
                .iter()
                .any(|f| f.field == Field::Stat("explicit", 2293111154))
        );
        assert!(
            s.filters
                .iter()
                .any(|f| f.field == Field::Stat("rune", 1433756169))
        );
    }
    #[test]
    fn selectable_unique_mods_and_exact_query() {
        let mut e = sample();
        assert_eq!(e.search.selected_count(), 0);
        assert_eq!(e.rows().count(), 6);
        let initial = e.search.clone();
        e.click(335., 81., false);
        e.click(287., 114., false);
        for i in 1..e.count() {
            e.click(40., TOP + i as f32 * STEP + 10., false);
        }
        let q = e.search.query(false);
        assert_eq!(q["query"]["status"]["option"], "securable");
        assert_eq!(
            q["query"]["filters"]["equipment_filters"]["filters"]["rune_sockets"]["min"],
            2
        );
        let rows = q["query"]["stats"][0]["filters"].as_array().unwrap();
        for (id, n) in [(210067635u32, 28), (2162097452, 2), (1940865751, 20)] {
            assert!(
                rows.iter()
                    .any(|r| r["id"] == format!("explicit.stat_{id}") && r["value"]["min"] == n)
            );
        }
        assert!(
            rows.iter()
                .any(|r| r["id"] == "explicit.stat_2293111154" && r.get("value").is_none())
        );
        assert_eq!(initial.selected_count(), 0);
        let url = e.search.url("Standard", false).unwrap();
        assert!(url.ends_with(&super::super::encode(&q.to_string())));
        assert_eq!(
            e.search.query(true)["query"]["stats"][0]["filters"],
            serde_json::json!([])
        );
        e.click(45., e.height() - 20., false);
        assert_eq!(initial.query(false), e.search.query(false));
    }
    #[test]
    fn instant_default_and_reset() {
        let mut e = sample();
        assert!(e.search.instant());
        e.click(200., 85., false);
        assert_eq!(
            e.search.query(false)["query"]["status"]["option"],
            "available"
        );
        e.click(45., e.height() - 20., false);
        assert_eq!(
            e.search.query(false)["query"]["status"]["option"],
            "securable"
        );
    }
    #[test]
    fn modifiers_preset_and_pages() {
        let mut e = sample();
        let idx = e
            .rows()
            .position(|f| f.name.contains("increased Attack Speed"))
            .unwrap();
        let y = TOP + idx as f32 * STEP + 8.;
        e.click(231., 120., false);
        assert_eq!(e.search.filters[idx].min, 25.);
        e.click(451., y, false);
        assert_eq!(e.search.filters[idx].min, 26.);
        assert!(e.search.filters[idx].selected);
        e.click(350., y, true);
        assert_eq!(e.search.filters[idx].min, 16.);
        e.search.filters.extend(sample().search.filters);
        e.click(445., 115., false);
        assert_eq!(e.page, 1);
        e.click(30., TOP + 10., false);
        assert!(e.search.filters[PAGE].selected);
        assert_eq!(e.click(320., e.height() - 18., false), Event::Search);
        assert_eq!(e.click(150., e.height() - 18., false), Event::Cancel);
    }
    #[test]
    fn full_list_includes_unmapped_duplicate_and_advanced_lines() {
        let text = "Item Class: Rings\nRarity: Rare\nSample Gold\nGold Ring\n--------\nItem Level: 80\n--------\nStrange power: 12% additional effect\n+72(70-79) to maximum Life\n+12 to maximum Life\n-15% to Cold Resistance\nGrants Skill: Level 13 Unknown Spell\n--------\nNote: ~price 5 divine";
        let s = Search::new(&crate::item::parse(text).unwrap(), "UniqueAccessories").unwrap();
        let mut editor = Editor::new(&s, true);
        assert_eq!(editor.total_rows(), 5);
        assert_eq!(s.filter_count(), 1);
        assert_eq!(s.filters[0].roll, 72.);
        assert_eq!(editor.rows().filter(|r| !r.selectable).count(), 4);
        for i in 1..5 {
            editor.click(35., TOP + STEP * i as f32 + 3., false);
        }
        assert_eq!(editor.search.query(false), s.query(false));
        assert!(!s.query(false).to_string().contains("Unknown"));
    }
    #[test]
    fn no_lost_rows_after_four_pages() {
        let mut text = String::from(
            "Item Class: Rings\nRarity: Rare\nSample Gold\nGold Ring\n--------\nItem Level: 80\n--------\n",
        );
        for i in 0..44 {
            text.push_str(&format!("Unmapped modifier {i}\n"));
        }
        text.push_str("+20% to Cold Resistance");
        let s = Search::new(&crate::item::parse(&text).unwrap(), "UniqueAccessories").unwrap();
        let mut editor = Editor::new(&s, true);
        assert_eq!(editor.pages(), 6);
        assert_eq!(s.filter_count(), 2);
        for _ in 1..editor.pages() {
            editor.click(442., 120., false);
        }
        assert_eq!(editor.rows().last().unwrap().name, "Unmapped modifier 43");
    }
    #[test]
    fn source_specific_stat_filters() {
        let text = "Item Class: Rings\nRarity: Rare\nSample Gold\nGold Ring\n--------\nItem Level: 79\n--------\n+14 to maximum Life (implicit)\n--------\n+30% to Cold Resistance (rune)\n--------\n+40 to maximum Life\n+18 to Something Unsupported";
        let mut s = Search::new(&crate::item::parse(text).unwrap(), "UniqueAccessories").unwrap();
        assert_eq!(s.selected_count(), 1);
        assert_eq!(s.filters.len(), 5);
        assert!(
            s.filters
                .iter()
                .any(|f| f.field == Field::Pseudo("pseudo.pseudo_total_life")
                    && f.roll == 54.
                    && !f.selected)
        );
        for f in &mut s.filters {
            f.selected = true
        }
        let q = s.query(false).to_string();
        for key in [
            "implicit.stat_3299347043",
            "rune.stat_4220027924",
            "explicit.stat_3299347043",
        ] {
            assert!(q.contains(key))
        }
        assert!(!q.contains("Unsupported"));
    }
    #[test]
    fn advanced_headers_and_pseudo_search() {
        let mut e = advanced_sample();
        let rows: Vec<_> = e.rows().collect();
        for (name, source, tier) in [
            ("+129 to maximum Life", "PREFIX", Some(1)),
            ("+30 to maximum Mana", "PREFIX", Some(2)),
            ("+18% to Chaos Resistance", "SUFFIX", Some(3)),
            ("+12% to Chaos Resistance", "AUGMENT", None),
            ("Total maximum Mana", "PSEUDO", Some(2)),
            ("Total Chaos Resistance", "PSEUDO", None),
        ] {
            let r = rows.iter().find(|r| r.name == name).unwrap();
            assert_eq!((r.source, r.tier), (source, tier));
        }
        let idx = rows
            .iter()
            .position(|r| r.name == "Total Chaos Resistance")
            .unwrap();
        assert_eq!(rows[idx].value, "30");
        assert!(!rows[idx].on);
        for f in &mut e.search.filters {
            f.selected = false;
        }
        e.click(40., TOP + idx as f32 * STEP + 35., false);
        let q = e.search.query(false);
        assert_eq!(
            q["query"]["stats"][0]["filters"],
            serde_json::json!([{"id":"pseudo.pseudo_total_chaos_resistance","value":{"min":24}}])
        );
        assert!(!q.to_string().contains("Sample"));
    }
}
