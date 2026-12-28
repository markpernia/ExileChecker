//! Only the league and category go to the server. Item matching stays local.
use super::*;
use crate::item::{Item as Copied, Rarity};

pub(super) const EXCHANGE: [&str; 15] = [
    "Currency",
    "Fragments",
    "Abyss",
    "UncutGems",
    "LineageSupportGems",
    "Essences",
    "SoulCores",
    "Idols",
    "Runes",
    "Ritual",
    "Expedition",
    "Delirium",
    "Breach",
    "Verisium",
    "Forgemarks",
];
pub(super) const STASH: [&str; 9] = [
    "UniqueWeapons",
    "UniqueArmours",
    "UniqueAccessories",
    "UniqueFlasks",
    "UniqueCharms",
    "UniqueJewels",
    "UniqueSanctumRelics",
    "UniqueTablets",
    "PrecursorTablets",
];

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Trend {
    total_change: Option<f64>,
    #[serde(default)]
    data: Vec<Option<f64>>,
}
impl Trend {
    pub(super) fn valid(&self) -> bool {
        self.data.len() <= 64
            && self
                .data
                .iter()
                .flatten()
                .all(|n| n.is_finite() && n.abs() < 1e9)
            && self
                .total_change
                .is_none_or(|v| v.is_finite() && v.abs() < 1e9)
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Listing {
    name: String,
    base_type: String,
    variant: Option<String>,
    corrupted: bool,
    primary_value: f64,
    listing_count: Option<u32>,
    spark_line: Option<Trend>,
}
#[derive(Deserialize)]
struct Stash {
    core: Core,
    lines: Vec<Listing>,
}
pub(super) fn parse_stash(body: &[u8]) -> Result<Entry> {
    let raw: Stash = serde_json::from_slice(body).map_err(|_| "Invalid stash overview")?;
    if raw.lines.len() > 8192 || raw.core.rates.len() > 256 || raw.core.primary.is_empty() {
        return Err("Invalid stash fields");
    }
    let rate = raw.core.rate("divine").ok_or("Missing Divine rate")?;
    let mut entry = Entry::default();
    let valid = |s: &str| !s.is_empty() && s.len() <= 180 && !s.chars().any(char::is_control);
    for mut line in raw.lines {
        if !valid(&line.name)
            || !valid(&line.base_type)
            || line.variant.as_deref().is_some_and(|s| !valid(s))
            || !valid_rate(line.primary_value * rate)
        {
            continue;
        }
        line.primary_value *= rate;
        line.spark_line = line.spark_line.filter(Trend::valid);
        entry.listings.push(line);
    }
    Ok(entry)
}

// Name-to-category hints from poe.ninja exchange metadata. Never use these
// as price data or send a clipboard-supplied name in a URL.
fn exchange(name: &str) -> Option<&'static str> {
    include_str!("exchange.txt").lines().find_map(|line| {
        let (kind, names) = line.split_once('|')?;
        (EXCHANGE.contains(&kind) && names.split('|').any(|n| n == name)).then_some(kind)
    })
}
fn unique_category(class: &str) -> Option<&'static str> {
    Some(match class {
        "Amulets" | "Rings" | "Belts" => "UniqueAccessories",
        "Jewels" | "Abyss Jewels" => "UniqueJewels",
        "Charms" => "UniqueCharms",
        "Relics" | "Sanctum Relics" => "UniqueSanctumRelics",
        s if s.ends_with("Tablets") => "UniqueTablets",
        s if s.ends_with("Flasks") => "UniqueFlasks",
        "Body Armours" | "Helmets" | "Gloves" | "Boots" | "Quivers" | "Shields" | "Bucklers"
        | "Foci" | "Focuses" | "Targes" | "Tower Shields" | "Crest Shields" => "UniqueArmours",
        s if [
            "Bows",
            "Crossbows",
            "Wands",
            "Staves",
            "Quarterstaves",
            "Sceptres",
            "Spears",
            "Talismans",
            "Swords",
            "Maces",
            "Axes",
            "Daggers",
            "Claws",
            "Flails",
        ]
        .iter()
        .any(|w| s.ends_with(w)) =>
        {
            "UniqueWeapons"
        }
        _ => return None,
    })
}

pub struct Lookup {
    pub summary: [String; 2],
    pub icon: String,
    pub rarity: Rarity,
    pub trade: Option<crate::trade::Search>,
    key: Result<Key>,
}
struct Key {
    kind: &'static str,
    name: String,
    base: Option<String>,
    variant: Option<String>,
    corrupted: bool,
    qty: u32,
}
impl Lookup {
    pub fn from_item(item: &Copied<'_>) -> Self {
        Self {
            summary: item.summary(),
            icon: item_icon(item),
            rarity: item.rarity,
            trade: unique_category(item.class)
                .and_then(|kind| crate::trade::Search::new(item, kind)),
            key: Key::new(item),
        }
    }
}
fn item_icon(item: &Copied<'_>) -> String {
    let representative = match item.class {
        "Rings" => "Ring",
        "Amulets" => "Amulet",
        "Belts" => "Belt",
        "Body Armours" => "Body Armour",
        "Boots" => "Boots",
        "Gloves" => "Gloves",
        "Helmets" => "Helmet",
        "Quivers" => "Quiver",
        "Shields" | "Bucklers" | "Targes" | "Tower Shields" | "Crest Shields" => "Shield",
        "Foci" | "Focuses" => "Focus",
        "One Hand Maces" => "One Hand Mace",
        "Two Hand Maces" => "Two Hand Mace",
        "Bows" => "Bow",
        "Crossbows" => "Crossbow",
        "Wands" => "Wand",
        "Staves" => "Staff",
        "Quarterstaves" => "Quarterstaff",
        "Sceptres" => "Sceptre",
        "Spears" => "Spear",
        "Talismans" => "Talisman",
        s if s.ends_with("Swords") => "Sword",
        _ => return item.name.to_owned(),
    };
    format!("Unique {representative}")
}
impl Key {
    fn new(item: &Copied<'_>) -> Result<Self> {
        if item.unidentified {
            return Err("Identify this item to check its price");
        }
        let mut name = item.name.to_owned();
        let mut variant = None;
        let kind = if item.rarity == Rarity::Unique {
            unique_category(item.class).ok_or("No unique market category")?
        } else if item.class.ends_with("Tablets") {
            variant = Some(format!("{:?}", item.rarity));
            name = item.base.unwrap_or(item.name).to_owned();
            if item.rarity == Rarity::Magic
                && let Some((base, _)) = name.split_once(" of ")
            {
                name = base.to_owned();
            }
            "PrecursorTablets"
        } else if matches!(item.rarity, Rarity::Rare | Rarity::Magic) {
            return Err("No fixed price for this equipment");
        } else if let Some(kind) = exchange(item.name) {
            if (kind == "UncutGems" || item.name == "Thaumaturgic Flux")
                && !item.name.contains("(Level ")
            {
                let level = item
                    .properties
                    .iter()
                    .find(|(k, _)| *k == "Level")
                    .and_then(|(_, v)| v.split_whitespace().next()?.parse::<u8>().ok())
                    .filter(|n| *n > 0)
                    .ok_or("Gem or flux level unavailable")?;
                name = format!("{name} (Level {level})");
            }
            kind
        } else if item.name.contains(" (Level ") && item.name.starts_with("Uncut ") {
            "UncutGems"
        } else if item.name.starts_with("Thaumaturgic Flux (Level ") {
            "Expedition"
        } else if item.rarity == Rarity::Currency {
            "Currency"
        } else {
            return Err("No fixed price for this equipment");
        };
        let base = if kind == "PrecursorTablets" {
            Some(name.clone())
        } else {
            item.base.map(str::to_owned)
        };
        Ok(Self {
            kind,
            name,
            base,
            variant,
            corrupted: item.corrupted,
            qty: item.stack.map_or(1, |s| s.0),
        })
    }
}
struct Estimate<'a> {
    uncorrupted_reference: bool,
    div: f64,
    listings: Option<u32>,
    trend: Option<&'a Trend>,
}
impl Entry {
    fn estimate(&self, key: &Key) -> Option<Estimate<'_>> {
        if STASH.contains(&key.kind) {
            let matching = self.listings.iter().filter(|r| {
                r.name == key.name
                    && Some(&r.base_type) == key.base.as_ref()
                    && r.variant == key.variant
            });
            let mut exact = matching.clone().filter(|r| r.corrupted == key.corrupted);
            let row = match exact.next() {
                Some(row) if exact.next().is_none() => row,
                None if key.corrupted && key.kind.starts_with("Unique") => {
                    let mut references = matching.filter(|r| !r.corrupted);
                    let reference = references.next()?;
                    if references.next().is_some() {
                        return None;
                    }
                    reference
                }
                _ => return None,
            };
            if row.listing_count == Some(0) {
                return None;
            }
            Some(Estimate {
                uncorrupted_reference: row.corrupted != key.corrupted,
                div: row.primary_value,
                listings: row.listing_count,
                trend: row.spark_line.as_ref(),
            })
        } else {
            Some(Estimate {
                uncorrupted_reference: false,
                div: *self.prices.get(&key.name)?,
                listings: None,
                trend: self.trends.get(&key.name),
            })
        }
    }
}

pub(super) fn amount(value: f64, unit: &str) -> String {
    let n = if value < 0.0001 {
        "<0.0001".to_owned()
    } else {
        let decimals = if value < 0.1 {
            4
        } else if value < 10. {
            3
        } else {
            2
        };
        format!("{value:.decimals$}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    };
    format!("{n} {unit}")
}
impl Market {
    pub fn request_ask_rates(&mut self, hwnd: isize, item: &Lookup) {
        // Rare items have no direct market estimate. Their seller comparison
        // still needs the selected league's Currency overview.
        if item.key.is_err() && item.trade.is_some() && self.trade_league().is_some() {
            self.request_for(hwnd, vec!["Currency"]);
        }
    }

    pub fn trade_league(&self) -> Option<&str> {
        let league = self.cache.selected(&self.options)?;
        (self.options.mode == Mode::Online && self.leagues().iter().any(|id| id == league))
            .then_some(league)
    }
    pub fn inspect(&mut self, hwnd: isize, lookup: &Lookup) -> Vec<String> {
        if lookup.trade.is_some() && lookup.key.is_err() && self.trade_league().is_none() {
            self.request_for(hwnd, vec!["Currency"]);
        }
        if let Ok(key) = &lookup.key {
            let mut kinds = vec!["Currency"];
            if key.kind != "Currency" {
                kinds.push(key.kind);
            }
            self.request_for(hwnd, kinds);
        }
        self.item_lines(lookup, now())
    }
    pub fn item_lines(&self, lookup: &Lookup, time: u64) -> Vec<String> {
        let mut lines = self.price_lines(lookup, time);
        if let Some(search) = &lookup.trade {
            if lookup.key.is_err() {
                lines.truncate(2);
                lines.push(search.criteria());
            }
            if let Some(league) = self.trade_league() {
                if lookup.key.is_err() {
                    lines.push(format!("Trade · {league} · Lowest price first"))
                }
                lines.push(search.hint());
            } else if lookup.key.is_err() {
                lines.push(
                    if self.options.mode != Mode::Online {
                        "Trade requires Online mode"
                    } else if self.worker.is_some() {
                        "Loading leagues…"
                    } else {
                        "Select an active league in Market prices"
                    }
                    .into(),
                );
            }
        }
        lines
    }
    fn price_lines(&self, lookup: &Lookup, time: u64) -> Vec<String> {
        let mut lines = lookup.summary.to_vec();
        let key = match &lookup.key {
            Ok(k) => k,
            Err(reason) => {
                lines.push((*reason).into());
                return lines;
            }
        };
        if self.options.mode == Mode::Off {
            lines.push("Pricing off · Enable Market prices in the tray".into());
            return lines;
        }
        let league = self.cache.selected(&self.options).unwrap_or("");
        let available = self
            .cache
            .market_data(&self.options, time)
            .and_then(|(data, rates)| data.get(key.kind).map(|entry| (rates, entry)))
            .filter(|(_, entry)| entry.stamp > 0);
        let Some((rates, entry)) = available else {
            lines.push(
                if self.worker.is_some() {
                    "Loading market prices…"
                } else if self.options.mode == Mode::Cached {
                    "No cached price · Offline"
                } else {
                    self.error.unwrap_or("Market data unavailable")
                }
                .into(),
            );
            return lines;
        };
        let estimate = entry.estimate(key).and_then(|est| {
            let each = rates.quote(est.div, entry)?;
            let total = each.stack(key.qty, time)?;
            valid_rate(each.ex).then_some((est, each, total))
        });
        let Some((est, each, stack)) = estimate else {
            lines.push(if rates.stale_for(entry) && self.worker.is_some() {
                "Refreshing market prices…".into()
            } else {
                format!("No matching quote · {league}")
            });
            return lines;
        };
        let primary = self.options.primary(stack);
        let format_price = |q: Quote| {
            amount(
                q.value(primary).expect("available currency"),
                primary.label(),
            )
        };
        let total = format_price(stack);
        let mut price = if est.uncorrupted_reference {
            format!("Uncorrupted reference  {total}")
        } else if key.qty > 1 {
            format!("{} each · {total} total", format_price(each))
        } else {
            format!("Estimate  {total}")
        };
        for (unit, value) in self.options.conversions(stack) {
            price.push_str("  ≈  ");
            price.push_str(&amount(value, unit.label()));
        }
        lines.push(price);
        let age = time.saturating_sub(stack.stamp) / 60;
        let mut info = vec![if stack.stale {
            "STALE".into()
        } else {
            format!("{age}m ago")
        }];
        if let Some(n) = est.listings {
            info.push(format!("{n} listings"));
        }
        if let Some(change) = est.trend.filter(|t| t.valid()).and_then(|t| t.total_change) {
            info.push(format!(
                "{change:+.1}% {}",
                if STASH.contains(&key.kind) {
                    "trend"
                } else {
                    "pair"
                }
            ));
        }
        info.push(league.chars().take(30).collect());
        lines.push(info.join(" · "));
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lookup(text: &str) -> Lookup {
        Lookup::from_item(&crate::item::parse(text).unwrap())
    }
    fn currency() -> Lookup {
        lookup(
            "Item Class: Stackable Currency\nRarity: Currency\nGreater Exalted Orb\n--------\nStack Size: 5 / 10",
        )
    }
    fn market() -> Market {
        let mut m = Market::open(PathBuf::from("../../target/no-prices-test"));
        m.options = Options {
            mode: Mode::Cached,
            ..Default::default()
        };
        let mut entry=parse(br#"{"core":{"primary":"divine","rates":{"exalted":200}},"items":[{"id":"a","name":"Greater Exalted Orb"}],"lines":[{"id":"a","primaryValue":0.05,"sparkline":{"totalChange":-2.5,"data":[0,null,-2.5]}}]}"#,"Currency").unwrap();
        entry.stamp = now();
        m.cache = Cache::default();
        m.cache.index.leagues = vec!["Test".into()];
        m.cache.index.stamp = entry.stamp;
        m.cache
            .data
            .entry("Test".into())
            .or_default()
            .insert("Currency".into(), entry);
        m
    }
    #[test]
    fn currency_preferences_agree_across_all_three_price_displays() {
        use crate::trade::live::Offer;
        let mut m = market();
        let item = currency();
        let offers = [(12.34, "Ex"), (0.0617, "Div")].map(|(value, unit)| Offer {
            amount: serde_json::Number::from_f64(value).unwrap(),
            unit: unit.into(),
            indexed: String::new(),
        });
        let units = [Unit::Auto, Unit::Exalted, Unit::Chaos, Unit::Divine];
        let choices = [
            Secondary::Auto,
            Secondary::Both,
            Secondary::One(Currency::Exalted),
            Secondary::One(Currency::Divine),
            Secondary::One(Currency::Chaos),
        ];
        let t = m.cache.index.stamp;
        for chaos in [false, true] {
            let prices = &mut m
                .cache
                .data
                .get_mut("Test")
                .unwrap()
                .get_mut("Currency")
                .unwrap()
                .prices;
            prices.insert("Greater Exalted Orb".into(), 0.01234);
            if chaos {
                prices.insert("Chaos Orb".into(), 0.05);
            }
            for unit in units {
                m.options.unit = unit;
                let expected = match unit {
                    Unit::Chaos if chaos => "1.234 Chaos",
                    Unit::Divine => "0.0617 Div",
                    _ => "12.34 Ex",
                };
                for secondary in choices {
                    m.options.secondary = secondary;
                    for enabled in [false, true] {
                        m.options.show_conversions = enabled;
                        let view = m.view();
                        let q = view.quote("Greater Exalted Orb", 5, t).unwrap();
                        let price = &m.item_lines(&item, t)[2];
                        let mut parts = price.split("  ≈  ");
                        assert!(
                            parts
                                .next()
                                .unwrap()
                                .ends_with(&format!("· {expected} total"))
                        );
                        assert_eq!(view.display(q), expected.to_ascii_lowercase());
                        let summary = m.seller_prices(&offers).summary.unwrap();
                        assert_eq!(summary.lowest, format!("≈ {expected}"));
                        assert_eq!(summary.median, summary.lowest);
                        let extra: Vec<_> = parts.collect();
                        let count = if !enabled {
                            0
                        } else if chaos && secondary == Secondary::Both {
                            2
                        } else {
                            1
                        };
                        assert_eq!(extra.len(), count);
                        assert!(!extra.contains(&expected));
                        assert!(
                            extra
                                .iter()
                                .all(|v| ["1.234 Chaos", "12.34 Ex", "0.0617 Div"].contains(v))
                        );
                        let line = if enabled {
                            format!("≈ {}", extra.join(" · "))
                        } else {
                            String::new()
                        };
                        assert_eq!(view.rune_equivalents(q), line);
                        for other in summary.other {
                            assert_eq!(other.replace("  ·  ", " · "), line);
                        }
                    }
                }
            }
        }
        assert!(m.worker.is_none());
    }

    #[test]
    fn stale_estimates_hide_equivalents_until_refresh() {
        let mut m = market();
        let item = currency();
        let t = m.cache.index.stamp;
        m.options.secondary = Secondary::Both;
        let fresh = m.item_lines(&item, t);
        assert!(fresh[2].contains('≈'));
        for when in [t - 1, t + HOUR] {
            let lines = m.item_lines(&item, when);
            assert!(lines[3].starts_with("STALE"));
            assert!(!lines[2].contains('≈'));
            let view = View::new(&m.options, &m.cache, t);
            let q = view.quote("Greater Exalted Orb", 5, when).unwrap();
            assert!(q.stale && view.rune_equivalents(q).is_empty());
        }
        assert_eq!(m.item_lines(&item, t), fresh);
    }

    #[test]
    fn existing_estimate_respects_currency_preferences() {
        let mut m = market();
        let item = currency();
        m.options.unit = Unit::Chaos;
        m.options.secondary = Secondary::Both;
        // No Chaos price yet. Keep the saved choice and use the automatic pair.
        assert_eq!(
            m.inspect(0, &item)[2],
            "10 Ex each · 50 Ex total  ≈  0.25 Div"
        );
        m.cache
            .data
            .get_mut("Test")
            .unwrap()
            .get_mut("Currency")
            .unwrap()
            .prices
            .insert("Chaos Orb".into(), 0.05);
        assert_eq!(
            m.inspect(0, &item)[2],
            "1 Chaos each · 5 Chaos total  ≈  50 Ex  ≈  0.25 Div"
        );
        m.options.unit = Unit::Exalted;
        m.options.secondary = Secondary::One(Currency::Chaos);
        assert_eq!(
            m.inspect(0, &item)[2],
            "10 Ex each · 50 Ex total  ≈  5 Chaos"
        );
        m.options.show_conversions = false;
        assert_eq!(m.inspect(0, &item)[2], "10 Ex each · 50 Ex total");
        m.options.unit = Unit::Chaos;
        let view = m.view();
        assert_eq!(
            view.display(view.quote("Greater Exalted Orb", 5, now()).unwrap()),
            "5 chaos"
        );
        assert!(m.worker.is_none());
    }

    #[test]
    fn automatic_currency_uses_stack_total_and_avoids_duplicate_equivalents() {
        let mut m = market();
        let item = currency();
        m.options.secondary = Secondary::One(Currency::Exalted);
        assert_eq!(
            m.inspect(0, &item)[2],
            "10 Ex each · 50 Ex total  ≈  0.25 Div"
        );
        m.cache
            .data
            .get_mut("Test")
            .unwrap()
            .get_mut("Currency")
            .unwrap()
            .prices
            .insert("Greater Exalted Orb".into(), 0.2);
        assert_eq!(
            m.inspect(0, &item)[2],
            "0.2 Div each · 1 Div total  ≈  200 Ex"
        );
    }
    #[test]
    fn stack_estimate_and_cache_modes() {
        let mut m = market();
        let k = currency();
        let text = m.inspect(0, &k);
        assert_eq!(text[2], "10 Ex each · 50 Ex total  ≈  0.25 Div");
        assert!(text[3].contains("-2.5% pair"));
        assert!(m.item_lines(&k, now() + HOUR)[3].contains("STALE"));
        m.options.unit = Unit::Divine;
        assert!(m.inspect(0, &k)[2].contains("0.05 Div each"));
        m.options.league = Some("Different".into());
        assert!(m.inspect(0, &k)[2].contains("No cached"));
        m.options.mode = Mode::Off;
        assert!(m.inspect(0, &k)[2].contains("Pricing off"));
        assert!(m.worker.is_none());
    }
    #[test]
    fn no_quote_for_random_or_unidentified_equipment() {
        let mut m = market();
        m.options.mode = Mode::Online;
        for text in [
            "Item Class: Boots\nRarity: Rare\nDoom Pace\nArmoured Boots\n--------\nItem Level: 80",
            "Item Class: Rings\nRarity: Unique\nGold Ring\n--------\nUnidentified",
        ] {
            let k = lookup(text);
            assert!(k.key.is_err());
            assert_eq!(
                m.inspect(0, &k).len(),
                if k.trade.is_some() { 5 } else { 3 }
            );
            assert!(m.worker.is_none());
        }
    }
    #[test]
    fn unique_requires_exact_base_and_corruption() {
        let raw=br#"{"core":{"primary":"exalted","rates":{"divine":0.005}},"lines":[{"name":"Example","baseType":"Gold Ring","primaryValue":400,"listingCount":21,"corrupted":false,"sparkLine":{"totalChange":5,"data":[0,5]}},{"name":"Example","baseType":"Ruby Ring","primaryValue":600,"corrupted":false},{"name":"Example","baseType":"Gold Ring","primaryValue":100,"corrupted":true}]}"#;
        let mut e = parse(raw, "UniqueAccessories").unwrap();
        e.stamp = now();
        let mut m = market();
        let item =
            "Item Class: Rings\nRarity: Unique\nExample\nGold Ring\n--------\nItem Level: 72";
        let k = lookup(item);
        let mut key = lookup(item).key.unwrap();
        assert_eq!(e.estimate(&key).unwrap().div, 2.);
        key.corrupted = true;
        assert_eq!(e.estimate(&key).unwrap().div, 0.5);
        key.base = Some("Other".into());
        assert!(e.estimate(&key).is_none());
        m.cache
            .data
            .get_mut("Test")
            .unwrap()
            .insert("UniqueAccessories".into(), e.clone());
        let shown = m.inspect(0, &k);
        assert!(shown[2].contains("2 Div"));
        assert!(shown[3].contains("21 listings"));
        assert!(shown[3].contains("+5.0% trend"));
        e.listings.push(e.listings[0].clone());
        assert!(e.estimate(&k.key.unwrap()).is_none());
    }
    #[test]
    fn corrupted_unique_reference_is_explicit_and_base_specific() {
        let mut m = market();
        let mut e = parse(br#"{"core":{"primary":"divine","rates":{}},"lines":[{"name":"Trenchtimbre","baseType":"Runeforged Spiked Club","primaryValue":0.67,"corrupted":false},{"name":"Trenchtimbre","baseType":"Spiked Club","primaryValue":0.02,"corrupted":false}]}"#, "UniqueWeapons").unwrap();
        e.stamp = now();
        m.cache
            .data
            .get_mut("Test")
            .unwrap()
            .insert("UniqueWeapons".into(), e.clone());
        let item = lookup(
            "Item Class: One Hand Maces\nRarity: Unique\nTrenchtimbre\nSpiked Club\n--------\nItem Level: 80\n--------\nCorrupted",
        );
        let shown = m.inspect(0, &item);
        assert!(shown[2].starts_with("Uncorrupted reference  4 Ex"));
        let key = item.key.unwrap();
        e.listings.push(e.listings[1].clone());
        assert!(e.estimate(&key).is_none());
        e.listings.truncate(1);
        assert!(e.estimate(&key).is_none());
    }
    #[test]
    fn tablet_rarity_and_gem_level() {
        let tablet=lookup("Item Class: Tablets\nRarity: Rare\nLost Dreams\nOverseer Tablet\n--------\nItem Level: 76").key.unwrap();
        assert_eq!(tablet.kind, "PrecursorTablets");
        assert_eq!(tablet.name, "Overseer Tablet");
        assert_eq!(tablet.variant.as_deref(), Some("Rare"));
        let gem = lookup(
            "Item Class: Uncut Skill Gems\nRarity: Currency\nUncut Skill Gem\n--------\nLevel: 19",
        )
        .key
        .unwrap();
        assert_eq!(gem.name, "Uncut Skill Gem (Level 19)");
        assert_eq!(gem.kind, "UncutGems");
    }
    #[test]
    fn exchange_categories_are_unique_and_complete() {
        let mut names = BTreeSet::new();
        for row in include_str!("exchange.txt").lines() {
            let (category, list) = row.split_once('|').unwrap();
            assert!(EXCHANGE.contains(&category));
            for name in list.split('|') {
                assert!(names.insert(name));
                assert_eq!(exchange(name), Some(category));
            }
        }
        assert_eq!(include_str!("exchange.txt").lines().count(), 15);
    }
    #[test]
    #[ignore = "requires local poe.ninja overview fixtures"]
    fn all_market_categories() {
        let mut m = market();
        let d = m.cache.data.get_mut("Test").unwrap();
        for k in EXCHANGE.into_iter().chain(STASH) {
            let mut e = parse(
                &fs::read(format!("../../target/market12/{k}.json")).unwrap(),
                k,
            )
            .unwrap_or_else(|err| panic!("{k}: {err}"));
            e.stamp = now();
            if STASH.contains(&k) {
                assert!(!e.listings.is_empty(), "{k}");
                assert!(
                    e.listings
                        .iter()
                        .any(|l| l.spark_line.is_some() && l.listing_count.is_some())
                );
            } else {
                assert!(!e.prices.is_empty(), "{k}");
                assert!(!e.trends.is_empty(), "{k}");
            }
            d.insert(k.into(), e);
        }
        let bytes = serde_json::to_vec(&m.cache).unwrap();
        assert!(bytes.len() < MAX_CACHE);
        m.cache = serde_json::from_slice(&bytes).unwrap();
        println!("{} bytes for one league", bytes.len());
        let runeforged = "Item Class: One Hand Maces\nRarity: Unique\nTrenchtimbre\nRuneforged Spiked Club\n--------\nItem Level: 80";
        let corrupted = m.inspect(0, &lookup(&format!("{runeforged}\n--------\nCorrupted")));
        println!("{corrupted:?}");
        assert_eq!(
            corrupted[2],
            m.inspect(0, &lookup(runeforged))[2].replace("Estimate", "Uncorrupted reference")
        );
        for item in [
            currency(),
            lookup(
                "Item Class: One Hand Maces\nRarity: Unique\nTrenchtimbre\nSpiked Club\n--------\nItem Level: 80",
            ),
            lookup(runeforged),
            lookup(
                "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 75",
            ),
            lookup(
                "Item Class: Tablets\nRarity: Rare\nLost Dreams\nOverseer Tablet\n--------\nItem Level: 76",
            ),
        ] {
            let lines = m.inspect(0, &item);
            println!("{lines:?}");
            assert_eq!(lines.len(), 4);
        }
    }
}

#[test]
#[ignore = "explicit public exchange and stash price test"]
fn online_inspector() {
    let dir =
        PathBuf::from("../../target").join(format!("online-inspector-{}", std::process::id()));
    let mut m = Market::open(dir.clone());
    m.options.mode = Mode::Online;
    let copied=crate::item::parse("Item Class: Stackable Currency\nRarity: Currency\nExalted Orb\n--------\nStack Size: 5 / 10").unwrap();
    let stack = Lookup::from_item(&copied);
    let belt = crate::item::parse(
        "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 80",
    )
    .unwrap();
    let unique = Lookup::from_item(&belt);
    assert!(m.inspect(0, &stack)[2].contains("Loading"));
    m.inspect(0, &unique);
    let start = std::time::Instant::now();
    while m.worker.is_some() {
        assert!(start.elapsed() < Duration::from_secs(35));
        std::thread::sleep(Duration::from_millis(50));
        m.collect();
    }
    assert!(m.error.is_none(), "{:?}", m.error);
    for item in [&stack, &unique] {
        let lines = m.inspect(0, item);
        println!("{lines:?}");
        assert_eq!(lines.len(), if item.trade.is_some() { 5 } else { 4 });
        assert!(m.worker.is_none());
    }
    let mut restored = Market::open(dir.clone());
    restored.options.mode = Mode::Cached;
    assert_eq!(restored.inspect(0, &unique).len(), 4);
    fs::remove_file(dir.join(CACHE_FILE)).unwrap();
    fs::remove_dir(dir).unwrap();
}
