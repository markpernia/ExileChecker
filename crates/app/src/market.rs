//! A single-user, demand-driven cache of poe.ninja PoE2 exchange overviews.
mod asks;
pub use asks::SellerPrices;
mod currency;
pub use currency::{Currency, Secondary};
mod inspection;
pub use inspection::Lookup;
use inspection::{EXCHANGE, Listing, STASH, Trend};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const READY: u32 = WM_APP + 21;
const HOUR: u64 = 3600;
const TYPES: [&str; 6] = [
    "Currency",
    "Runes",
    "Expedition",
    "UncutGems",
    "Verisium",
    "Ritual",
];
const BASE: &str = "https://poe.ninja/poe2/api/economy";
const MAX: usize = 2 * 1024 * 1024;
const MAX_CACHE: usize = 8 * 1024 * 1024;
const CACHE_FILE: &str = "prices-v2.json";
type Result<T> = std::result::Result<T, &'static str>;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn valid_league(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.trim() == s
        && s.chars()
            .all(|c| c.is_alphanumeric() || " -_'.".contains(c))
}
fn valid_rate(x: f64) -> bool {
    x.is_finite() && x > 0. && x <= 1e12
}
fn valid_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 256 && tag.bytes().all(|c| c.is_ascii_graphic())
}
fn valid_leagues(ids: &[String]) -> bool {
    ids.len() <= 32
        && ids.iter().all(|id| valid_league(id))
        && ids.iter().collect::<BTreeSet<_>>().len() == ids.len()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Off,
    Online,
    Cached,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[default]
    Auto,
    Exalted,
    Divine,
    Chaos,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Options {
    #[serde(default = "default_highlight")]
    pub highlight: u32,
    pub mode: Mode,
    pub league: Option<String>,
    pub unit: Unit,
    #[serde(default = "default_conversions")]
    pub show_conversions: bool,
    #[serde(default)]
    pub secondary: Secondary,
    pub minimum: u32,
}
fn default_conversions() -> bool {
    true
}
fn default_highlight() -> u32 {
    100
}
impl Default for Options {
    fn default() -> Self {
        Self {
            highlight: default_highlight(),
            mode: Mode::Off,
            league: None,
            unit: Unit::Auto,
            show_conversions: default_conversions(),
            secondary: Secondary::default(),
            minimum: 0,
        }
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
struct Entry {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    trends: BTreeMap<String, Trend>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    listings: Vec<Listing>,
    stamp: u64,
    ttl: u64,
    tag: Option<String>,
    // Store only the market fields used by the app.
    prices: BTreeMap<String, f64>,
    div_ex: f64,
    leagues: Vec<String>,
}
impl Entry {
    fn expires(&self) -> u64 {
        self.stamp.saturating_add(self.ttl.clamp(HOUR, 24 * HOUR))
    }
    fn fresh(&self, time: u64) -> bool {
        self.stamp > 0 && self.stamp <= time && time - self.stamp < self.ttl.clamp(HOUR, 24 * HOUR)
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Cache {
    index: Entry,
    data: BTreeMap<String, BTreeMap<String, Entry>>,
}
impl Cache {
    fn selected<'a>(&'a self, options: &'a Options) -> Option<&'a str> {
        options
            .league
            .as_deref()
            .or_else(|| self.index.leagues.first().map(String::as_str))
    }
    fn due(&self, options: &Options, time: u64) -> bool {
        self.due_for(options, time, &TYPES)
    }
    fn due_for(&self, options: &Options, time: u64, kinds: &[&str]) -> bool {
        if !self.index.fresh(time) {
            return true;
        }
        let Some(id) = self.selected(options) else {
            return true;
        };
        if !self.index.leagues.iter().any(|s| s == id) {
            return false;
        }
        kinds.iter().any(|k| {
            !self
                .data
                .get(id)
                .and_then(|d| d.get(*k))
                .is_some_and(|e| e.fresh(time))
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Quote {
    pub ex: f64,
    pub div: f64,
    pub chaos: Option<f64>,
    pub stale: bool,
    pub stamp: u64,
    expires: u64,
}
#[derive(Default, Clone)]
pub struct View {
    pub options: Options,
    entries: BTreeMap<String, Quote>,
}
impl View {
    fn new(options: &Options, cache: &Cache, time: u64) -> Self {
        let mut view = Self {
            options: options.clone(),
            ..Self::default()
        };
        let Some((data, rates)) = cache.market_data(options, time) else {
            return view;
        };
        let mut ambiguous = BTreeSet::new();
        for kind in TYPES {
            let Some(entry) = data.get(kind) else {
                continue;
            };
            for (name, &div) in &entry.prices {
                let Some(q) = rates.quote(div, entry) else {
                    continue;
                };
                if view.entries.insert(name.clone(), q).is_some() {
                    ambiguous.insert(name.clone());
                }
            }
        }
        for key in ambiguous {
            view.entries.remove(&key);
        }
        view
    }
    pub fn quote(&self, name: &str, qty: u32, time: u64) -> Option<Quote> {
        self.entries.get(name)?.stack(qty, time)
    }
    pub fn next_update(&self, time: u64) -> Option<u32> {
        self.entries
            .values()
            .filter(|q| !q.stale && q.expires > time)
            .map(|q| (q.expires - time).min(60 - (time.saturating_sub(q.stamp) % 60)) as u32 * 1000)
            .min()
    }
    pub fn rune_equivalents(&self, q: Quote) -> String {
        let values = self
            .options
            .conversions(q)
            .map(|(currency, value)| inspection::amount(value, currency.label()))
            .collect::<Vec<_>>();
        if values.is_empty() {
            String::new()
        } else {
            format!("≈ {}", values.join(" · "))
        }
    }
    pub fn display(&self, q: Quote) -> String {
        let unit = self.options.primary(q);
        let value = q.value(unit).expect("primary currency is available");
        let suffix = unit.label().to_ascii_lowercase();
        let mut price = inspection::amount(value, &suffix);
        if q.stale {
            price.push_str(" · stale");
        }
        price
    }
}

#[derive(Deserialize)]
struct League {
    id: String,
}
#[derive(Deserialize)]
struct Item {
    id: String,
    name: String,
}
#[derive(Deserialize)]
struct Line {
    id: String,
    #[serde(rename = "primaryValue")]
    value: Option<f64>,
    #[serde(default)]
    sparkline: Option<Trend>,
}
#[derive(Deserialize)]
struct Core {
    primary: String,
    rates: BTreeMap<String, serde_json::Value>,
}
impl Core {
    // Number of units of id per one unit of the feed's primary currency.
    // Validate independently so a malformed optional rate cannot discard the others.
    fn rate(&self, id: &str) -> Option<f64> {
        if self.primary == id {
            Some(1.)
        } else {
            self.rates.get(id)?.as_f64().filter(|v| valid_rate(*v))
        }
    }
}
#[derive(Deserialize)]
struct Overview {
    core: Core,
    items: Vec<Item>,
    lines: Vec<Line>,
}

fn parse(body: &[u8], kind: &str) -> Result<Entry> {
    if body.len() > MAX {
        return Err("Market response too large");
    }
    if kind == "leagues" {
        let list: Vec<League> =
            serde_json::from_slice(body).map_err(|_| "Invalid league response")?;
        let leagues: Vec<_> = list.into_iter().map(|l| l.id).collect();
        if leagues.is_empty() || !valid_leagues(&leagues) {
            return Err("Invalid league list");
        }
        return Ok(Entry {
            leagues,
            ..Entry::default()
        });
    }
    if STASH.contains(&kind) {
        return inspection::parse_stash(body);
    }
    let raw: Overview = serde_json::from_slice(body).map_err(|_| "Invalid overview")?;
    if !EXCHANGE.contains(&kind)
        || raw.items.len() > 8192
        || raw.lines.len() > 8192
        || raw.core.primary.is_empty()
        || raw.core.rates.len() > 256
        || raw
            .items
            .iter()
            .any(|i| i.id.is_empty() || i.id.len() > 256)
    {
        return Err("Invalid market fields");
    }
    let divine = raw.core.rate("divine").ok_or("Missing Divine rate")?;
    let mut entry = Entry::default();
    if kind == "Currency" {
        entry.div_ex = raw.core.rate("exalted").ok_or("Missing Exalted rate")? / divine;
        if !valid_rate(entry.div_ex) {
            return Err("Invalid exchange rate");
        }
    }
    let by_id: BTreeMap<_, _> = raw
        .items
        .iter()
        .map(|i| (i.id.as_str(), i.name.as_str()))
        .collect();
    if by_id.len() != raw.items.len() {
        return Err("Duplicate item identifiers");
    }
    let mut duplicates = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for line in raw.lines {
        if !ids.insert(line.id.clone()) {
            return Err("Duplicate quote identifiers");
        }
        let Some(&name) = by_id.get(line.id.as_str()) else {
            continue;
        };
        let Some(value) = line.value.filter(|v| valid_rate(*v)) else {
            continue;
        };
        if name.len() > 180
            || name.is_empty()
            || name.chars().any(char::is_control)
            || !valid_rate(value * divine)
        {
            continue;
        }
        if let Some(trend) = line.sparkline.filter(Trend::valid) {
            entry.trends.insert(name.to_owned(), trend);
        }
        if entry
            .prices
            .insert(name.to_owned(), value * divine)
            .is_some()
        {
            duplicates.insert(name.to_owned());
        }
    }
    for key in duplicates {
        entry.prices.remove(&key);
        entry.trends.remove(&key);
    }
    if entry.prices.is_empty() && (!by_id.is_empty() || kind == "Currency") {
        return Err("No usable quotes");
    }
    if kind == "Currency" {
        entry.prices.insert("Divine Orb".into(), 1.);
        entry.prices.insert("Exalted Orb".into(), 1. / entry.div_ex);
        // Store the canonical core rate in the existing Divine-denominated cache.
        // Older snapshots and feeds without a core Chaos rate use the item quote.
        if raw.core.primary == "chaos" || raw.core.rates.contains_key("chaos") {
            entry.prices.remove("Chaos Orb");
            if let Some(price) = raw
                .core
                .rate("chaos")
                .map(|chaos| divine / chaos)
                .filter(|value| valid_rate(*value) && valid_rate(value.recip()))
            {
                entry.prices.insert("Chaos Orb".into(), price);
            }
        }
    }
    Ok(entry)
}
pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(concat!(
            "ExileChecker/",
            env!("CARGO_PKG_VERSION"),
            " (private single-user PoE2 price checker)"
        ))
        .max_redirects(0)
        .https_only(true)
        .proxy(None)
        .max_response_header_size(32768)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .new_agent()
}
fn update(
    agent: &ureq::Agent,
    league: Option<&str>,
    kind: &str,
    entry: &mut Entry,
    delay: &mut u64,
) -> Result<()> {
    let t = now();
    if entry.fresh(t) {
        return Ok(());
    }
    let mut request = if let Some(id) = league {
        let route = if STASH.contains(&kind) {
            "stash/current/item"
        } else {
            "exchange/current"
        };
        agent
            .get(format!("{BASE}/{route}/overview"))
            .query("league", id)
            .query("type", kind)
    } else {
        agent.get(format!("{BASE}/leagues"))
    };
    if let Some(tag) = entry.tag.as_ref().filter(|s| valid_tag(s)) {
        request = request.header("If-None-Match", tag);
    }
    let mut response = request.call().map_err(|_| "Network unavailable")?;
    let headers = response.headers();
    let header = |key: &str| headers.get(key).and_then(|v| v.to_str().ok());
    let control = header("cache-control").unwrap_or("").to_ascii_lowercase();
    let ttl = control
        .split(',')
        .find_map(|s| s.trim().strip_prefix("max-age=")?.parse::<u64>().ok())
        .unwrap_or(0)
        .max(HOUR);
    let tag = header("etag").filter(|s| valid_tag(s)).map(str::to_owned);
    if let Some(seconds) = header("retry-after").and_then(|s| s.parse::<u64>().ok()) {
        *delay = (*delay).max(seconds);
    }
    match response.status().as_u16() {
        304 if entry.tag.is_some() && entry.stamp != 0 => {}
        200 => {
            if control.contains("no-store") || control.contains("no-cache") {
                return Err("Response cannot be cached");
            }
            let bytes = response
                .body_mut()
                .with_config()
                .limit(MAX as u64)
                .read_to_vec()
                .map_err(|_| "Invalid response body")?;
            let parsed = parse(&bytes, kind)?;
            if (parsed.prices.is_empty() && !entry.prices.is_empty())
                || (parsed.listings.is_empty() && !entry.listings.is_empty())
            {
                return Err("Empty category");
            }
            *entry = parsed;
        }
        429 => return Err("Rate limited"),
        _ => return Err("Market service unavailable"),
    }
    entry.tag = tag.or_else(|| entry.tag.take());
    entry.ttl = ttl;
    entry.stamp = t;
    Ok(())
}
fn sync(
    cache: &mut Cache,
    options: &Options,
    cancel: &AtomicBool,
    delay: &mut u64,
    kinds: &[&str],
) -> Result<()> {
    let agent = agent();
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled");
    }
    update(&agent, None, "leagues", &mut cache.index, delay)?;
    let id = cache.selected(options).ok_or("Select a league")?.to_owned();
    if !cache.index.leagues.contains(&id) {
        return Err("Select an active league");
    }
    cache
        .data
        .retain(|name, _| cache.index.leagues.contains(name) || name == &id);
    let data = cache.data.entry(id.clone()).or_default();
    let mut problem = None;
    for &kind in kinds {
        if cancel.load(Ordering::Acquire) {
            return Err("Cancelled");
        }
        let entry = data.entry(kind.to_owned()).or_default();
        if let Err(e) = update(&agent, Some(&id), kind, entry, delay) {
            if kind == "Currency"
                || matches!(
                    e,
                    "Rate limited" | "Network unavailable" | "Market service unavailable"
                )
            {
                return Err(e);
            }
            problem = Some(e);
        }
    }
    problem.map_or(Ok(()), Err)
}

fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    crate::settings::bounded_read(
        path,
        if path.ends_with(CACHE_FILE) {
            MAX_CACHE
        } else {
            MAX
        },
    )
    .ok()
    .and_then(|data| serde_json::from_slice(&data).ok())
    .unwrap_or_default()
}
fn store(path: &Path, data: &impl Serialize) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let bytes = serde_json::to_vec(data)?;
    if bytes.len() > MAX_CACHE {
        return Err(io::Error::other("Price cache too large"));
    }
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

struct Completed {
    cache: Cache,
    status: Result<()>,
    delay: u64,
}
struct Worker {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Completed>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
pub struct Market {
    dir: PathBuf,
    cache: Cache,
    pub options: Options,
    worker: Option<Worker>,
    queued: Option<(isize, Vec<&'static str>)>,
    retry: u64,
    failures: u32,
    error: Option<&'static str>,
}
impl Market {
    pub fn open(dir: PathBuf) -> Self {
        let mut options: Options = load(&dir.join("market.json"));
        if options.league.as_ref().is_some_and(|s| !valid_league(s)) {
            options = Options::default();
        }
        // The stable build only accepts the original six categories.
        // Seed the expanded cache once without overwriting its rollback data.
        let expanded = dir.join(CACHE_FILE);
        let mut cache: Cache = if expanded.exists() {
            load(&expanded)
        } else {
            load(&dir.join("prices.json"))
        };
        if !valid_leagues(&cache.index.leagues)
            || cache.data.len() > 32
            || cache.data.iter().any(|(id, entries)| {
                !valid_league(id)
                    || entries
                        .keys()
                        .any(|k| !EXCHANGE.contains(&k.as_str()) && !STASH.contains(&k.as_str()))
            })
        {
            cache = Cache::default();
        }
        Self {
            dir,
            cache,
            options,
            worker: None,
            queued: None,
            retry: 0,
            failures: 0,
            error: None,
        }
    }
    pub fn view(&self) -> View {
        View::new(&self.options, &self.cache, now())
    }
    pub fn leagues(&self) -> &[String] {
        &self.cache.index.leagues
    }
    pub fn status(&self) -> String {
        if self.options.mode == Mode::Off {
            return "Pricing off".into();
        }
        let league = self
            .cache
            .selected(&self.options)
            .unwrap_or("Current league");
        let text = if self.worker.is_some() {
            "Refreshing".into()
        } else if let Some(e) = self.error {
            e.to_owned()
        } else if self.options.league.is_some() && !self.leagues().iter().any(|id| id == league) {
            "Select an active league".into()
        } else if let Some(entry) = self
            .cache
            .data
            .get(league)
            .and_then(|d| d.get("Currency"))
            .filter(|e| e.stamp > 0)
        {
            let age = now().saturating_sub(entry.stamp) / 60;
            format!(
                "{} · {age} min ago",
                if self.cache.due(&self.options, now()) {
                    "Stale or partial"
                } else {
                    "Cached"
                }
            )
        } else {
            "No prices yet".to_owned()
        };
        format!("{league} · {text}")
    }
    pub fn configure(&mut self, options: Options) -> io::Result<()> {
        store(&self.dir.join("market.json"), &options)?;
        if options.mode != self.options.mode || options.league != self.options.league {
            self.worker = None;
            self.queued = None;
            self.error = None;
        }
        self.options = options;
        Ok(())
    }
    pub fn request(&mut self, hwnd: isize) {
        self.request_for(hwnd, TYPES.to_vec())
    }
    fn request_for(&mut self, hwnd: isize, kinds: Vec<&'static str>) {
        if self.options.mode != Mode::Online
            || now() < self.retry
            || !self.cache.due_for(&self.options, now(), &kinds)
        {
            return;
        }
        // A rapid series of checks needs only the most recent pending category.
        if self.worker.is_some() {
            self.queued = Some((hwnd, kinds));
            return;
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let options = self.options.clone();
        let mut cache = self.cache.clone();
        let path = self.dir.join(CACHE_FILE);
        let mut delay = (300u64 << self.failures.min(4)).min(HOUR);
        let spawn = std::thread::Builder::new()
            .name("market".into())
            .spawn(move || {
                let mut status = sync(&mut cache, &options, &flag, &mut delay, &kinds);
                if flag.load(Ordering::Acquire) {
                    return;
                }
                if store(&path, &cache).is_err() {
                    status = Err("Price cache write failed");
                }
                if tx
                    .send(Completed {
                        cache,
                        status,
                        delay,
                    })
                    .is_ok()
                {
                    unsafe {
                        PostMessageW(hwnd as _, READY, 0, 0);
                    }
                }
            });
        if spawn.is_ok() {
            self.worker = Some(Worker { cancel, rx });
        } else {
            self.error = Some("Cannot start market worker");
        }
    }
    pub fn collect(&mut self) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let Ok(done) = worker.rx.try_recv() else {
            return false;
        };
        self.worker = None;
        self.cache = done.cache;
        self.error = done.status.err();
        if self.error.is_some() {
            self.retry = now().saturating_add(done.delay);
            self.failures = self.failures.saturating_add(1);
        } else {
            self.retry = 0;
            self.failures = 0;
        }
        if let Some((hwnd, kinds)) = self.queued.take() {
            self.request_for(hwnd, kinds);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::currency::Currency::{Chaos, Divine, Exalted};
    use super::*;
    use crate::{
        planner::{self, Action, Targets},
        recognition::Match,
    };

    fn sample() -> (Options, Cache) {
        let mut cache = Cache::default();
        let t = now();
        cache.index.leagues.push("Test".into());
        cache.index.stamp = t;
        let data = cache.data.entry("Test".into()).or_default();
        for kind in TYPES {
            let e = data.entry(kind.into()).or_default();
            e.stamp = t;
            if kind == "Currency" {
                e.div_ex = 200.;
            }
            if kind == "Runes" {
                e.prices.insert("Lesser Ward Rune".into(), 0.01);
            }
        }
        (
            Options {
                mode: Mode::Cached,
                minimum: 5,
                ..Options::default()
            },
            cache,
        )
    }

    #[test]
    fn all_currency_pairs_normalize_from_each_primary() {
        let (options, mut cache) = sample();
        let t = cache.index.stamp;
        // All three feeds represent 1 Divine = 300 Exalted = 20 Chaos.
        for (primary, rates) in [
            ("divine", serde_json::json!({"exalted":300, "chaos":20})),
            (
                "exalted",
                serde_json::json!({"divine":1./300., "chaos":1./15.}),
            ),
            ("chaos", serde_json::json!({"divine":0.05, "exalted":15})),
        ] {
            let body = serde_json::json!({
                "core":{"primary":primary,"rates":rates},
                "items":[{"id":"chaos","name":"Chaos Orb"}],
                "lines":[{"id":"chaos","primaryValue":0.049}]
            });
            let mut entry = parse(body.to_string().as_bytes(), "Currency").unwrap();
            entry.stamp = t;
            cache
                .data
                .get_mut("Test")
                .unwrap()
                .insert("Currency".into(), entry);
            let (_, rates) = cache.market_data(&options, t).unwrap();
            let amounts = [(Divine, 0.5), (Chaos, 10.), (Exalted, 150.)];
            for (from, amount) in amounts {
                for (to, expected) in amounts {
                    let result = rates.convert(amount, from, to).unwrap();
                    assert!((result - expected).abs() < 1e-10);
                }
            }
            let q = View::new(&options, &cache, t)
                .quote("Chaos Orb", 10, t)
                .unwrap();
            assert!((q.ex - 150.).abs() < 1e-10);
            assert!((q.chaos.unwrap() - 10.).abs() < 1e-10);
        }
    }

    #[test]
    fn malformed_optional_rates_leave_divine_and_exalted_available() {
        let (options, mut cache) = sample();
        let t = cache.index.stamp;
        for invalid in serde_json::json!([null, 0, -1, 1e13, 1e-20, "20"])
            .as_array()
            .unwrap()
        {
            let body = serde_json::json!({
                "core":{"primary":"divine","rates":{"exalted":200,"chaos":invalid}},
                "items":[{"id":"chaos","name":"Chaos Orb"}],
                "lines":[{"id":"chaos","primaryValue":0.05}]
            });
            let mut entry = parse(body.to_string().as_bytes(), "Currency").unwrap();
            entry.stamp = t;
            cache
                .data
                .get_mut("Test")
                .unwrap()
                .insert("Currency".into(), entry);
            let (_, rates) = cache.market_data(&options, t).unwrap();
            assert_eq!(rates.convert(1., Divine, Exalted), Some(200.));
            assert_eq!(rates.convert(1., Divine, Chaos), None);
            assert_eq!(rates.convert(1., Chaos, Exalted), None);
            assert_eq!(
                View::new(&options, &cache, t)
                    .quote("Divine Orb", 1, t)
                    .unwrap()
                    .chaos,
                None
            );
        }
    }

    #[test]
    fn old_cache_and_missing_chaos_price() {
        let (options, mut cache) = sample();
        let t = cache.index.stamp;
        let (_, rates) = cache.market_data(&options, t).unwrap();
        assert_eq!(rates.convert(3., Chaos, Chaos), Some(3.));
        assert_eq!(rates.convert(3., Exalted, Chaos), None);
        for value in [0., -1., f64::NAN, f64::INFINITY, 1e13] {
            assert_eq!(rates.convert(value, Exalted, Divine), None);
        }
        let body = br#"{"core":{"primary":"exalted","rates":{"divine":0.005}},"items":[{"id":"chaos","name":"Chaos Orb"}],"lines":[{"id":"chaos","primaryValue":10}]}"#;
        let mut entry = parse(body, "Currency").unwrap();
        entry.stamp = t;
        cache
            .data
            .get_mut("Test")
            .unwrap()
            .insert("Currency".into(), entry);
        let reloaded: Cache = serde_json::from_slice(&serde_json::to_vec(&cache).unwrap()).unwrap();
        let (_, rates) = reloaded.market_data(&options, t).unwrap();
        assert_eq!(rates.convert(3., Chaos, Exalted), Some(30.));
    }

    #[test]
    fn rates_follow_league_and_do_not_mix_snapshots() {
        let (mut options, mut cache) = sample();
        let t = cache.index.stamp;
        let mut other = cache.data["Test"].clone();
        let currency = other.get_mut("Currency").unwrap();
        currency.div_ex = 300.;
        currency.prices.insert("Chaos Orb".into(), 0.05);
        currency.stamp -= 120;
        cache.index.leagues.push("Other".into());
        cache.data.insert("Other".into(), other);
        let first = View::new(&options, &cache, t);
        options.league = Some("Other".into());
        let second = View::new(&options, &cache, t);
        let name = "Lesser Ward Rune";
        assert_eq!(first.quote(name, 1, t).unwrap().chaos, None);
        let q = second.quote(name, 1, t).unwrap();
        assert_eq!(q.ex, 3.);
        assert_eq!(q.chaos, Some(0.2));
        assert_eq!(q.stamp, t - 120);
        assert!(!q.stale);
        assert!(second.quote(name, 1, t + HOUR - 120).unwrap().stale);
        cache.index.leagues.pop();
        assert!(
            View::new(&options, &cache, t)
                .quote(name, 1, t)
                .unwrap()
                .stale
        );
        options.mode = Mode::Off;
        assert!(cache.market_data(&options, t).is_none());
    }

    #[test]
    fn tiny_prices_scale_before_display_rounding() {
        let (options, mut cache) = sample();
        let t = cache.index.stamp;
        let data = cache.data.get_mut("Test").unwrap();
        data.get_mut("Currency")
            .unwrap()
            .prices
            .insert("Chaos Orb".into(), 0.04);
        data.get_mut("Runes")
            .unwrap()
            .prices
            .insert("Tiny".into(), 0.00001234);
        let view = View::new(&options, &cache, t);
        assert!(view.quote("Tiny", 0, t).is_none());
        let total = view.quote("Tiny", 1000, t).unwrap();
        assert!((total.ex - 2.468).abs() < 1e-12);
        assert!((total.chaos.unwrap() - 0.3085).abs() < 1e-12);
        assert_eq!(view.display(total), "2.468 ex");
    }

    #[test]
    fn automatic_switches_at_one_divine_even_for_reciprocal_rates() {
        let (options, mut cache) = sample();
        let time = cache.index.stamp;
        let currency = cache
            .data
            .get_mut("Test")
            .unwrap()
            .get_mut("Currency")
            .unwrap();
        currency.div_ex = 49.;
        currency.prices.insert("Exalted Orb".into(), 1. / 49.);
        currency.prices.insert("Almost".into(), 0.999999999);
        let view = View::new(&options, &cache, time);
        let exact = view.quote("Exalted Orb", 49, time).unwrap();
        assert_eq!(view.display(exact), "1 div");
        assert_eq!(view.rune_equivalents(exact), "≈ 49 Ex");
        let almost = view.quote("Almost", 1, time).unwrap();
        assert!(almost.ex < 49.);
        assert_eq!(options.primary(almost), Exalted);
    }

    #[test]
    fn expiry_and_league_isolation() {
        let (mut o, mut c) = sample();
        let t = c.index.stamp;
        assert!(!c.due(&o, t + 3599));
        assert!(c.due(&o, t + 3600));
        assert!(c.due(&o, t - 1));
        c.data
            .get_mut("Test")
            .unwrap()
            .get_mut("Runes")
            .unwrap()
            .stamp -= 60;
        let v = View::new(&o, &c, t);
        let q = v.quote("Lesser Ward Rune", 3, t).unwrap();
        assert_eq!(v.display(q), "6 ex");
        assert_eq!(
            v.display(v.quote("Lesser Ward Rune", 100, t).unwrap()),
            "1 div"
        );
        assert!(v.quote("Lesser Ward Rune", 1, t + 3540).unwrap().stale);
        o.league = Some("Other".into());
        assert!(View::new(&o, &c, t).entries.is_empty());
        c.index.leagues.clear();
        o.league = Some("Test".into());
        assert!(
            View::new(&o, &c, t)
                .quote("Lesser Ward Rune", 1, t)
                .unwrap()
                .stale
        );
    }

    #[test]
    fn prices_respect_targets_and_skip_only_with_fresh_evidence() {
        let (o, mut c) = sample();
        let row = ["Arcane", "Moon"].map(|name| Match {
            name: Some(name),
            score: 1.,
            margin: 1.,
        });
        let check = |c: &Cache, targets: Targets| {
            planner::evaluate(&row, &targets, &View::new(&o, c, now())).unwrap()
        };
        assert_eq!(check(&c, Targets::new()).action, Action::Skip);
        assert_eq!(
            check(&c, Targets::from(["Lesser Ward Rune".into()])).action,
            Action::Keep
        );
        c.index.stamp -= HOUR;
        assert_eq!(check(&c, Targets::new()).action, Action::Keep);
        assert_eq!(
            check(&Cache::default(), Targets::new()).action,
            Action::Keep
        );
    }

    #[test]
    fn shared_runes_use_only_the_price_and_target_of_the_visible_item() {
        let (options, mut cache) = sample();
        let time = cache.index.stamp;
        let runes = cache
            .data
            .get_mut("Test")
            .unwrap()
            .get_mut("Runes")
            .unwrap();
        runes.prices.insert("Ward Rune".into(), 0.05);
        runes.prices.insert("Mind Rune".into(), 0.1);
        let cells = ["Volcanic", "Fire"]
            .map(|name| Match {
                name: Some(name),
                ..Default::default()
            })
            .to_vec();
        let picks = planner::picks(
            &[cells.clone(), cells.clone(), cells.clone(), cells],
            &Targets::from(["Ward Rune".to_owned()]),
            &View::new(&options, &cache, time),
            time,
            &[
                Some("Ward Rune"),
                Some("Mind Rune"),
                None,
                Some("Divine Orb"),
            ],
        );
        let get = |i: usize| picks[i].as_ref().unwrap();
        assert_eq!(get(0).reward, "★ Ward Rune");
        assert_eq!(get(0).price, "10 ex");
        assert_eq!(get(1).reward, "Mind Rune");
        assert_eq!(get(1).price, "20 ex");
        assert_eq!(get(1).tier, "BEST");
        for i in [2, 3] {
            assert_eq!(get(i).reward, "2 possible rewards");
            assert!(get(i).price.is_empty() && !get(i).high && get(i).tier == "—");
        }
    }

    #[test]
    fn wrapped_currency_rows_price_each_stack_once() {
        let (options, mut cache) = sample();
        let time = cache.index.stamp;
        let currency = cache
            .data
            .get_mut("Test")
            .unwrap()
            .get_mut("Currency")
            .unwrap();
        for name in [
            "Greater Regal Orb",
            "Greater Chaos Orb",
            "Greater Exalted Orb",
        ] {
            currency.prices.insert(name.into(), 0.05);
        }
        let rows: Vec<Vec<Match>> = [
            "Oath Cyclonic Momentum Moon Opulent Bloodletting",
            "Oath Ward Rage Volcanic Opulent Time",
            "Oath Arcane Bond Electrocuting Opulent Prismatic",
            "Oath Electrocuting Rage Volcanic",
            "Oath Arcane Bond Prismatic",
            "Oath Cyclonic Life Moon",
        ]
        .iter()
        .map(|line| {
            line.split_whitespace()
                .map(|name| Match {
                    name: Some(name),
                    score: 1.,
                    margin: 1.,
                })
                .collect()
        })
        .collect();
        let picks = planner::picks(
            &rows,
            &Targets::new(),
            &View::new(&options, &cache, time),
            time,
            &[],
        );
        for (i, name) in ["Regal", "Chaos", "Exalted", "Chaos", "Exalted", "Regal"]
            .iter()
            .enumerate()
        {
            let pick = picks[i].as_ref().unwrap();
            let prefix = if i < 3 { "3× " } else { "" };
            assert_eq!(pick.reward, format!("{prefix}Greater {name} Orb"));
            assert_eq!(pick.price, if i < 3 { "30 ex" } else { "10 ex" });
        }
    }

    #[test]
    fn rune_currency_preferences_keep_stack_ranking_and_freshness() {
        let (mut opts, mut cache) = sample();
        let t = cache.index.stamp;
        let currency = cache
            .data
            .get_mut("Test")
            .unwrap()
            .get_mut("Currency")
            .unwrap();
        currency.prices.insert("Chaos Orb".into(), 0.05);
        currency.prices.insert("Artificer's Orb".into(), 0.55);
        let rows = [["Volcanic", "Vision"], ["Arcane", "Moon"]].map(|row| {
            row.map(|name| Match {
                name: Some(name),
                score: 1.,
                margin: 1.,
            })
            .to_vec()
        });
        let run = |options: &Options, time| {
            let view = View::new(options, &cache, t);
            let mut picks = planner::picks(&rows, &Targets::new(), &view, time, &[]);
            picks.remove(0).unwrap()
        };
        let automatic = run(&opts, t);
        assert_eq!(automatic.price, "1.1 div");
        assert_eq!(automatic.equivalents, "≈ 220 Ex");
        opts.unit = Unit::Exalted;
        opts.secondary = Secondary::Both;
        let ex = run(&opts, t + 120);
        assert_eq!(ex.price, "220 ex");
        assert_eq!(ex.equivalents, "≈ 22 Chaos · 1.1 Div");
        assert_eq!(ex.age, "2m");
        let detail = planner::evaluate_at(
            &rows[0],
            &Targets::new(),
            &View::new(&opts, &cache, t),
            t,
            None,
        )
        .unwrap()
        .lines();
        assert!(detail[0].contains(&ex.equivalents));
        opts.unit = Unit::Chaos;
        opts.secondary = Secondary::One(Currency::Divine);
        let chaos = run(&opts, t);
        assert_eq!(chaos.price, "22 chaos");
        assert_eq!(chaos.equivalents, "≈ 1.1 Div");
        for pick in [automatic, ex, chaos] {
            assert_eq!(pick.tier, "BEST");
            assert!(pick.high);
        }
        let stale = run(&opts, t + HOUR);
        assert!(stale.equivalents.is_empty() && !stale.high);
        assert_eq!(stale.age, "stale");
        opts.show_conversions = false;
        assert!(run(&opts, t).equivalents.is_empty());
        opts.show_conversions = true;
        opts.mode = Mode::Off;
        let off = run(&opts, t);
        assert!(off.price.is_empty() && off.equivalents.is_empty());
    }

    #[test]
    fn rank_stacks_once_and_ignore_stale_prices() {
        let (mut o, mut c) = sample();
        let t = c.index.stamp;
        let data = c.data.get_mut("Test").unwrap();
        let currency = data.get_mut("Currency").unwrap();
        currency.prices.insert("Divine Orb".into(), 1.);
        currency.prices.insert("Artificer's Orb".into(), 0.55);
        let cells = |names: &[&'static str]| {
            names
                .iter()
                .map(|&name| Match {
                    name: Some(name),
                    score: 1.,
                    margin: 1.,
                })
                .collect::<Vec<_>>()
        };
        let rows = vec![
            cells(&["Death", "Soul", "Power", "Life"]),
            cells(&["Volcanic", "Vision"]),
            cells(&["Volcanic", "Vision"]),
            cells(&["Arcane", "Moon"]),
            cells(&["Volcanic", "Fire"]),
            vec![Match::default(); 2],
        ];
        let run = |options: &Options, targets: Targets, when| {
            planner::picks(&rows, &targets, &View::new(options, &c, t), when, &[])
        };
        let result = run(&o, Targets::new(), t + 120);
        let get = |i: usize| result[i].as_ref().unwrap();
        assert_eq!(
            [
                get(0).tier,
                get(1).tier,
                get(2).tier,
                get(3).tier,
                get(4).tier
            ],
            ["TAKE", "BEST", "TAKE", "SKIP", "—"]
        );
        assert_eq!(get(1).price, "1.1 div");
        assert_eq!(get(1).age, "2m");
        assert!(get(1).high && !get(3).high && result[5].is_none());
        let v = View::new(&o, &c, t);
        assert_eq!(v.next_update(t + 3599), Some(1000));
        assert_eq!(v.next_update(t + 3600), None);
        for p in run(&o, Targets::new(), t + HOUR).into_iter().flatten() {
            assert!(!p.high && p.tier == "—");
        }
        o.minimum = 250;
        o.highlight = 0;
        let filtered = run(&o, Targets::from(["Lesser Ward Rune".into()]), t);
        assert!(
            !filtered
                .iter()
                .flatten()
                .any(|p| p.tier == "BEST" || p.high)
        );
        assert_eq!(filtered[3].as_ref().unwrap().tier, "TAKE");
    }

    #[test]
    fn reject_invalid_market_boundaries() {
        assert!(parse(br#"[{"id":"Test"},{"id":"Test"}]"#, "leagues").is_err());
        assert!(parse(&vec![0; MAX + 1], "Runes").is_err());
        assert!(!valid_tag("tag\r\n"));
        assert!(valid_tag("W/\"abc\""));
        assert!(parse(br#"{"core":{"primary":"divine","rates":{}},"items":[{"id":"a","name":"A"}],"lines":[{"id":"a","primaryValue":1},{"id":"a","primaryValue":2}]}"#,"Runes").is_err());
        let e = Entry {
            stamp: 1,
            ttl: u64::MAX,
            ..Default::default()
        };
        assert!(!e.fresh(1 + 24 * HOUR));
    }

    #[test]
    fn legacy_options_get_highlight() {
        let o: Options =
            serde_json::from_str(r#"{"mode":"Online","league":null,"minimum":5,"unit":"Auto"}"#)
                .unwrap();
        assert_eq!(o.highlight, 100);
        assert_eq!(o.minimum, 5);
    }
    #[test]
    fn offline_modes_and_corrupt_settings() {
        let dir = PathBuf::from("../../target").join(format!("market-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("market.json"), "{").unwrap();
        let mut m = Market::open(dir.clone());
        assert_eq!(m.options.mode, Mode::Off);
        m.request(0);
        assert!(m.worker.is_none());
        let (o, c) = sample();
        m.configure(o.clone()).unwrap();
        store(&dir.join("prices.json"), &c).unwrap();
        let mut m = Market::open(dir.clone());
        assert_eq!(m.options, o);
        assert!(!m.view().entries.is_empty());
        m.cache = Cache::default();
        m.request(0);
        assert!(m.worker.is_none());
        fs::remove_file(dir.join("market.json")).unwrap();
        fs::remove_file(dir.join("prices.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn normalize_primary_currency_and_reject_ambiguous_names() {
        let body=br#"{"core":{"primary":"exalted","rates":{"divine":0.005}},"items":[{"id":"a","name":"A"},{"id":"b","name":"B"},{"id":"c","name":"B"}],"lines":[{"id":"a","primaryValue":2},{"id":"b","primaryValue":4},{"id":"c","primaryValue":5}]}"#;
        let e = parse(body, "Currency").unwrap();
        assert_eq!(e.div_ex, 200.);
        assert_eq!(e.prices["A"], 0.01);
        assert!(!e.prices.contains_key("B"));
        assert!(parse(br#"[{"id":"bad&league"}]"#, "leagues").is_err());
        assert!(parse(b"{}", "Runes").is_err());
    }

    fn coverage(c: &Cache, o: &Options) {
        let t = now();
        assert!(!c.due(o, t));
        let v = View::new(o, c, t);
        let recipes = planner::recipes();
        let n = recipes.iter().filter(|r| r.price(&v, t).is_some()).count();
        println!(
            "{}: {n}/{} recipes, {} distinct prices",
            c.selected(o).unwrap(),
            recipes.len(),
            v.entries.len()
        );
        assert!(n > 0);
        let divine = v.quote("Divine Orb", 10, t).unwrap();
        let chaos = v.quote("Chaos Orb", 1, t).unwrap();
        assert_eq!(divine.div, 10.);
        assert!((chaos.chaos.unwrap() - 1.).abs() < 1e-10);
        assert!((divine.chaos.unwrap() * chaos.ex - divine.ex).abs() < divine.ex * 1e-10);
    }
    #[test]
    #[ignore = "requires local market fixtures"]
    fn saved_market() {
        let read = |kind: &str| {
            let bytes = fs::read(format!("../../target/market/{kind}.json")).unwrap();
            let mut entry =
                parse(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes), kind).unwrap();
            entry.stamp = now();
            entry
        };
        let mut c = Cache {
            index: read("leagues"),
            ..Cache::default()
        };
        c.data.insert(
            c.index.leagues[0].clone(),
            TYPES.map(|k| (k.into(), read(k))).into(),
        );
        coverage(
            &c,
            &Options {
                mode: Mode::Cached,
                ..Options::default()
            },
        );
    }
    #[test]
    #[ignore = "explicit network test"]
    fn live_market() {
        let mut c = Cache::default();
        let o = Options {
            mode: Mode::Online,
            ..Options::default()
        };
        sync(&mut c, &o, &AtomicBool::new(false), &mut 300, &TYPES).unwrap();
        coverage(&c, &o);
    }
}
