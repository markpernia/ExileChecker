//! DirectWrite equipment card and filter editor. Use the existing
//! layered window, native typefaces and local icon cache.
use super::{Painter, rect};
use crate::{item::Rarity, overlay::inspection::*};
use windows::core::Result;

const GOLD: u32 = 0xdab575;
const MUTED: u32 = 0xbeb3a4;
const LIGHT: u32 = 0xffeed3;
const RULE: u32 = 0x594431;
fn currency(unit: &str) -> &str {
    match unit {
        "Div" => "Divine Orb",
        "Ex" => "Exalted Orb",
        "Chaos" => "Chaos Orb",
        "annul" => "Orb of Annulment",
        "regal" => "Regal Orb",
        "alchemy" => "Orb of Alchemy",
        "vaal" => "Vaal Orb",
        "chance" => "Orb of Chance",
        "perfect-exalted" => "Perfect Exalted Orb",
        "greater-exalted" => "Greater Exalted Orb",
        _ => "",
    }
}
impl Painter {
    pub(super) fn inspection(&self, c: &Inspection, width: f32, height: f32) -> Result<()> {
        let k = width / WIDTH;
        let area = |x: f32, y: f32, w: f32, h: f32| rect(x * k, y * k, (x + w) * k, (y + h) * k);
        let fill = |x, y, w, h, tone| self.fill(area(x, y, w, h), tone);
        let text = |s: &str, x, y, w, h, size: f32, tone, bold| {
            self.text(s, area(x, y, w, h), size * k, tone, bold)
        };
        let icon = |name: &str, x: f32, y: f32, r: f32| {
            !name.is_empty() && self.icon(name, x * k, y * k, r * k)
        };
        let rule = |y| fill(10., y, 460., 1., RULE);
        let tint = match c.rarity {
            Some(Rarity::Rare) => 0xffe68d,
            Some(Rarity::Unique) => 0xffa66c,
            Some(Rarity::Magic) => 0xa6c8ff,
            Some(Rarity::Gem) => 0x8be4c8,
            None => 0xffb594,
            _ => LIGHT,
        };
        let bottom = height / k;
        self.fill(rect(0., 0., width, height), 0x0d0e10);
        fill(2., 2., 476., bottom - 4., 0x181717);
        for i in 0..32 {
            let d = 31 - i;
            let col = ((35 + d / 2) << 16) + ((30 + d / 4) << 8) + (27 + d / 7);
            fill(3., 3. + i as f32 * 2., 474., 2., col);
        }
        let start = if c.rarity.is_some() {
            fill(13., 10., 48., 48., 0x856339);
            fill(14., 11., 46., 46., 0x121112);
            if !icon(&c.icon, 37., 34., 21.) {
                for i in -10i32..=10 {
                    let span = (11 - i.abs()) as f32;
                    fill(37. - span, 34. + i as f32, 2. * span, 1., GOLD);
                    if span > 2. {
                        fill(39. - span, 34. + i as f32, 2. * span - 4., 1., 0x211d19);
                    }
                }
            }
            73.
        } else {
            18.
        };
        let corrupted = c.detail.ends_with(" · Corrupted");
        let end = if corrupted { 346. } else { 443. };
        if c.rarity.is_some() {
            for dx in [0., 5.] {
                for dy in [0., 5., 10.] {
                    fill(end + 8. + dx, 16. + dy, 2.5, 2.5, 0xb29973);
                }
            }
        }
        text(&c.title, start, 8., end - start, 29., 21., tint, true)?;
        text(
            c.detail.trim_end_matches(" · Corrupted"),
            start,
            36.,
            465. - start,
            22.,
            14.,
            0xddd0bc,
            false,
        )?;
        if corrupted {
            fill(374., 14., 91., 21., 0x542720);
            text("CORRUPTED", 383., 14., 80., 21., 11.5, 0xffad98, true)?;
        }
        let mut y = HEADER;
        if let Some(editor) = &c.editor {
            use crate::trade::editor::{STEP, TOP};
            let button = |s: &str, x: f32, y: f32, w: f32, h: f32, on: bool| -> Result<()> {
                fill(x, y, w, h, if on { 0xcaa569 } else { 0x655137 });
                fill(
                    x + 1.,
                    y + 1.,
                    w - 2.,
                    h - 2.,
                    if on { 0x4c3922 } else { 0x272320 },
                );
                text(
                    s,
                    x + 7.,
                    y,
                    w - 13.,
                    h,
                    13.,
                    if on { 0xffe6ae } else { 0xe2d6c3 },
                    on,
                )
            };
            rule(68.);
            text("LISTINGS", 16., 74., 138., 29., 12., GOLD, true)?;
            button(
                "All available",
                160.,
                74.,
                147.,
                29.,
                !editor.search.instant(),
            )?;
            button(
                "Instant buyout",
                313.,
                74.,
                152.,
                29.,
                editor.search.instant(),
            )?;
            text("MINIMUM ROLL", 16., 107., 139., 27., 12., GOLD, true)?;
            for (i, p) in [80, 90, 100].into_iter().enumerate() {
                button(
                    &format!("{p}%"),
                    160. + 60. * i as f32,
                    107.,
                    55.,
                    27.,
                    editor.tolerance() == p,
                )?;
            }
            if editor.pages() > 1 {
                button("‹", 358., 107., 40., 27., false)?;
                text(
                    &format!("{}/{}", editor.page + 1, editor.pages()),
                    401.,
                    107.,
                    28.,
                    27.,
                    13.,
                    LIGHT,
                    false,
                )?;
                button("›", 430., 107., 36., 27., false)?;
            }
            text(
                &format!("MODIFIERS  ({})", editor.total_rows()),
                16.,
                134.,
                215.,
                24.,
                11.,
                MUTED,
                true,
            )?;
            text("ROLL", 282., 134., 60., 24., 11., MUTED, true)?;
            text("MINIMUM", 366., 134., 95., 24., 11., MUTED, true)?;
            if editor.rows().next().is_none() {
                text(
                    "No modifiers in the copied item",
                    16.,
                    TOP,
                    446.,
                    STEP,
                    14.,
                    MUTED,
                    false,
                )?;
            }
            for (i, row) in editor.rows().enumerate() {
                let top = TOP + i as f32 * STEP;
                fill(
                    9.,
                    top,
                    462.,
                    STEP - 1.,
                    if row.on { 0x312a20 } else { 0x211f1e },
                );
                let bx = if row.selectable { 39. } else { 16. };
                let bw = 13. + row.source.len() as f32 * 6.7;
                let (bg, fg) = match row.source {
                    "PREFIX" => (0x213c33, 0x9fe5bb),
                    "SUFFIX" => (0x3c2b45, 0xdeb4fa),
                    "AUGMENT" => (0x174b72, 0xbfe5ff),
                    "UNIQUE EXPLICIT" => (0x502e1b, 0xffb77d),
                    "IMPLICIT" => (0x293d44, 0xa2d5da),
                    "PSEUDO" => (0x283345, 0xb6cff1),
                    _ => (0x36312c, 0xd4c9b8),
                };
                fill(bx, top + 32., bw, 15., bg);
                text(row.source, bx + 5., top + 32., bw - 9., 15., 11., fg, false)?;
                if let Some(tier) = row.tier {
                    let tx = bx + bw + 6.;
                    let (bg, fg) = match tier {
                        1 => (0xffd566, 0x281a06),
                        2 => (0x5d431b, 0xffdc81),
                        _ => (0x35312d, 0xe5d6bd),
                    };
                    fill(tx, top + 32., 51., 15., bg);
                    text(
                        &format!("TIER {tier}"),
                        tx + 6.,
                        top + 32.,
                        41.,
                        15.,
                        11.,
                        fg,
                        true,
                    )?;
                }
                if !row.range.is_empty() && row.tier.is_none() {
                    let tx = bx + bw + 6.;
                    text(
                        &format!("Range {}", row.range),
                        tx,
                        top + 32.,
                        276. - tx,
                        15.,
                        11.5,
                        GOLD,
                        false,
                    )?;
                }
                if !row.selectable {
                    if row.name.chars().count() > 53
                        && let Some((mid, _)) = row
                            .name
                            .match_indices(' ')
                            .min_by_key(|(i, _)| i.abs_diff(row.name.len() / 2))
                    {
                        text(
                            &row.name[..mid],
                            16.,
                            top + 1.,
                            360.,
                            16.,
                            12.5,
                            LIGHT,
                            false,
                        )?;
                        text(
                            &row.name[mid + 1..],
                            16.,
                            top + 16.,
                            360.,
                            16.,
                            12.5,
                            LIGHT,
                            false,
                        )?;
                    } else {
                        text(row.name, 16., top, 360., 32., 13., LIGHT, false)?;
                    }
                    text("View only", 390., top, 75., STEP, 12., MUTED, false)?;
                    continue;
                }
                fill(
                    16.,
                    top + 9.,
                    15.,
                    15.,
                    if row.on { GOLD } else { 0x796954 },
                );
                fill(17., top + 10., 13., 13., 0x161414);
                if row.on {
                    fill(20., top + 13., 7., 7., GOLD)
                }
                let tone = if row.on { LIGHT } else { 0xd6cbbd };
                if row.name.chars().count() > 36
                    && let Some((mid, _)) = row
                        .name
                        .match_indices(' ')
                        .min_by_key(|(i, _)| i.abs_diff(row.name.len() / 2))
                {
                    text(
                        &row.name[..mid],
                        39.,
                        top + 1.,
                        234.,
                        16.,
                        12.5,
                        tone,
                        false,
                    )?;
                    text(
                        &row.name[mid + 1..],
                        39.,
                        top + 16.,
                        234.,
                        16.,
                        12.5,
                        tone,
                        false,
                    )?;
                } else {
                    text(row.name, 39., top, 234., 32., 14., tone, false)?;
                }
                text(&row.value, 282., top, 55., STEP, 14., MUTED, false)?;
                if let Some(min) = &row.min {
                    button("−", 344., top + 12., 31., 26., false)?;
                    text(
                        min,
                        382.,
                        top,
                        51.,
                        STEP,
                        15.,
                        if row.on { GOLD } else { MUTED },
                        true,
                    )?;
                    button("+", 435., top + 12., 31., 26., false)?;
                } else {
                    text("Match", 383., top, 51., STEP, 13., MUTED, false)?;
                }
            }
            let hint = if editor.warning.is_empty() {
                format!(
                    "{} of {} selectable filters active   ·   Shift ±10 steps",
                    editor.search.selected_count(),
                    editor.search.filter_count()
                )
            } else {
                editor.warning.clone()
            };
            text(
                &hint,
                16.,
                bottom - 79.,
                450.,
                32.,
                13.,
                if editor.warning.is_empty() {
                    MUTED
                } else {
                    0xff9473
                },
                false,
            )?;
            button("Reset", 14., bottom - 44., 98., 34., false)?;
            button("Cancel", 120., bottom - 44., 100., 34., false)?;
            button(
                if editor.live {
                    "Search listings"
                } else {
                    "Open filtered trade search"
                },
                229.,
                bottom - 44.,
                237.,
                34.,
                true,
            )?;
        } else {
            if c.trade {
                rule(y);
                text(&c.selection, 17., y, 246., 26., 13., MUTED, false)?;
                fill(282., y + 3., 76., 20., 0x403425);
                text("Ctrl+Space", 287., y, 68., 26., 12.5, LIGHT, false)?;
                text(
                    &format!("Edit filters ({})", c.modifier_rows),
                    367.,
                    y,
                    98.,
                    26.,
                    13.,
                    GOLD,
                    true,
                )?;
                y += 26.;
            }
            if let Some(stats) = &c.asks.summary {
                let height = c.summary_height();
                fill(3., y, 474., height, 0x211f1a);
                rule(y);
                fill(239., y + 9., 1., height - 18., RULE);
                for (x, label, amount, other, col) in [
                    (
                        18.,
                        "LOWEST ASK".to_string(),
                        &stats.lowest,
                        &stats.other[0],
                        0xabe3bb,
                    ),
                    (
                        258.,
                        format!("MEDIAN OF {}", c.live.offers.len()),
                        &stats.median,
                        &stats.other[1],
                        LIGHT,
                    ),
                ] {
                    text(&label, x, y + 3., 202., 19., 11.5, GOLD, true)?;
                    let dx = if icon(currency(&stats.unit), x + 12., y + 36., 12.) {
                        31.
                    } else {
                        0.
                    };
                    text(amount, x + dx, y + 19., 204. - dx, 31., 21., col, true)?;
                    if !other.is_empty() {
                        text(other, x, y + 47., 211., 20., 13., MUTED, false)?;
                    }
                }
                y += height;
            }
            if !c.live.offers.is_empty() {
                rule(y);
                let converted = c.asks.equivalents.iter().any(Option::is_some);
                if converted {
                    text("ASKS", 17., y, 45., TABLE, 11.5, GOLD, true)?;
                    text(&c.caption(), 64., y, 158., TABLE, 11., MUTED, false)?;
                    text("EQUIVALENT", 225., y, 110., TABLE, 11.5, GOLD, true)?;
                } else {
                    text("SELLER ASKS", 17., y, 100., TABLE, 11.5, GOLD, true)?;
                    text(&c.caption(), 119., y, 200., TABLE, 12.5, MUTED, false)?;
                }
                text("INDEXED  /  UTC", 337., y, 128., TABLE, 11.5, GOLD, true)?;
                y += TABLE;
                for (i, offer) in c.live.offers.iter().enumerate() {
                    if i % 2 == 0 {
                        fill(4., y, 472., ROW, 0x252322);
                    }
                    text(&(i + 1).to_string(), 19., y, 18., ROW, 13., MUTED, false)?;
                    icon(currency(&offer.unit), 54., y + ROW / 2., 10.);
                    text(
                        &format!("{} {}", offer.amount, offer.unit),
                        73.,
                        y,
                        if converted { 148. } else { 246. },
                        ROW,
                        15.,
                        LIGHT,
                        true,
                    )?;
                    if let Some(Some(value)) = c.asks.equivalents.get(i) {
                        text(&format!("≈ {value}"), 225., y, 110., ROW, 13., MUTED, false)?;
                    }
                    text(
                        if offer.indexed.is_empty() {
                            "—"
                        } else {
                            &offer.indexed
                        },
                        338.,
                        y,
                        125.,
                        ROW,
                        14.,
                        0xd1c9bc,
                        false,
                    )?;
                    y += ROW;
                }
            }
            if !c.asks.note.is_empty() {
                rule(y);
                text(
                    &c.asks.note,
                    17.,
                    y,
                    448.,
                    c.rate_height(),
                    13.,
                    MUTED,
                    false,
                )?;
                y += c.rate_height();
            }
            if !c.live.message.is_empty() {
                rule(y);
                let mut msg = c.live.message.clone();
                if let Some(age) = c.live.cached {
                    msg.push_str(&format!(" · Cached {age}s"))
                }
                text(&msg, 17., y, 445., STATUS, 14., 0xffca8c, false)?;
                y += STATUS;
            }
            if let Some(main) = c.market.first() {
                rule(y);
                let h = c.market_height();
                let top = if c.market.len() > 1 { 35. } else { h };
                let mut values = main.split("  ≈  ");
                let price = values.next().unwrap_or_default();
                let estimate = if let Some(total) = price.strip_prefix("Uncorrupted reference  ") {
                    Some(("Uncorrupted ref.", total))
                } else if let Some(total) = price.strip_prefix("Estimate  ") {
                    Some(("Market estimate", total))
                } else {
                    price
                        .split_once(" · ")
                        .filter(|(label, _)| label.ends_with(" each"))
                };
                if let Some((label, total)) = estimate {
                    text(label, 17., y + 2., 140., top, 14., GOLD, false)?;
                    let unit = total.split_whitespace().nth(1).unwrap_or_default();
                    icon(currency(unit), 173., y + top / 2. + 2., 11.);
                    let other = values.next();
                    text(
                        total,
                        191.,
                        y + 2.,
                        if other.is_some() { 144. } else { 274. },
                        top,
                        17.,
                        LIGHT,
                        true,
                    )?;
                    if let Some(first) = other {
                        if let Some(second) = values.next() {
                            text(&format!("≈ {first}"), 342., y, 123., 16., 13., MUTED, false)?;
                            text(
                                &format!("≈ {second}"),
                                342.,
                                y + 16.,
                                123.,
                                16.,
                                13.,
                                MUTED,
                                false,
                            )?;
                        } else {
                            text(
                                &format!("≈ {first}"),
                                342.,
                                y + 2.,
                                123.,
                                top,
                                15.,
                                MUTED,
                                false,
                            )?;
                        }
                    }
                } else {
                    text(main, 17., y, 446., top, 15., LIGHT, false)?;
                }
                if let Some(meta) = c.market.get(1) {
                    text(
                        meta,
                        17.,
                        y + 31.,
                        446.,
                        22.,
                        13.5,
                        if meta.starts_with("STALE") {
                            0xff9678
                        } else {
                            MUTED
                        },
                        false,
                    )?;
                }
                y += h;
            }
            if c.rarity.is_some() {
                fill(3., y, 474., FOOTER - 3., 0x100f10);
                rule(y);
                let mut x = 17.;
                let mut key = |key: &str, hint: &str, w: f32, n: f32| -> Result<()> {
                    fill(x, y + 7., w, 19., 0x3c3225);
                    text(key, x + 5., y + 7., w - 9., 19., 12., 0xf7dca8, false)?;
                    text(hint, x + w + 6., y + 4., n, 24., 13., MUTED, false)?;
                    x += w + n + 16.;
                    Ok(())
                };
                if c.trade {
                    key("Ctrl+F7", "Trade", 51., 36.)?
                }
                if c.broad {
                    key("Ctrl+F6", "Base only", 51., 57.)?
                }
                key("Esc", "Close", 28., 36.)?;
                text(&c.league, x, y + 4., 464. - x, 24., 12., 0xc3b093, false)?;
            }
        }
        for y in [1., bottom - 2.] {
            fill(1., y, 478., 1., 0x997546);
            for x in [1., 455.] {
                fill(x, y, 24., 1., GOLD);
            }
        }
        for x in [1., 478.] {
            fill(x, 1., 1., bottom - 2., 0x997546);
            for y in [1., bottom - 14.] {
                fill(x, y, 1., 13., GOLD);
            }
        }
        Ok(())
    }
}
