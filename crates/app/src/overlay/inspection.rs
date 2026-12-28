//! Layout and presentation of a single manual item inspection.
use crate::{
    input::Action,
    item::Rarity,
    market::{Lookup, Market, SellerPrices},
    trade::live::Snapshot,
};
pub const WIDTH: f32 = 480.;
pub const HEADER: f32 = 68.;
pub const FOOTER: f32 = 34.;
pub const SUMMARY: f32 = 56.;
pub const TABLE: f32 = 28.;
pub const ROW: f32 = 25.;
pub const STATUS: f32 = 34.;

// Use client dimensions, not remaining travel. Growing the card to show
// filters then keeps the title in place unless a screen edge intervenes.
pub(super) fn placement(origin: Option<[u16; 2]>, client: [i32; 2], size: [i32; 2]) -> [i32; 2] {
    let [w, h] = client;
    let desired = origin.map_or([(w - size[0]) / 2, h - size[1] - h / 10], |pos| {
        std::array::from_fn(|i| (f64::from(pos[i]) * f64::from(client[i]) / 65535.).round() as i32)
    });
    std::array::from_fn(|i| desired[i].clamp(0, (client[i] - size[i]).max(0)))
}

pub(super) fn anchor(point: [i32; 2], client: [i32; 2], size: [i32; 2]) -> [u16; 2] {
    std::array::from_fn(|i| {
        let px = point[i].clamp(0, (client[i] - size[i]).max(0));
        (f64::from(px) * 65535. / f64::from(client[i].max(1))).round() as u16
    })
}

#[test]
fn drag_bounds_and_editor_anchor() {
    let client = [1920, 1080];
    let small = [480, 230];
    let editor = [480, 687];
    assert_eq!(placement(None, client, small), [720, 742]);
    let p = Some(anchor([350, 220], client, small));
    assert_eq!(placement(p, client, editor), [350, 220]);
    assert_eq!(placement(p, [3840, 2160], editor), [700, 440]);
    let edge = Some(anchor([4000, 1900], client, small));
    assert_eq!(placement(edge, client, small), [1440, 850]);
    assert_eq!(placement(edge, client, editor), [1440, 393]);
    assert_eq!(placement(edge, [640, 360], [250, 324]), [390, 36]);
    assert_eq!(anchor([-20, -400], client, editor), [0, 0]);
}

pub struct Inspection {
    pub editor: Option<crate::trade::editor::Editor>,
    pub selection: String,
    pub modifier_rows: usize,
    pub title: String,
    pub detail: String,
    pub icon: String,
    pub rarity: Option<Rarity>,
    pub market: Vec<String>,
    pub league: String,
    pub trade: bool,
    pub broad: bool,
    pub live: Snapshot,
    pub asks: SellerPrices,
}
impl Inspection {
    pub fn button(&self, x: f32, y: f32) -> Option<Action> {
        if self.editor.is_some() || self.rarity.is_none() {
            return None;
        }
        if self.trade && (282.0..465.).contains(&x) && (HEADER..HEADER + 26.).contains(&y) {
            return Some(Action::Edit);
        }
        if !(self.height() - FOOTER..self.height()).contains(&y) {
            return None;
        }
        let mut left = 17.;
        for (visible, action, width) in [
            (self.trade, Action::Trade(false), 103.),
            (self.broad, Action::Trade(true), 124.),
            (true, Action::Hide, 80.),
        ] {
            if visible {
                if (left..left + width - 5.).contains(&x) {
                    return Some(action);
                }
                left += width;
            }
        }
        None
    }
    pub fn new(item: &Lookup, mut lines: Vec<String>, prices: &Market, live: &Snapshot) -> Self {
        let league = prices.trade_league();
        let trade = item.trade.is_some() && league.is_some();
        let live = if trade && (live.offers.is_empty() || Some(live.league.as_str()) == league) {
            live.clone()
        } else {
            Snapshot::default()
        };
        let rare = item.rarity == Rarity::Rare && item.trade.is_some();
        if trade {
            // The browser shortcut and league get dedicated positions.
            lines.pop();
            if rare {
                lines.pop();
            }
        }
        let [title, detail] = item.summary.clone();
        let mut market = lines.into_iter().skip(2).collect::<Vec<_>>();
        let mut league = league.unwrap_or_default().to_owned();
        if !rare
            && let Some(meta) = market.get_mut(1)
            && let Some((info, name)) = meta.rsplit_once(" · ")
        {
            if league.is_empty() {
                league = name.into()
            }
            *meta = info.into();
        }
        Self {
            editor: None,
            selection: item
                .trade
                .as_ref()
                .map(|s| {
                    format!(
                        "{}  ·  {} of {} active",
                        if s.instant() {
                            "Instant buyout"
                        } else {
                            "Available"
                        },
                        s.selected_count(),
                        s.filter_count()
                    )
                })
                .unwrap_or_default(),
            modifier_rows: item.trade.as_ref().map_or(0, |s| s.row_count()),
            title,
            detail,
            icon: item.icon.clone(),
            rarity: Some(item.rarity),
            market,
            league,
            trade,
            broad: trade && item.trade.as_ref().is_some_and(|s| s.can_broaden()),
            asks: prices.seller_prices(&live.offers),
            live,
        }
    }
    pub fn notice([title, detail]: [String; 2]) -> Self {
        Self {
            editor: None,
            selection: String::new(),
            modifier_rows: 0,
            title,
            detail,
            icon: String::new(),
            rarity: None,
            market: vec![],
            league: String::new(),
            trade: false,
            broad: false,
            live: Snapshot::default(),
            asks: Default::default(),
        }
    }
    pub fn fallback(&self) -> Vec<String> {
        let mut out = vec![self.title.clone(), self.detail.clone()];
        out.extend(self.market.iter().cloned());
        if !self.live.message.is_empty() {
            out.push(self.live.message.clone())
        }
        if !self.live.offers.is_empty() {
            out.push(self.caption());
            if let Some(summary) = &self.asks.summary {
                out.push(format!(
                    "Lowest {} · Median {}",
                    summary.lowest, summary.median
                ));
            }
            for (i, offer) in self.live.offers.iter().enumerate() {
                let mut row = offer.to_string();
                if let Some(Some(value)) = self.asks.equivalents.get(i) {
                    row.push_str(&format!(" ≈ {value}"))
                }
                out.push(row);
            }
            if !self.asks.note.is_empty() {
                out.push(self.asks.note.clone());
            }
        }
        if self.trade {
            out.push(
                if self.broad {
                    "Ctrl+F7 Trade · Ctrl+F6 Base only"
                } else {
                    "Ctrl+F7 Trade"
                }
                .into(),
            )
        }
        out
    }
    pub fn caption(&self) -> String {
        let n = self.live.total;
        let mut label = match n {
            1 => "1 match".to_owned(),
            10000 => "10,000+ matches".to_owned(),
            _ => format!("{n} matches"),
        };
        if let Some(age) = self.live.cached {
            label.push_str(&format!("  ·  Cached {age}s"))
        }
        label
    }
    pub fn summary_height(&self) -> f32 {
        match &self.asks.summary {
            None => 0.,
            Some(summary) if summary.other.iter().any(|s| !s.is_empty()) => SUMMARY + 16.,
            Some(_) => SUMMARY,
        }
    }
    pub fn rate_height(&self) -> f32 {
        if self.asks.note.is_empty() { 0. } else { 23. }
    }
    pub fn market_height(&self) -> f32 {
        match self.market.len() {
            0 => 0.,
            1 => 40.,
            _ => 60.,
        }
    }
    pub fn height(&self) -> f32 {
        if let Some(editor) = &self.editor {
            return editor.height();
        }
        let n = self.live.offers.len();
        HEADER
            + if self.trade { 26. } else { 0. }
            + self.market_height()
            + if n > 0 { TABLE + ROW * n as f32 } else { 0. }
            + self.summary_height()
            + self.rate_height()
            + if self.live.message.is_empty() {
                0.
            } else {
                STATUS
            }
            + if self.rarity.is_some() { FOOTER } else { 0. }
    }
    pub fn size(&self, w: i32, h: i32, dpi: u32, percent: i32) -> (i32, i32) {
        let height = self.height();
        let k = (dpi.clamp(96, 480) as f32 / 96. * percent as f32 / 100.)
            .min((w - 8) as f32 / WIDTH)
            .min((h - h / 10) as f32 / height);
        ((WIDTH * k).round() as i32, (height * k).round() as i32)
    }
}
