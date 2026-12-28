//! Local Runeshape planning using an optional snapshot of market prices.
use crate::{
    market::{Mode, View},
    recognition::Match,
};
use std::{collections::BTreeSet, sync::OnceLock};

#[derive(Debug)]
struct Rune {
    name: &'static str,
    danger: u8,
    spread: &'static str,
    tier: &'static str,
}

type Counts = [u8; 33];

#[derive(Debug)]
pub struct Recipe {
    pub category: &'static str,
    pub reward: &'static str,
    pub label: String,
    pub slots: usize,
    pub(crate) qty: u32,
    random: bool,
    ambiguous: bool,
    counts: Counts,
}

fn runes() -> &'static [Rune] {
    static DATA: OnceLock<Vec<Rune>> = OnceLock::new();
    DATA.get_or_init(|| {
        include_str!("traits.tsv")
            .lines()
            .map(|line| {
                let mut fields = line.split('\t');
                Rune {
                    name: fields.next().unwrap(),
                    danger: fields.next().unwrap().parse().unwrap(),
                    spread: fields.next().unwrap(),
                    tier: fields.next().unwrap(),
                }
            })
            .collect()
    })
}

pub fn recipes() -> &'static [Recipe] {
    static DATA: OnceLock<Vec<Recipe>> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut recipes = Vec::new();
        let mut variants = std::collections::BTreeMap::<Counts, usize>::new();
        for line in include_str!("recipes.tsv").lines() {
            let mut fields = line.split('\t');
            let category = fields.next().unwrap();
            let reward = fields.next().unwrap();
            let qty = fields.next().unwrap();
            let random = fields.next().unwrap() == "random";
            let names = fields.next().unwrap();
            // The upstream novelty recipe has no corresponding recognizable glyph.
            if reward == "Krillson's Bay Key" {
                continue;
            }
            let mut counts = [0; 33];
            for name in names.split_whitespace() {
                let id = runes()
                    .iter()
                    .position(|r| r.name == name)
                    .expect("catalog rune");
                counts[id] += 1;
            }
            let label = if qty == "1" {
                reward.to_owned()
            } else {
                format!("{qty}× {reward}")
            };
            *variants.entry(counts).or_default() += 1;
            recipes.push(Recipe {
                ambiguous: false,
                category,
                reward,
                label,
                random,
                qty: qty.parse().expect("recipe quantity"),
                slots: names.split_whitespace().count(),
                counts,
            });
        }
        for r in &mut recipes {
            r.ambiguous = variants[&r.counts] > 1;
        }
        recipes.sort_by_key(|r| (r.category, r.reward, r.slots));
        recipes
    })
}

pub type Targets = BTreeSet<String>;
pub fn defaults() -> Targets {
    recipes()
        .iter()
        .filter(|r| {
            r.reward.ends_with("Boon")
                || matches!(r.label.as_str(), "Mirror of Kalandra" | "10× Divine Orb")
        })
        .map(|r| r.label.clone())
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub targets: Targets,
    pub names_only: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            targets: defaults(),
            names_only: false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Keep,
    Chase,
    Propagate,
    Skip,
    Review,
}
#[derive(Debug)]
pub struct Advice {
    pub action: Action,
    pub danger: u16,
    pub maximum: u16,
    exact: Vec<&'static Recipe>,
    upgrades: Vec<&'static Recipe>,
    missing: Vec<&'static str>,
    good: Vec<&'static str>,
    avoid: Vec<&'static str>,
    target: bool,
    matched: bool,
    value: Option<String>,
    equivalents: String,
    future: Option<String>,
    below: bool,
}

#[cfg(test)]
pub fn analyze(row: &[Match], targets: &Targets) -> Option<Advice> {
    evaluate(row, targets, &View::default())
}

impl Recipe {
    fn confirmed_price(&self, view: &View, time: u64) -> Option<crate::market::Quote> {
        if self.random {
            return None;
        }
        view.quote(self.reward, self.qty, time)
    }
    pub fn price(&self, view: &View, time: u64) -> Option<crate::market::Quote> {
        if self.random || self.ambiguous {
            return None;
        }
        view.quote(self.reward, self.qty, time)
    }
}

pub fn has_recipe(row: &[Match]) -> bool {
    candidates(row).next().is_some()
}

pub fn candidates(row: &[Match]) -> impl Iterator<Item = &'static Recipe> {
    let counts = row.iter().try_fold([0u8; 33], |mut counts, cell| {
        let name = cell.name?;
        counts[runes().iter().position(|r| r.name == name)?] += 1;
        Some(counts)
    });
    recipes().iter().filter(move |r| Some(r.counts) == counts)
}

#[cfg(test)]
pub fn evaluate(row: &[Match], targets: &Targets, view: &View) -> Option<Advice> {
    evaluate_at(row, targets, view, crate::market::now(), None)
}
pub fn evaluate_at(
    row: &[Match],
    targets: &Targets,
    view: &View,
    time: u64,
    resolved: Option<&str>,
) -> Option<Advice> {
    if !(2..=10).contains(&row.len()) {
        return None;
    }
    let mut have = [0; 33];
    let mut danger = 0;
    for cell in row {
        let name = cell.name?;
        let i = runes().iter().position(|r| r.name == name)?;
        have[i] += 1;
        danger += u16::from(runes()[i].danger);
    }
    let mut good = Vec::new();
    let mut avoid = Vec::new();
    for (r, n) in runes().iter().zip(have) {
        if n == 0 {
            continue;
        }
        match r.spread {
            "good" => good.push(r),
            "bad" => avoid.push(r.name),
            _ => {}
        }
    }
    good.sort_by_key(|r| match r.tier {
        "SS" => 0,
        "S" => 1,
        _ => 2,
    });
    let good: Vec<_> = good.iter().map(|r| r.name).collect();
    let mut exact = Vec::new();
    let mut upgrades = Vec::new();
    for recipe in recipes() {
        if recipe.counts == have {
            exact.push(recipe);
        } else if recipe.slots > row.len()
            && have.iter().zip(recipe.counts).all(|(&n, need)| n <= need)
        {
            upgrades.push(recipe);
        }
    }
    if exact.len() > 1
        && let Some(label) = resolved
        && exact.iter().any(|r| r.label == label)
    {
        exact.retain(|r| r.label == label);
    }
    let selected = |r: &&Recipe| targets.contains(&r.label);
    // Always prefer the nearest selected extension. Break ties reproducibly.
    // Selected recipes win. For other upgrades, prefer those clearing
    // the configured floor, then the shortest path, then higher value.
    let fresh = |r: &Recipe| r.price(view, time).filter(|q| !q.stale).map(|q| q.ex);
    let minimum = f64::from(view.options.minimum);
    let below_floor = |r: &Recipe| fresh(r).is_some_and(|v| v < minimum);
    upgrades.sort_by(|a, b| {
        let rank = |r: &&Recipe| {
            (
                !selected(r),
                !selected(r) && below_floor(r),
                r.slots,
                r.random,
            )
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| fresh(b).unwrap_or(0.).total_cmp(&fresh(a).unwrap_or(0.)))
            .then_with(|| a.reward.cmp(b.reward))
    });
    exact.sort_by_key(|r| !selected(r));
    let matched = exact.len() == 1 && exact.iter().any(selected);
    let target = upgrades.first().is_some_and(selected);
    let mut missing = Vec::new();
    if let Some(next) = upgrades.first() {
        for (i, &n) in next.counts.iter().enumerate() {
            missing.extend(std::iter::repeat_n(runes()[i].name, (n - have[i]) as usize));
        }
    }
    let (value, equivalents) = match exact.as_slice() {
        [one] if !one.random && view.options.mode != Mode::Off => {
            match one.confirmed_price(view, time) {
                Some(q) => (Some(view.display(q)), view.rune_equivalents(q)),
                None => (Some("N/A".into()), String::new()),
            }
        }
        _ => (None, String::new()),
    };
    let future = upgrades
        .first()
        .and_then(|r| r.price(view, time))
        .map(|q| view.display(q));
    let below = matches!(exact.as_slice(),[one] if one.confirmed_price(view,time).is_some_and(|q| !q.stale && q.ex < minimum));
    let action = if exact.len() > 1 || exact.first().is_some_and(|r| r.random) {
        Action::Review
    } else if matched {
        Action::Keep
    } else if target {
        Action::Chase
    } else if !good.is_empty() {
        Action::Propagate
    } else if below {
        if upgrades
            .first()
            .and_then(|r| fresh(r))
            .is_some_and(|v| v >= minimum)
        {
            Action::Chase
        } else {
            Action::Skip
        }
    } else if !exact.is_empty() {
        Action::Keep
    } else if !upgrades.is_empty() {
        Action::Chase
    } else {
        Action::Skip
    };
    Some(Advice {
        action,
        danger,
        maximum: row.len() as u16 * 5,
        exact,
        upgrades,
        missing,
        good,
        avoid,
        target,
        matched,
        value,
        equivalents,
        future,
        below,
    })
}

impl Advice {
    #[cfg(test)]
    pub fn includes(&self, name: &str) -> bool {
        self.exact.iter().any(|r| r.reward == name)
    }
    pub fn lines(&self) -> Vec<String> {
        let action = match self.action {
            Action::Keep if self.matched => "KEEP ★",
            Action::Keep => "KEEP",
            Action::Chase => "CHASE",
            Action::Propagate => "SPREAD",
            Action::Skip => "SKIP",
            Action::Review => "CHECK",
        };
        let reward = match self.exact.as_slice() {
            [] => "No exact recipe".to_owned(),
            [one] if one.random => format!("Random · {}", one.label),
            [one] => one.label.clone(),
            list => format!("{} possible rewards", list.len()),
        };
        let mut reward = match &self.value {
            Some(value) => format!("{reward}  ·  {value}{}", if self.below { " ↓" } else { "" }),
            None => reward,
        };
        if !self.equivalents.is_empty() {
            reward.push_str("  ");
            reward.push_str(&self.equivalents);
        }
        let mut lines = vec![format!(
            "{action}  ·  {reward}  ·  Danger {}/{}",
            self.danger, self.maximum
        )];
        if self.exact.len() > 1 {
            let first = &self.exact[0].label;
            if self.exact.len() == 2 {
                lines.push(format!("{}  /  {}", first, self.exact[1].label));
            } else if let Some((family, _)) = first.split_once(" (Level ")
                && self.exact.iter().all(|r| r.reward.starts_with(family))
            {
                lines.push(format!("{family} · Verify level in game"));
            }
        }
        let mut tips = Vec::new();
        if !self.good.is_empty() {
            tips.push(format!("Spread {}", self.good.join(", ")));
        }
        if !self.avoid.is_empty() {
            tips.push(format!("Avoid spreading {}", self.avoid.join(", ")));
        }
        if !tips.is_empty() {
            lines.push(tips.join("  ·  "));
        }
        if let Some(next) = self.upgrades.first() {
            if lines.len() == 3 && !self.target {
                return lines;
            }
            if lines.len() == 3 {
                lines.remove(if self.exact.len() > 1 { 2 } else { 1 });
            }
            let prefix = if self.target { "★" } else { "Next" };
            let progress = next.slots - self.missing.len();
            let estimate = self
                .future
                .as_ref()
                .map(|p| format!(" (~{p})"))
                .unwrap_or_default();
            let missing = if self.missing.len() <= 3 {
                self.missing.join(", ")
            } else {
                format!("{} + {} more", self.missing[0], self.missing.len() - 1)
            };
            lines.push(format!(
                "{prefix} {}{estimate}  {progress}/{}  ·  Need {missing}",
                next.label, next.slots
            ));
        } else if lines.len() == 1 {
            lines.push(
                if self.below && self.action == Action::Skip {
                    "Below your minimum reward value"
                } else if self.action == Action::Review {
                    "Verify the reward in game"
                } else if self.matched {
                    "Target recipe matched"
                } else {
                    "No further recipe in catalog"
                }
                .to_owned(),
            );
        }
        lines
    }
}

#[derive(Debug)]
pub struct Pick {
    pub icons: [&'static str; 2],
    pub tier: &'static str,
    pub reward: String,
    pub hint: String,
    pub price: String,
    pub equivalents: String,
    pub age: String,
    pub high: bool,
    pub danger: u16,
    pub maximum: u16,
}

impl Advice {
    fn icons(&self) -> [&'static str; 2] {
        match self.exact.as_slice() {
            [one] => [one.reward, ""],
            [a, b] if a.category == "Uniques" && b.category == "Uniques" => [a.reward, b.reward],
            [first, rest @ ..]
                if rest.iter().all(|other| {
                    other.reward.split(" (Level ").next() == first.reward.split(" (Level ").next()
                }) =>
            {
                [first.reward, ""]
            }
            _ => ["", ""],
        }
    }

    fn current(&self, view: &View, time: u64) -> Option<crate::market::Quote> {
        match self.exact.as_slice() {
            [one] => one.confirmed_price(view, time),
            _ => None,
        }
    }

    fn reason(&self) -> String {
        if self.action == Action::Review {
            if self.exact.len() == 2 {
                return format!("{} / {}", self.exact[0].label, self.exact[1].label);
            }
            if let Some((family, _)) = self.exact[0].label.split_once(" (Level ")
                && self.exact.iter().all(|r| r.reward.starts_with(family))
            {
                return format!("{family} · Verify level in game");
            }
            return "Verify the reward in game".into();
        }
        let mut tips = Vec::new();
        if self.below {
            tips.push("Below minimum".to_owned());
        }
        if let Some(next) = self.upgrades.first()
            && (self.target || self.future.is_some() || self.exact.is_empty())
        {
            let value = self
                .future
                .as_ref()
                .map(|p| format!(" ~{p}"))
                .unwrap_or_default();
            let need = if self.missing.len() <= 2 {
                self.missing.join(" + ")
            } else {
                format!("{} + {} more", self.missing[0], self.missing.len() - 1)
            };
            tips.push(format!(
                "{} {}{value} · Need {need}",
                if self.target { "★" } else { "Next" },
                next.label
            ));
        }
        if !self.avoid.is_empty() {
            tips.push(format!("Avoid spreading {}", self.avoid.join(", ")));
        } else if !self.good.is_empty() && tips.is_empty() {
            tips.push(format!("Spread {}", self.good.join(", ")));
        }
        if tips.is_empty() && self.matched {
            tips.push("Target recipe matched".into());
        }
        tips.join(" · ")
    }
}

// Compare whole stacks in Exalted units at one instant. A future upgrade
// or a price from a previous league must never win the current list.
pub fn picks(
    rows: &[Vec<Match>],
    targets: &Targets,
    view: &View,
    time: u64,
    resolved: &[Option<&str>],
) -> Vec<Option<Pick>> {
    let advice: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| evaluate_at(r, targets, view, time, resolved.get(i).copied().flatten()))
        .collect();
    let mut best = None;
    let mut highest = 0.;
    for (i, a) in advice.iter().enumerate() {
        if let Some(a) = a
            && !a.below
            && let Some(q) = a.current(view, time)
            && !q.stale
            && q.ex > highest
        {
            highest = q.ex;
            best = Some(i);
        }
    }
    advice
        .into_iter()
        .enumerate()
        .map(|(i, a)| {
            let a = a?;
            let q = a.current(view, time);
            let fresh = q.filter(|v| !v.stale);
            let tier = if Some(i) == best {
                "BEST"
            } else if a.action == Action::Review {
                "—"
            } else if a.matched {
                "TAKE"
            } else if a.below {
                "SKIP"
            } else if fresh.is_some() {
                "TAKE"
            } else if a.action == Action::Skip {
                "SKIP"
            } else if view.options.mode == Mode::Off && !a.exact.is_empty() {
                "TAKE"
            } else {
                "—"
            };
            let reward = match a.exact.as_slice() {
                [] => "No exact recipe".to_owned(),
                [one] if one.random => format!("Random · {}", one.label),
                [one] => format!("{}{}", if a.matched { "★ " } else { "" }, one.label),
                many => format!("{} possible rewards", many.len()),
            };
            let age = match q {
                Some(q) if q.stale => "stale".into(),
                Some(q) => {
                    let min = time.saturating_sub(q.stamp) / 60;
                    if min == 0 {
                        "<1m".into()
                    } else {
                        format!("{min}m")
                    }
                }
                _ => String::new(),
            };
            let price = a
                .value
                .as_deref()
                .unwrap_or_default()
                .trim_end_matches(" · stale")
                .to_owned();
            let high = view.options.highlight > 0
                && fresh.is_some_and(|v| v.ex >= f64::from(view.options.highlight))
                && !a.below;
            Some(Pick {
                icons: a.icons(),
                tier,
                reward,
                age,
                price,
                high,
                danger: a.danger,
                maximum: a.maximum,
                hint: a.reason(),
                equivalents: a.equivalents,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cells(names: &[&'static str]) -> Vec<Match> {
        names
            .iter()
            .map(|&name| Match {
                name: Some(name),
                score: 0.9,
                margin: 0.2,
            })
            .collect()
    }
    fn check(names: &[&'static str]) -> Advice {
        analyze(&cells(names), &defaults()).unwrap()
    }
    #[test]
    fn shared_equipment_icons_do_not_confirm_a_reward() {
        for (names, pair) in [
            (
                "Celestial Arcane Wisdom Momentum",
                ["Unique Staff", "Unique Wand"],
            ),
            (
                "Celestial Lightning Wisdom",
                ["Unique Boots", "Unique Gloves"],
            ),
            (
                "Celestial Protective Wisdom Arcane",
                ["Unique Focus", "Unique Sceptre"],
            ),
            (
                "Celestial Rage Wisdom Bloodletting",
                ["Unique Talisman", "Unique Sword"],
            ),
        ] {
            let row = cells(&names.split_whitespace().collect::<Vec<_>>());
            let advice = analyze(&row, &Targets::new()).unwrap();
            assert!(pair.iter().all(|name| advice.icons().contains(name)));
            assert_eq!(advice.action, Action::Review);
            let resolved =
                evaluate_at(&row, &Targets::new(), &View::default(), 0, Some(pair[1])).unwrap();
            assert_eq!(resolved.icons(), [pair[1], ""]);
        }
        assert_eq!(check(&["Volcanic", "Fire"]).icons(), ["", ""]);
    }
    #[test]
    fn full_catalog_round_trip() {
        let catalog = recipes();
        assert_eq!(catalog.len(), 323);
        assert_eq!(include_str!("recipes.tsv").lines().count(), 324);
        assert_eq!(runes().len(), 33);
        for (r, expected) in runes().iter().zip(crate::recognition::NAMES) {
            assert_eq!(r.name, expected);
            assert!((1..=5).contains(&r.danger));
            assert!(matches!(r.spread, "good" | "bad" | "neutral"));
        }
        let mut unique = Targets::new();
        let mut ambiguous = BTreeSet::new();
        for r in catalog {
            assert!(unique.insert(r.label.clone()));
            let names = r
                .counts
                .into_iter()
                .enumerate()
                .flat_map(|(i, n)| std::iter::repeat_n(runes()[i].name, n as usize))
                .collect::<Vec<_>>();
            assert_eq!(names.len(), r.slots);
            let advice = analyze(&cells(&names), &Targets::from([r.label.clone()])).unwrap();
            assert_eq!(advice.matched, advice.exact.len() == 1);
            assert_eq!(advice.exact[0].label, r.label);
            assert_eq!(advice.maximum, 5 * r.slots as u16);
            if advice.exact.len() > 1 {
                let text = format!("{}x {}", r.qty, r.reward);
                let resolved = crate::reward_text::identify(&text, candidates(&cells(&names)));
                assert_eq!(resolved, Some(r.label.as_str()));
                let exact = evaluate_at(&cells(&names), &defaults(), &View::default(), 0, resolved)
                    .unwrap();
                assert_eq!(exact.exact.len(), 1);
                assert_eq!(exact.exact[0].label, r.label);
                ambiguous.insert(r.counts);
            }
            if advice.exact.len() > 1 || r.random {
                assert_eq!(advice.action, Action::Review);
            } else {
                assert_eq!(advice.action, Action::Keep);
            }
            assert!(advice.lines().len() <= 3);
        }
        assert_eq!(ambiguous.len(), 15);
    }
    #[test]
    fn duplicates_and_selected_extension() {
        let targets = Targets::from(["Greater Robust Rune".into()]);
        let a = analyze(&cells(&["Vision", "Rage"]), &targets).unwrap();
        assert_eq!(a.missing, ["Rage"]);
        assert!(a.target);
        let b = check(&["Rage", "Vision", "Rage"]);
        assert_eq!(b.exact[0].reward, "Greater Robust Rune");
        assert_eq!(b.danger, 10);
        let c = analyze(&cells(&["Vision", "Vision", "Rage"]), &targets).unwrap();
        assert!(!c.target && !c.matched);
    }
    #[test]
    fn progress_counts_copies_and_orders_by_target() {
        assert_eq!(defaults().len(), 6);
        let a = check(&["Power", "Death", "Life", "Soul"]);
        assert_eq!(a.action, Action::Chase);
        assert_eq!(a.exact[0].label, "Divine Orb");
        assert_eq!(a.upgrades[0].label, "10× Divine Orb");
        assert_eq!(a.missing.len(), 5);
        assert_eq!(a.avoid, ["Life"]);
        assert_eq!(a.danger, 16);
        let b = analyze(&cells(&["Power", "Death", "Life", "Soul"]), &Targets::new()).unwrap();
        assert_eq!(b.upgrades[0].label, "2× Divine Orb");
        assert_eq!(b.missing, ["Vision"]);
        let c = analyze(
            &cells(&["Power", "Time"]),
            &Targets::from(["Hinekora's Lock".into()]),
        )
        .unwrap();
        assert_eq!(c.missing.iter().filter(|&&n| n == "Bond").count(), 2);
    }
    #[test]
    fn propagation_and_skip() {
        let a = check(&["Arcane", "Opulent", "Bloodletting", "Celestial"]);
        assert_eq!(a.action, Action::Propagate);
        assert_eq!(a.good, ["Opulent"]);
        assert_eq!(a.danger, 13);
        assert_eq!(a.exact[0].reward, "Ancient Rune of Witchcraft");
        assert_eq!(check(&["Arcane", "Moon"]).action, Action::Keep);
        assert_eq!(check(&["Moon", "Moon", "Moon"]).action, Action::Skip);
    }
    #[test]
    fn unknown_never_gets_advice() {
        let mut row = cells(&["Arcane", "Moon"]);
        row.push(Match::default());
        assert!(analyze(&row, &defaults()).is_none());
        assert!(analyze(&cells(&["Arcane", "Bait"]), &defaults()).is_none());
        assert!(analyze(&[], &defaults()).is_none());
    }
}
