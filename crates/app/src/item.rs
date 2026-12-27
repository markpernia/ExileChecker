//! English item text. All fields borrow the single copy being inspected.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Currency,
    Gem,
    DivinationCard,
}
impl Rarity {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "Normal" => Self::Normal,
            "Magic" => Self::Magic,
            "Rare" => Self::Rare,
            "Unique" => Self::Unique,
            "Currency" => Self::Currency,
            "Gem" => Self::Gem,
            "Divination Card" => Self::DivinationCard,
            _ => return None,
        })
    }
}
#[derive(Debug)]
pub struct Item<'a> {
    pub class: &'a str,
    pub rarity: Rarity,
    pub name: &'a str,
    pub base: Option<&'a str>,
    pub stack: Option<(u32, u32)>,
    pub level: Option<u8>,
    pub quality: Option<i16>,
    pub unidentified: bool,
    pub corrupted: bool,
    pub properties: Vec<(&'a str, &'a str)>,
    pub implicit: Vec<&'a str>,
    pub explicit: Vec<&'a str>,
    pub augments: Vec<&'a str>,
    headers: Vec<(&'a str, ModInfo)>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ModInfo {
    pub generation: Option<&'static str>,
    pub tier: Option<u8>,
    pub source: Option<&'static str>,
}
impl ModInfo {
    fn parse(header: &str) -> Self {
        let kind = header.split(['"', '(', '—']).next().unwrap_or("").trim();
        let generation = if kind.contains("Prefix Modifier") {
            Some("PREFIX")
        } else if kind.contains("Suffix Modifier") {
            Some("SUFFIX")
        } else {
            None
        };
        let source = if kind.contains("Implicit Modifier") {
            Some("implicit")
        } else if kind.contains("Fractured") {
            Some("fractured")
        } else if kind.contains("Desecrated") {
            Some("desecrated")
        } else if kind.contains("Crafted") {
            Some("crafted")
        } else if kind.contains("Enhancement") || kind.contains("Enchant Modifier") {
            Some("enchant")
        } else if kind.contains("Rune Modifier") || kind.contains("Augment Modifier") {
            Some("rune")
        } else {
            None
        };
        let tier = header
            .split_once("(Tier:")
            .and_then(|(_, v)| v.split_once(')'))
            .and_then(|(v, _)| v.trim().parse::<u8>().ok())
            .filter(|&t| t > 0);
        Self {
            generation,
            tier,
            source,
        }
    }
}

fn number(s: &str) -> Option<u32> {
    let s = s.trim();
    if !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}
fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && s.chars().any(|c| c.is_ascii_alphabetic())
        && !s.contains(['\t', '<', '>', '/', '\\'])
}
fn stat_line(s: &str) -> bool {
    s.starts_with(['+', '-'])
        || s.as_bytes()[0].is_ascii_digit()
        || [
            "Adds ",
            "Gain ",
            "Grants ",
            "Has ",
            "Cannot ",
            "You ",
            "Enemies ",
            "Attacks ",
            "Skills ",
            "Recover ",
            "All ",
            "Hits ",
            "Minions ",
            "While ",
            "Uses ",
            "Socketed ",
            "Every ",
            "Maximum ",
            "Always ",
            "Converts ",
            "Causes ",
        ]
        .iter()
        .any(|p| s.starts_with(p))
}

// Advanced copies annotate fixed effects. The annotation is not part of
// the trade stat name. Strip only this exact trailing marker.
pub fn modifier_text(line: &str) -> &str {
    [
        " — Unscalable Value",
        " – Unscalable Value",
        " - Unscalable Value",
    ]
    .into_iter()
    .find_map(|s| line.strip_suffix(s))
    .unwrap_or(line)
}

// A unique can have several modifier groups before its flavour text. Judge
// each later group as a whole so fixed lines next to numeric rolls survive.
fn finish_section(item: &mut Item<'_>, start: usize) {
    if item.rarity != Rarity::Unique || start == 0 || start == item.explicit.len() {
        return;
    }
    let has_modifier = item.explicit[start..].iter().any(|line| {
        item.header(line).is_some()
            || line.bytes().any(|b| b.is_ascii_digit())
            || line.ends_with("(desecrated)")
            || line.ends_with("(fractured)")
            || include_str!("trade/modifiers.txt").lines().any(|row| {
                row.split_once('|')
                    .is_some_and(|(template, _)| template.eq_ignore_ascii_case(modifier_text(line)))
            })
    });
    if !has_modifier {
        item.explicit.truncate(start);
    }
}

pub fn parse(input: &str) -> Option<Item<'_>> {
    if input.len() > 65536
        || input.chars().any(|c| {
            (c.is_control() && !matches!(c, '\n' | '\r'))
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    let mut lines = input
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let class = lines.next()?.strip_prefix("Item Class: ")?;
    if !label(class) || class.contains(':') {
        return None;
    }
    let rarity = Rarity::parse(lines.next()?.strip_prefix("Rarity: ")?)?;
    let mut name = lines.next()?;
    if name.starts_with("You cannot use this item") {
        if lines.next()? != "--------" {
            return None;
        }
        name = lines.next()?;
    }
    if !label(name) {
        return None;
    }
    let second = lines.next()?;
    let base = if second == "--------" {
        // A magic item's displayed name may include affixes. Never guess its base.
        (rarity != Rarity::Magic).then_some(name)
    } else {
        if !label(second) || lines.next()? != "--------" {
            return None;
        }
        Some(second)
    };
    let mut item = Item {
        class,
        rarity,
        name,
        base,
        stack: None,
        level: None,
        quality: None,
        unidentified: false,
        corrupted: false,
        properties: vec![],
        implicit: vec![],
        explicit: vec![],
        augments: vec![],
        headers: vec![],
    };
    let mut requirements = false;
    let mut section_start = 0;
    let mut header = None;
    let mut in_stats = false;
    let mut body = false;
    for (i, line) in lines.enumerate() {
        if i >= 256 || line.len() > 1024 {
            return None;
        }
        if line == "--------" {
            header = None;
            requirements = false;
            in_stats = false;
            finish_section(&mut item, section_start);
            section_start = item.explicit.len();
            continue;
        }
        body = true;
        if line.starts_with('{') {
            header = line.strip_suffix('}').map(ModInfo::parse);
            continue;
        }
        if let Some(info) = header {
            item.headers.push((line, info));
        }
        match line {
            "Unidentified" => item.unidentified = true,
            "Corrupted" => item.corrupted = true,
            "Requirements:" => requirements = true,
            _ if line.starts_with("Item Class:") || line.starts_with("Rarity:") => return None,
            _ if line.starts_with("Stack Size:") => {
                let (n, max) = line.strip_prefix("Stack Size:")?.split_once('/')?;
                let (n, max) = (number(n)?, number(max)?);
                if n == 0 || n > max || item.stack.replace((n, max)).is_some() {
                    return None;
                }
            }
            _ if line.starts_with("Item Level:") => {
                let level = u8::try_from(number(line.strip_prefix("Item Level:")?)?).ok()?;
                if level == 0 || item.level.replace(level).is_some() {
                    return None;
                }
            }
            _ if line.starts_with("Quality:") => {
                let value = line
                    .strip_prefix("Quality:")?
                    .split_whitespace()
                    .next()?
                    .strip_suffix('%')?
                    .parse()
                    .ok()?;
                if item.quality.replace(value).is_some() {
                    return None;
                }
            }
            _ if requirements => continue,
            _ if line.starts_with("Note:")
                || line.starts_with("Price:")
                || matches!(
                    line,
                    "Mirrored"
                        | "Split"
                        | "Sanctified"
                        | "Fractured Item"
                        | "Desecrated"
                        | "Foil"
                        | "Unmodifiable"
                ) =>
            {
                continue;
            }
            _ if let Some(value) = line.strip_prefix("Grants Skill: ") => {
                item.properties.push(("Grants Skill", value))
            }
            _ if line.ends_with("(implicit)") => item
                .implicit
                .push(line.trim_end_matches("(implicit)").trim()),
            _ if [
                "(rune)",
                "(added rune)",
                "(enchant)",
                "(augment)",
                "(soul core)",
            ]
            .iter()
            .any(|tag| line.ends_with(tag)) =>
            {
                item.augments.push(line)
            }
            _ if let Some((key, value)) = line.split_once(": ")
                && matches!(
                    key,
                    "Armour"
                        | "Evasion Rating"
                        | "Energy Shield"
                        | "Ward"
                        | "Block Chance"
                        | "Physical Damage"
                        | "Elemental Damage"
                        | "Fire Damage"
                        | "Cold Damage"
                        | "Lightning Damage"
                        | "Chaos Damage"
                        | "Critical Hit Chance"
                        | "Critical Strike Chance"
                        | "Attacks per Second"
                        | "Attacks per Second (augmented)"
                        | "Reload Time"
                        | "Spirit"
                        | "Sockets"
                        | "Level"
                        | "Weapon Range"
                        | "Chance to Block"
                ) =>
            {
                item.properties.push((key, value));
            }
            _ if item.level.is_some()
                && rarity != Rarity::Normal
                && (in_stats
                    || stat_line(line)
                    || matches!(rarity, Rarity::Rare | Rarity::Unique)) =>
            {
                in_stats = true;
                item.explicit.push(line);
            }
            _ => {}
        }
    }
    finish_section(&mut item, section_start);
    if !body
        || (class == "Stackable Currency" && (rarity != Rarity::Currency || item.stack.is_none()))
    {
        return None;
    }
    if matches!(
        rarity,
        Rarity::Normal | Rarity::Magic | Rarity::Rare | Rarity::Unique
    ) && item.level.is_none()
        && item.properties.is_empty()
        && item.stack.is_none()
        && !item.unidentified
        && item.implicit.is_empty()
    {
        return None;
    }
    if matches!(rarity, Rarity::Rare | Rarity::Unique)
        && item.base == Some(item.name)
        && !item.unidentified
    {
        return None;
    }
    if item.unidentified {
        item.explicit.clear();
    }
    Some(item)
}

impl Item<'_> {
    pub fn header(&self, line: &str) -> Option<ModInfo> {
        // Distinguish identical text in different modifier groups.
        self.headers
            .iter()
            .find(|(raw, _)| raw.as_ptr() == line.as_ptr())
            .map(|(_, info)| *info)
    }
    pub fn summary(&self) -> [String; 2] {
        let mut title = if self.unidentified {
            format!("Unidentified · {}", self.base.unwrap_or(self.class))
        } else if let Some((n, _)) = self.stack {
            format!("{n}× {}", self.name)
        } else {
            self.name.to_string()
        };
        if title.chars().count() > 40 {
            title = title.chars().take(39).chain(['…']).collect();
        }
        let mut details = vec![
            format!("{:?}", self.rarity),
            self.base
                .filter(|b| *b != self.name)
                .unwrap_or(self.class)
                .to_owned(),
        ];
        if let Some(n) = self.level {
            details.push(format!("iLvl {n}"))
        }
        if let Some(n) = self.quality {
            details.push(format!("{n}% quality"))
        }
        if self.corrupted {
            details.push("Corrupted".into())
        }
        [title, details.join(" · ")]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOOTS: &str = "Item Class: Boots
Rarity: Rare
Doom Pace
Armoured Boots
--------
Quality: +20% (augmented)
Armour: 482 (augmented)
--------
Requirements:
Level: 75
Str: 125
--------
Sockets: S S
--------
Item Level: 82
--------
+12% to Cold Resistance (rune)
--------
+15 to Strength (implicit)
--------
+125 to maximum Life
35% increased Movement Speed
+38% to Fire Resistance
--------
Corrupted";
    #[test]
    fn rare_armour_regions() {
        let text = BOOTS.replace('\n', "\r\n");
        let i = parse(&text).unwrap();
        assert_eq!(
            (i.class, i.name, i.base),
            ("Boots", "Doom Pace", Some("Armoured Boots"))
        );
        assert_eq!(
            (i.rarity, i.level, i.quality),
            (Rarity::Rare, Some(82), Some(20))
        );
        assert_eq!(
            i.properties,
            [("Armour", "482 (augmented)"), ("Sockets", "S S")]
        );
        assert_eq!(i.implicit, ["+15 to Strength"]);
        assert_eq!(i.explicit.len(), 3);
        assert_eq!(i.augments.len(), 1);
        assert!(i.corrupted && !i.unidentified);
        assert!(i.summary()[1].ends_with("Corrupted"));
    }
    #[test]
    fn unique_sections_keep_unmapped_lines_with_rolls_and_skip_prose() {
        let text = "Item Class: Rings\nRarity: Unique\nSample\nGold Ring\n--------\nItem Level: 80\n--------\n+12 to Strength\n--------\nUncatalogued fixed effect\n+10 to maximum Life\n--------\nA line of flavour text.";
        let item = parse(text).unwrap();
        assert_eq!(
            item.explicit,
            [
                "+12 to Strength",
                "Uncatalogued fixed effect",
                "+10 to maximum Life"
            ]
        );
    }
    #[test]
    fn unique_and_unidentified() {
        let text = "Item Class: Amulets\nRarity: Unique\nAstramentis\nStellar Amulet\n--------\nItem Level: 79\n--------\n+12 to all Attributes (implicit)\n--------\n+90 to all Attributes\n--------\nA line of flavour text.\n--------\nCorrupted";
        let i = parse(text).unwrap();
        assert_eq!(i.explicit, ["+90 to all Attributes"]);
        assert!(i.corrupted);
        let hidden = "Item Class: Rings\nRarity: Unique\nGold Ring\n--------\nItem Level: 55\n--------\nUnidentified";
        let i = parse(hidden).unwrap();
        assert!(i.unidentified && i.explicit.is_empty());
        assert_eq!(i.summary()[0], "Unidentified · Gold Ring");
        assert!(parse(hidden.trim_end_matches("Unidentified")).is_none());
    }
    #[test]
    fn normal_and_magic_weapons() {
        let normal = "Item Class: Bows\nRarity: Normal\nDualstring Bow\n--------\nPhysical Damage: 120-240\nAttacks per Second: 1.50\n--------\nItem Level: 81";
        let i = parse(normal).unwrap();
        assert_eq!(i.properties.len(), 2);
        assert_eq!(i.base, Some("Dualstring Bow"));
        let magic = normal
            .replace("Normal", "Magic")
            .replace("Dualstring Bow", "Dualstring Bow of Haste")
            + "\n--------\n10% increased Attack Speed";
        let i = parse(&magic).unwrap();
        assert_eq!(i.rarity, Rarity::Magic);
        assert_eq!(i.base, None);
        assert_eq!(i.explicit, ["10% increased Attack Speed"]);
    }
    #[test]
    fn stacks_and_tiers() {
        for n in ["5 / 10", "5/10"] {
            let text = format!(
                "\u{feff}Item Class: Stackable Currency\nRarity: Currency\nGreater Exalted Orb\n--------\nStack Size: {n}\n--------\nRight click this item to apply it."
            );
            let i = parse(&text).unwrap();
            assert_eq!(i.stack, Some((5, 10)));
            assert_eq!(i.summary()[0], "5× Greater Exalted Orb");
            assert!(i.explicit.is_empty());
        }
    }
    #[test]
    fn rejects_invalid_and_duplicated_fields() {
        for s in [
            "0/10",
            "2/1",
            "2",
            "-5/10",
            "3/0",
            "4294967296/1",
            "1/1\nStack Size: 1/1",
        ] {
            assert!(parse(&format!("Item Class: Stackable Currency\nRarity: Currency\nChaos Orb\n--------\nStack Size: {s}")).is_none());
        }
        for text in [
            "",
            "copied chat",
            "Item Class: Rings\nRarity: Magic\nRing\n--------\nunrelated content",
            "Item Class: Boots\nRarity: Rare\nDoom Pace",
            "Item Class: Bows\nRarity: Invalid\nBow\n--------\nItem Level: 79",
        ] {
            assert!(parse(text).is_none());
        }
        for extra in [
            "\nItem Level: 2",
            "\nQuality: +30%",
            "\nItem Class: Rings",
            "\0",
            "\u{202e}",
        ] {
            assert!(parse(&format!("{BOOTS}{extra}")).is_none());
        }
        assert!(parse(&format!("{BOOTS}{}", "a".repeat(65536))).is_none());
    }
    #[test]
    fn cannot_use_and_advanced_modifiers() {
        let text = BOOTS
            .replace(
                "Doom Pace",
                "You cannot use this item. Its stats will be ignored\n--------\nDoom Pace",
            )
            .replace(
                "+125 to maximum Life",
                "{ Prefix Modifier }\n+125 to maximum Life",
            );
        assert_eq!(parse(&text).unwrap().explicit.len(), 3);
    }
}
