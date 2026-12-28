//! One league snapshot for both rune rewards and item estimates. All rates
//! are units per Divine. Rounding belongs to the final display only.
use super::{BTreeMap, Cache, Entry, Mode, Options, Quote, Unit, valid_rate};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Currency {
    Divine,
    Exalted,
    Chaos,
}

impl Currency {
    pub(super) fn from_label(label: &str) -> Option<Self> {
        [Self::Exalted, Self::Divine, Self::Chaos]
            .into_iter()
            .find(|c| c.label() == label)
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Exalted => "Ex",
            Self::Divine => "Div",
            Self::Chaos => "Chaos",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Secondary {
    #[default]
    Auto,
    Both,
    One(Currency),
}

impl Unit {
    pub fn fixed(self) -> Option<Currency> {
        match self {
            Self::Auto => None,
            Self::Exalted => Some(Currency::Exalted),
            Self::Divine => Some(Currency::Divine),
            Self::Chaos => Some(Currency::Chaos),
        }
    }
}

impl Options {
    pub fn allows_secondary(&self, choice: Secondary) -> bool {
        self.show_conversions
            && !matches!(choice, Secondary::One(c) if Some(c) == self.unit.fixed())
    }

    // Resolve once using the whole stack, so per-item and total prices agree.
    pub(super) fn primary(&self, quote: Quote) -> Currency {
        self.unit
            .fixed()
            .filter(|&unit| quote.value(unit).is_some())
            .unwrap_or(if quote.div >= 1. {
                Currency::Divine
            } else {
                Currency::Exalted
            })
    }

    pub(super) fn conversions(&self, quote: Quote) -> impl Iterator<Item = (Currency, f64)> {
        let primary = self.primary(quote);
        self.equivalents(quote, primary)
    }

    pub(super) fn equivalents(
        &self,
        quote: Quote,
        primary: Currency,
    ) -> impl Iterator<Item = (Currency, f64)> {
        use Currency::*;
        let automatic = match primary {
            Exalted => Divine,
            Divine => Exalted,
            Chaos if quote.div >= 1. => Divine,
            Chaos => Exalted,
        };
        let preferred = match self.secondary {
            Secondary::One(unit) if unit != primary && quote.value(unit).is_some() => unit,
            _ => automatic,
        };
        let both = self.secondary == Secondary::Both;
        let enabled = self.show_conversions && !quote.stale;
        [Exalted, Chaos, Divine]
            .into_iter()
            .filter(move |&unit| enabled && unit != primary && (both || unit == preferred))
            .filter_map(move |unit| Some((unit, quote.value(unit)?)))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Rates {
    exalted: f64,
    chaos: Option<f64>,
    stamp: u64,
    expires: u64,
    time: u64,
    stale: bool,
}

impl Cache {
    pub(super) fn market_data(
        &self,
        options: &Options,
        time: u64,
    ) -> Option<(&BTreeMap<String, Entry>, Rates)> {
        if options.mode == Mode::Off {
            return None;
        }
        let league = self.selected(options)?;
        let data = self.data.get(league)?;
        let currency = data.get("Currency")?;
        if !valid_rate(currency.div_ex) {
            return None;
        }
        let chaos = currency
            .prices
            .get("Chaos Orb")
            .copied()
            .filter(|v| valid_rate(*v))
            .map(f64::recip)
            .filter(|v| valid_rate(*v));
        let rates = Rates {
            exalted: currency.div_ex,
            chaos,
            stamp: currency.stamp,
            expires: currency.expires().min(self.index.expires()),
            time,
            stale: !self.index.leagues.iter().any(|id| id == league)
                || !currency.fresh(time)
                || !self.index.fresh(time),
        };
        Some((data, rates))
    }
}

impl Rates {
    fn per_divine(self, unit: Currency) -> Option<f64> {
        match unit {
            Currency::Divine => Some(1.0),
            Currency::Exalted => Some(self.exalted),
            Currency::Chaos => self.chaos,
        }
    }

    pub(super) fn convert(self, amount: f64, from: Currency, to: Currency) -> Option<f64> {
        if !valid_rate(amount) {
            return None;
        }
        if from == to {
            return Some(amount);
        }
        let value = exact_boundary(amount / self.per_divine(from)? * self.per_divine(to)?);
        (value.is_finite() && value > 0.0).then_some(value)
    }

    pub(super) fn stale_for(self, entry: &Entry) -> bool {
        self.stale || !entry.fresh(self.time)
    }

    pub(super) fn fresh(self) -> bool {
        !self.stale
    }

    pub(super) fn age_minutes(self) -> u64 {
        self.time.saturating_sub(self.stamp) / 60
    }

    pub(super) fn quote(self, div: f64, entry: &Entry) -> Option<Quote> {
        let mut quote = self.currency_quote(div)?;
        quote.stale = self.stale_for(entry);
        quote.stamp = self.stamp.min(entry.stamp);
        quote.expires = self.expires.min(entry.expires());
        Some(quote)
    }

    pub(super) fn currency_quote(self, div: f64) -> Option<Quote> {
        Some(Quote {
            div,
            ex: self.convert(div, Currency::Divine, Currency::Exalted)?,
            chaos: self.convert(div, Currency::Divine, Currency::Chaos),
            stale: self.stale,
            stamp: self.stamp,
            expires: self.expires,
        })
    }
}

// A reciprocal followed by multiplication can land a few floating-point
// steps below an exact price (e.g. 49 × 1/49). Keep real fractions intact.
fn exact_boundary(value: f64) -> f64 {
    let whole = value.round();
    if whole >= 1. && (value - whole).abs() <= (2. * f64::EPSILON * whole).min(1e-10) {
        whole
    } else {
        value
    }
}

impl Quote {
    pub(super) fn value(self, unit: Currency) -> Option<f64> {
        match unit {
            Currency::Exalted => Some(self.ex),
            Currency::Divine => Some(self.div),
            Currency::Chaos => self.chaos,
        }
    }

    pub(super) fn stack(mut self, qty: u32, time: u64) -> Option<Self> {
        if qty == 0 {
            return None;
        }
        let count = f64::from(qty);
        self.div = exact_boundary(self.div * count);
        self.ex = exact_boundary(self.ex * count);
        self.chaos = self.chaos.map(|v| exact_boundary(v * count));
        self.stale |= time >= self.expires || time < self.stamp;
        Some(self)
    }
}
