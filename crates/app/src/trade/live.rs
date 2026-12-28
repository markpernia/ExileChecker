//! One anonymous snapshot per manual inspection. Never follow redirects, store
//! account data, inspect browser sessions, poll the service or retry a refusal.
use super::{Search, encode};
use serde::Deserialize;
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const READY: u32 = WM_APP + 22;
const ROOT: &str = "https://www.pathofexile.com/api/trade2";
const NETWORK: &str = "Trade unavailable · Ctrl+F7 opens browser";
const INVALID: &str = "Trade response not recognized · Ctrl+F7 for browser";
#[derive(Clone, Debug)]
pub struct Offer {
    pub amount: serde_json::Number,
    pub unit: String,
    pub indexed: String,
}
impl std::fmt::Display for Offer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.amount, self.unit)?;
        if !self.indexed.is_empty() {
            write!(f, " · {} UTC", self.indexed)?;
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub league: String,
    pub total: usize,
    pub offers: Vec<Offer>,
    pub cached: Option<u64>,
    pub message: String,
}
impl Snapshot {
    fn notice(message: &str) -> Self {
        Self {
            message: message.into(),
            ..Default::default()
        }
    }
}
type Reply = Result<Snapshot, &'static str>;

#[derive(Deserialize)]
struct Matches {
    id: String,
    result: Vec<String>,
    total: usize,
}
#[derive(Deserialize)]
struct Results {
    result: Vec<Option<Row>>,
}
#[derive(Deserialize)]
struct Row {
    id: String,
    item: Gear,
    listing: Listing,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Gear {
    base_type: String,
    name: String,
    rarity: String,
    #[serde(default)]
    corrupted: bool,
}
#[derive(Deserialize)]
struct Listing {
    price: Option<Price>,
    indexed: Option<String>,
}
#[derive(Deserialize)]
struct Price {
    amount: serde_json::Number,
    currency: String,
}

fn valid_id(id: &str) -> bool {
    valid_token(id, 128)
}
fn valid_token(id: &str, max: usize) -> bool {
    (1..=max).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn ask(row: &Row, query: &serde_json::Value) -> Option<Offer> {
    let q = &query["query"];
    let item = &row.item;
    let unique = q["name"].as_str();
    let matches_base = match q["type"].as_str() {
        Some(base) => item.base_type == base,
        None => {
            unique.is_none()
                && q["filters"]["type_filters"]["filters"]["category"]["option"] == "weapon.wand"
                && item.base_type.ends_with(" Wand")
        }
    };
    if !matches_base
        || unique.is_some_and(|n| n != item.name)
        || item.rarity != if unique.is_some() { "Unique" } else { "Rare" }
        || item.corrupted
            != (q["filters"]["misc_filters"]["filters"]["corrupted"]["option"] == "true")
    {
        return None;
    }
    let price = row.listing.price.as_ref()?;
    let amount = price.amount.as_f64()?;
    if !amount.is_finite()
        || amount <= 0.
        || amount > 1e12
        || price.currency.len() > 40
        || !valid_id(&price.currency)
    {
        return None;
    }
    let unit = match price.currency.as_str() {
        "exalted" => "Ex",
        "divine" => "Div",
        "chaos" => "Chaos",
        other => other,
    };
    let mut indexed = String::new();
    if let Some(t) = row.listing.indexed.as_deref()
        && (t.ends_with('Z') || t.ends_with("+00:00"))
        && let Some(prefix) = t.get(..16)
        && prefix.bytes().zip(b"0000-00-00T00:00").all(|(c, &p)| {
            if p == b'0' {
                c.is_ascii_digit()
            } else {
                c == p
            }
        })
    {
        indexed = format!("{} {}", &prefix[5..10], &prefix[11..]);
    }
    Some(Offer {
        amount: price.amount.clone(),
        unit: unit.into(),
        indexed,
    })
}
fn budget(limit: &str, state: &str) -> u64 {
    let triple = |s: &str| -> Option<(u64, u64, u64)> {
        let mut fields = s.trim().split(':');
        Some((
            fields.next()?.parse().ok()?,
            fields.next()?.parse().ok()?,
            fields.next()?.parse().ok()?,
        ))
    };
    limit
        .split(',')
        .filter_map(triple)
        .filter_map(|(cap, window, _)| {
            let (used, _, penalty) = state
                .split(',')
                .filter_map(triple)
                .find(|s| s.1 == window)?;
            Some(penalty.max(if used >= cap { window } else { 0 }))
        })
        .max()
        .unwrap_or(0)
}
fn read<T: serde::de::DeserializeOwned>(
    mut r: ureq::http::Response<ureq::Body>,
    pause: &mut u64,
) -> Result<T, &'static str> {
    let header = |k: &str| {
        r.headers()
            .get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    for rule in header("x-rate-limit-rules").split(',').take(8) {
        let key = format!("x-rate-limit-{}", rule.trim().to_ascii_lowercase());
        *pause = (*pause).max(budget(header(&key), header(&format!("{key}-state"))));
    }
    *pause = (*pause).max(header("retry-after").parse().unwrap_or(0));
    match r.status().as_u16() {
        200 => {}
        429 => {
            *pause = (*pause).max(60);
            return Err("Trade rate limited · Try later");
        }
        401 | 403 => {
            *pause = (*pause).max(300);
            return Err("Trade access denied · Ctrl+F7 for browser");
        }
        _ => return Err(NETWORK),
    }
    if !header("content-type").starts_with("application/json") {
        return Err(INVALID);
    }
    let bytes = r
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| INVALID)?;
    serde_json::from_slice(&bytes).map_err(|_| INVALID)
}
#[derive(Clone, PartialEq)]
struct Request {
    league: String,
    body: serde_json::Value,
}
impl Request {
    fn fetch(&self, cancel: &AtomicBool, pause: &mut u64) -> Reply {
        if cancel.load(Ordering::Acquire) {
            return Err("Cancelled");
        }
        let agent = crate::market::agent();
        let response = agent
            .post(format!("{ROOT}/search/poe2/{}", encode(&self.league)))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send(self.body.to_string().as_bytes())
            .map_err(|_| NETWORK)?;
        let found: Matches = read(response, pause)?;
        if found.result.is_empty() {
            return Ok(Snapshot::notice("No matching listings"));
        }
        let ids = &found.result[..found.result.len().min(10)];
        if !valid_token(&found.id, 2048) || !ids.iter().all(|s| valid_id(s)) {
            return Err(INVALID);
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Cancelled");
        }
        let response = agent
            .get(format!("{ROOT}/fetch/{}?query={}", ids.join(","), found.id))
            .header("Accept", "application/json")
            .call()
            .map_err(|_| NETWORK)?;
        let rows: Results = read(response, pause)?;
        let mut snapshot = Snapshot {
            league: self.league.clone(),
            total: found.total,
            ..Default::default()
        };
        for id in ids {
            if let Some(row) = rows.result.iter().flatten().find(|r| &r.id == id)
                && let Some(price) = ask(row, &self.body)
            {
                snapshot.offers.push(price);
            }
        }
        if snapshot.offers.is_empty() {
            return Err("No verified prices · Ctrl+F7 for browser");
        }
        Ok(snapshot)
    }
}

struct Pending {
    request: Request,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<(Reply, u64)>,
}
#[derive(Default)]
pub struct Live {
    pending: Option<Pending>,
    cache: VecDeque<(Instant, Request, Snapshot)>,
    blocked: Option<Instant>,
    pub snapshot: Snapshot,
}
impl Live {
    pub fn disable(&mut self) {
        self.clear();
        self.cache.clear();
    }
    pub fn clear(&mut self) {
        if let Some(job) = &self.pending {
            job.cancel.store(true, Ordering::Release)
        }
        self.snapshot = Snapshot::default();
    }
    pub fn collect(&mut self) -> bool {
        let Some(job) = self.pending.as_ref() else {
            return false;
        };
        let (reply, pause) = match job.rx.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => (Err(NETWORK), 10),
        };
        let job = self.pending.take().unwrap();
        let now = Instant::now();
        self.blocked = now.checked_add(Duration::from_secs(pause.clamp(3, 86400)));
        if job.cancel.load(Ordering::Acquire) {
            return false;
        }
        self.snapshot = match reply {
            Ok(rows) => {
                self.cache.push_front((now, job.request, rows.clone()));
                self.cache.truncate(12);
                rows
            }
            Err(reason) => Snapshot::notice(reason),
        };
        true
    }
    // Keep an open draft and the previous snapshot intact during cooldown.
    pub fn wait_reason(&self, search: &Search, league: &str) -> Option<String> {
        if self.pending.is_some() {
            return Some("Previous search finishing · Try Search again shortly".into());
        }
        let until = self.blocked.filter(|t| *t > Instant::now())?;
        let body = search.query(false);
        if self.cache.iter().any(|(at, key, _)| {
            at.elapsed().as_secs() < 60 && key.league == league && key.body == body
        }) {
            return None;
        }
        Some(format!(
            "Trade cooldown · Try Search again in {}s",
            until.saturating_duration_since(Instant::now()).as_secs() + 1
        ))
    }
    pub fn start(&mut self, tray: HWND, search: &Search, league: &str) {
        self.clear();
        self.collect();
        let request = Request {
            league: league.into(),
            body: search.query(false),
        };
        self.cache.retain(|(at, _, _)| at.elapsed().as_secs() < 60);
        if let Some((at, _, rows)) = self.cache.iter().find(|(_, key, _)| key == &request) {
            self.snapshot = rows.clone();
            self.snapshot.cached = Some(at.elapsed().as_secs());
            return;
        }
        if self.pending.is_some() {
            self.snapshot.message = "Previous search finishing · Copy again shortly".into();
            return;
        }
        if let Some(until) = self.blocked.filter(|t| *t > Instant::now()) {
            self.snapshot.message = format!(
                "Trade cooldown · Try again in {}s",
                until.saturating_duration_since(Instant::now()).as_secs() + 1
            );
            return;
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let lookup = request.clone();
        let hwnd = tray as isize;
        if std::thread::Builder::new()
            .name("trade-snapshot".into())
            .spawn(move || {
                let mut pause = 3;
                let result = lookup.fetch(&flag, &mut pause);
                if tx.send((result, pause)).is_ok() {
                    unsafe {
                        PostMessageW(hwnd as HWND, READY, 0, 0);
                    }
                }
            })
            .is_err()
        {
            self.snapshot.message = NETWORK.into();
            return;
        }
        self.pending = Some(Pending {
            request,
            rx,
            cancel,
        });
        self.snapshot.message = "Checking seller asks…".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wand() -> Search {
        let text = "Item Class: Wands
Rarity: Rare
Sample Wand
Withered Wand
--------
Quality: +7% (augmented)
--------
Sockets: S
--------
Item Level: 81
--------
Grants Skill: Level 18 Chaos Bolt (implicit)
--------
+1 to Level of all Spell Skills (rune)
--------
+162 to maximum Mana (augmented)
+4 to Level of all Chaos Spell Skills
14% increased Critical Spell Damage Bonus
Gain 17 Life per enemy killed
22% increased Withered Magnitude
89% increased Damage over Time";
        Search::new(&crate::item::parse(text).unwrap(), "UniqueWeapons").unwrap()
    }
    #[test]
    fn wand_filters() {
        let s = wand();
        assert_eq!(s.filter_count(), 10); // Includes optional total Mana.
        assert_eq!(s.query(true)["query"]["type"], "Withered Wand");
        assert_eq!(
            s.query(false)["query"]["filters"]["type_filters"]["filters"]["category"]["option"],
            "weapon.wand"
        );
        assert_eq!(s.selected_count(), 4);
        let q = s.query(false);
        assert_eq!(q["query"]["status"]["option"], "securable");
        let stats = q["query"]["stats"][0]["filters"].as_array().unwrap();
        for (id, min) in [
            (4226189338u32, 4),
            (967627487, 80),
            (3973629633, 19),
            (274716455, 12),
        ] {
            assert!(
                stats
                    .iter()
                    .any(|f| f["id"] == format!("explicit.stat_{id}") && f["value"]["min"] == min),
                "{q}"
            );
        }
    }
    #[test]
    #[ignore = "manual four modifier instant trade comparison"]
    fn wand_comparison() {
        wand_filters();
        let mut query = request();
        query.body = wand().query(false);
        let snapshot = query.fetch(&AtomicBool::new(false), &mut 3).unwrap();
        println!("{} matches, {:?}", snapshot.total, snapshot.offers);
    }
    fn request() -> Request {
        let text = "Item Class: One Hand Maces\nRarity: Unique\nTrenchtimbre\nRuneforged Spiked Club\n--------\nItem Level: 80\n--------\nCorrupted";
        let search = Search::new(&crate::item::parse(text).unwrap(), "UniqueWeapons").unwrap();
        Request {
            league: "Conquerors of Wraeclast".into(),
            body: search.query(false),
        }
    }
    #[test]
    fn exact_prices_only() {
        let mut row:Row=serde_json::from_str(r#"{"id":"a","item":{"name":"Trenchtimbre","baseType":"Runeforged Spiked Club","corrupted":true,"rarity":"Unique"},"listing":{"price":{"amount":2.5,"currency":"divine"},"indexed":"2026-12-26T14:37:20Z"}}"#).unwrap();
        let q = request().body;
        assert_eq!(
            ask(&row, &q).unwrap().to_string(),
            "2.5 Div · 12-26 14:37 UTC"
        );
        row.item.corrupted = false;
        assert!(ask(&row, &q).is_none());
        row.item.corrupted = true;
        row.item.base_type = "Spiked Club".into();
        assert!(ask(&row, &q).is_none());
        row.item.base_type = "Runeforged Spiked Club".into();
        row.listing.price = None;
        assert!(ask(&row, &q).is_none());
    }
    #[test]
    fn limits_and_identifiers() {
        assert_eq!(budget("5:10:60,30:300:1800", "2:10:0,30:300:0"), 300);
        assert_eq!(budget("5:10:60", "1:10:0"), 0);
        assert_eq!(budget("5:10:60", "3:10:57"), 57);
        for id in ["", "../", "a#b", "x?y", "a,b"] {
            assert!(!valid_id(id))
        }
    }
    #[test]
    fn dismissed_job_only_updates_rate_limit() {
        let (tx, rx) = mpsc::channel();
        let mut live = Live {
            pending: Some(Pending {
                request: request(),
                cancel: Arc::default(),
                rx,
            }),
            ..Default::default()
        };
        live.clear();
        tx.send((Ok(Snapshot::notice("old")), 300)).unwrap();
        assert!(!live.collect());
        assert!(live.blocked.unwrap() > Instant::now());
        assert!(live.snapshot.message.is_empty() && live.cache.is_empty());
    }
    #[test]
    #[ignore = "explicit anonymous equipment search"]
    fn anonymous_asks() {
        let mut pause = 3;
        let lines = request()
            .fetch(&AtomicBool::new(false), &mut pause)
            .unwrap();
        println!("{lines:?}");
        assert!((1..=10).contains(&lines.offers.len()));
    }
    #[test]
    #[ignore = "explicit granted skill and damage-over-time trade test"]
    fn wand_skill_search() {
        let text = "Item Class: Wands\nRarity: Rare\nSample Wand\nWithered Wand\n--------\nItem Level: 80\n--------\nGrants Skill: Level 15 Chaos Bolt\n--------\n54% increased Damage over Time";
        let mut search = Search::new(&crate::item::parse(text).unwrap(), "UniqueWeapons").unwrap();
        assert_eq!(search.filter_count(), 2);
        for f in &mut search.filters {
            f.selected = true;
        }
        let mut query = request();
        query.body = search.query(false);
        let snapshot = query.fetch(&AtomicBool::new(false), &mut 3).unwrap();
        println!(
            "{} wand matches, {} prices",
            snapshot.total,
            snapshot.offers.len()
        );
        assert!(!snapshot.offers.is_empty());
    }
    #[test]
    #[ignore = "explicit filtered instant buyout search"]
    fn filtered_unique_asks() {
        let mut editor = crate::trade::editor::sample();
        editor.click(340., 84., false);
        let ids = editor
            .rows()
            .enumerate()
            .filter(|(_, r)| {
                r.name.contains("increased Attack Speed") || r.name.contains("Level of all Minion")
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 2);
        for i in ids {
            editor.click(55., 165. + crate::trade::editor::STEP * i as f32, false);
        }
        let mut req = request();
        req.body = editor.search.query(false);
        let snapshot = req.fetch(&AtomicBool::new(false), &mut 3).unwrap();
        println!(
            "{} filtered matches, {} prices",
            snapshot.total,
            snapshot.offers.len()
        );
        assert!(!snapshot.offers.is_empty());
    }
    #[test]
    #[ignore = "manual anonymous pseudo total search"]
    fn pseudo_total_asks() {
        let mut e = crate::trade::editor::advanced_sample();
        for f in &mut e.search.filters {
            f.selected = matches!(f.field, super::super::Field::Pseudo(_));
        }
        let mut req = request();
        req.body = e.search.query(false);
        req.body["query"]["type"] = serde_json::json!("Gold Ring");
        let lines = req.fetch(&AtomicBool::new(false), &mut 3).unwrap();
        println!("{} matches, {} prices", lines.total, lines.offers.len());
    }
    #[test]
    #[ignore = "explicit anonymous rare equipment search"]
    fn anonymous_rare_asks() {
        let text = "Item Class: Rings\nRarity: Rare\nSample Ring\nGold Ring\n--------\nItem Level: 80\n--------\n+60 to maximum Life\n+20% to Fire Resistance";
        let search = Search::new(&crate::item::parse(text).unwrap(), "UniqueAccessories").unwrap();
        let req = Request {
            league: "Conquerors of Wraeclast".into(),
            body: search.query(false),
        };
        assert_eq!(
            req.body["query"]["stats"][0]["filters"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let lines = req.fetch(&AtomicBool::new(false), &mut 3).unwrap();
        println!("{lines:?}");
        assert!((1..=10).contains(&lines.offers.len()));
    }
    #[test]
    fn cache_scoped_to_league_and_filters() {
        let req = request();
        let text = "Item Class: One Hand Maces\nRarity: Unique\nTrenchtimbre\nRuneforged Spiked Club\n--------\nItem Level: 80\n--------\nCorrupted";
        let search = Search::new(&crate::item::parse(text).unwrap(), "UniqueWeapons").unwrap();
        let mut live = Live {
            blocked: Some(Instant::now() + Duration::from_secs(60)),
            ..Default::default()
        };
        live.cache
            .push_back((Instant::now(), req.clone(), Snapshot::notice("3 Chaos")));
        live.start(std::ptr::null_mut(), &search, &req.league);
        assert!(live.wait_reason(&search, &req.league).is_none());
        assert!(live.wait_reason(&search, "Standard").is_some());
        assert!(live.snapshot.cached.is_some());
        assert_eq!(live.snapshot.message, "3 Chaos");
        live.start(std::ptr::null_mut(), &search, "Standard");
        assert!(live.snapshot.message.contains("cooldown"));
        let other = Search::new(
            &crate::item::parse(text.trim_end_matches("Corrupted")).unwrap(),
            "UniqueWeapons",
        )
        .unwrap();
        live.start(std::ptr::null_mut(), &other, &req.league);
        assert!(live.snapshot.message.contains("cooldown"));
    }
}
