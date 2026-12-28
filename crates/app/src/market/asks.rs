//! Presentation of the displayed asks only. Never change a seller's amount,
//! currency or position, and never include the item estimate in the sample.
use super::{Currency, Market, Options, currency::Rates, inspection::amount, now, valid_rate};
use crate::trade::live::Offer;

#[derive(Default)]
pub struct SellerPrices {
    pub summary: Option<Summary>,
    pub equivalents: Vec<Option<String>>,
    pub note: String,
}

pub struct Summary {
    pub unit: String,
    pub lowest: String,
    pub median: String,
    pub other: [String; 2],
}

impl Market {
    pub fn seller_prices(&self, offers: &[Offer]) -> SellerPrices {
        let rates = self
            .cache
            .market_data(&self.options, now())
            .map(|(_, rates)| rates);
        SellerPrices::new(offers, &self.options, rates)
    }

    #[cfg(test)]
    pub(crate) fn example_market() -> Self {
        let mut m = Market::open(std::path::PathBuf::from("../../target/no-prices-test"));
        m.options = Options {
            mode: super::Mode::Online,
            ..Default::default()
        };
        m.cache = super::Cache::default();
        m.cache.index.leagues.push("Conquerors of Wraeclast".into());
        m
    }
    #[cfg(test)]
    pub(crate) fn example_rates() -> Self {
        let mut m = Self::example_market();
        m.options.unit = super::Unit::Exalted;
        m.options.secondary = super::Secondary::Both;
        m.cache.index.stamp = now();
        m.cache.index.ttl = super::HOUR;
        let currency = m
            .cache
            .data
            .entry(m.cache.index.leagues[0].clone())
            .or_default()
            .entry("Currency".into())
            .or_default();
        currency.ttl = super::HOUR;
        currency.stamp = now();
        currency.div_ex = 500.;
        currency.prices.insert("Chaos Orb".into(), 0.03);
        m
    }
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    (values[(n - 1) / 2] + values[n / 2]) / 2.
}

fn native(offers: &[Offer]) -> Option<Summary> {
    let first = offers.first()?;
    if offers.len() < 2 || offers.iter().any(|o| o.unit != first.unit) {
        return None;
    }
    let mut values = offers
        .iter()
        .map(|o| o.amount.as_f64().filter(|v| valid_rate(*v)))
        .collect::<Option<Vec<_>>>()?;
    let mid = median(&mut values);
    Some(Summary {
        unit: first.unit.clone(),
        lowest: amount(values[0], &first.unit),
        median: amount(mid, &first.unit),
        other: Default::default(),
    })
}

impl SellerPrices {
    fn new(offers: &[Offer], options: &Options, rates: Option<Rates>) -> Self {
        use Currency::*;
        let mut result = Self::default();
        if offers.is_empty() {
            return result;
        }
        let Some(rates) = rates.filter(|r| r.fresh()) else {
            result.summary = native(offers);
            result.note = if rates.is_some() {
                "Stale exchange rates · Showing original asks"
            } else {
                "Exchange rates unavailable · Showing original asks"
            }
            .into();
            return result;
        };

        // Choose one display unit for the entire table. Automatic follows
        // the sample median so cheap and expensive rows remain comparable.
        let mut values = Vec::with_capacity(offers.len());
        let quotes: Vec<_> = offers
            .iter()
            .map(|offer| {
                let from = Currency::from_label(&offer.unit)?;
                let div = rates.convert(offer.amount.as_f64()?, from, Divine)?;
                let quote = rates.currency_quote(div)?;
                values.push(div);
                Some(quote)
            })
            .collect();
        if values.is_empty() {
            result.summary = native(offers);
            result.note = "No exchange rate for these currencies".into();
            return result;
        }
        let mid = median(&mut values);
        let primary = if let Some(q) = rates.currency_quote(mid) {
            options.primary(q)
        } else {
            return result;
        };
        if options.show_conversions {
            result.equivalents = offers
                .iter()
                .zip(&quotes)
                .map(|(offer, quote)| {
                    if offer.unit == primary.label() {
                        return None;
                    }
                    let value = quote.as_ref()?.value(primary)?;
                    Some(amount(value, primary.label()))
                })
                .collect();
        }
        if values.len() != offers.len() {
            result.summary = native(offers);
            result.note = "Some asks have no exchange rate · No mixed comparison".into();
            return result;
        }
        if offers.len() >= 2 {
            let converted = offers.iter().any(|o| o.unit != primary.label());
            let display = |div| {
                let quote = rates.currency_quote(div)?;
                let value = quote.value(primary)?;
                let mut price = amount(value, primary.label());
                if converted {
                    price.insert_str(0, "≈ ");
                }
                let other = options
                    .equivalents(quote, primary)
                    .map(|(unit, value)| amount(value, unit.label()))
                    .collect::<Vec<_>>();
                let line = if other.is_empty() {
                    String::new()
                } else {
                    format!("≈ {}", other.join("  ·  "))
                };
                Some((price, line))
            };
            if let (Some((lowest, a)), Some((median, b))) = (display(values[0]), display(mid)) {
                result.summary = Some(Summary {
                    unit: primary.label().into(),
                    lowest,
                    median,
                    other: [a, b],
                });
            }
        }
        if options.show_conversions {
            let mut pairs = Vec::new();
            for source in [Divine, Chaos, Exalted] {
                if source != primary
                    && let Some(value) = rates.convert(1., source, primary)
                {
                    pairs.push(format!(
                        "1 {} ≈ {}",
                        source.label(),
                        amount(value, primary.label())
                    ));
                }
            }
            let age = match rates.age_minutes() {
                0 => "just now".into(),
                n => format!("{n}m ago"),
            };
            result.note = format!("{}   ·   Rates updated {age}", pairs.join("   ·   "));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::{Secondary, Unit};
    fn ask(value: f64, unit: &str) -> Offer {
        Offer {
            amount: serde_json::Number::from_f64(value).unwrap(),
            unit: unit.into(),
            indexed: String::new(),
        }
    }
    #[test]
    fn mixed_sample_preserves_seller_order_and_uses_unrounded_median() {
        let mut m = Market::example_rates();
        let offers = [
            ask(1., "Div"),
            ask(10., "Chaos"),
            ask(250., "Ex"),
            ask(0.1, "Div"),
        ];
        let prices = m.seller_prices(&offers);
        assert_eq!(
            prices.equivalents,
            [
                Some("500 Ex".into()),
                Some("150 Ex".into()),
                None,
                Some("50 Ex".into())
            ]
        );
        let summary = prices.summary.unwrap();
        assert_eq!(summary.lowest, "≈ 50 Ex");
        assert_eq!(summary.median, "≈ 200 Ex");
        assert_eq!(summary.other[1], "≈ 13.33 Chaos  ·  0.4 Div");
        assert!(prices.note.contains("1 Chaos ≈ 15 Ex"));
        m.options.unit = Unit::Chaos;
        m.options.secondary = Secondary::One(Currency::Divine);
        let sample = m.seller_prices(&offers[..3]).summary.unwrap();
        assert_eq!(sample.median, "≈ 16.67 Chaos");
        assert_eq!(sample.other[1], "≈ 0.5 Div");
        m.options.unit = Unit::Divine;
        let small = m.seller_prices(&[ask(1.01, "Ex"), ask(0.00189, "Div")]);
        assert_eq!(small.summary.unwrap().median, "≈ 0.002 Div");
    }
    #[test]
    fn automatic_and_hidden_conversions() {
        let mut m = Market::example_rates();
        m.options.unit = Unit::Auto;
        let offers = [ask(2., "Div"), ask(500., "Ex"), ask(2., "Chaos")];
        let prices = m.seller_prices(&offers);
        assert_eq!(prices.summary.unwrap().unit, "Div");
        assert_eq!(m.seller_prices(&offers[1..]).summary.unwrap().unit, "Ex");
        m.options.show_conversions = false;
        let prices = m.seller_prices(&offers);
        assert!(prices.equivalents.is_empty() && prices.note.is_empty());
        assert_eq!(prices.summary.unwrap().other, ["", ""]);
        assert!(m.seller_prices(&offers[..1]).summary.is_none());
        assert!(m.seller_prices(&[]).note.is_empty());
    }
    #[test]
    fn stale_missing_or_partial_rates_never_bias_summary() {
        let mut m = Market::example_rates();
        let offers = [ask(1., "Div"), ask(20., "Ex"), ask(2., "Chaos")];
        for bad in [ask(1., "mirror"), ask(0., "Ex")] {
            assert!(
                m.seller_prices(&[ask(1., "Div"), ask(2., "Chaos"), bad])
                    .summary
                    .is_none()
            );
        }
        m.cache
            .data
            .values_mut()
            .next()
            .unwrap()
            .get_mut("Currency")
            .unwrap()
            .prices
            .clear();
        let partial = m.seller_prices(&offers);
        assert!(partial.summary.is_none());
        assert_eq!(partial.equivalents, [Some("500 Ex".into()), None, None]);
        assert!(m.seller_prices(&offers[..2]).summary.is_some());
        m.cache.index.stamp = 1;
        let stale = m.seller_prices(&offers[..2]);
        assert!(
            stale.summary.is_none() && stale.equivalents.is_empty() && stale.note.contains("Stale")
        );
        let native = m.seller_prices(&[ask(0.1, "Chaos"), ask(0.2, "Chaos")]);
        assert_eq!(native.summary.unwrap().median, "0.15 Chaos");
        m.options.league = Some("Another league".into());
        assert!(m.seller_prices(&offers).note.contains("unavailable"));
    }
}
