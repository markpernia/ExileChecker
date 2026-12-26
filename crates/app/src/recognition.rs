//! Local glyph classification. All coordinates refer to the current frame.
use crate::vision::{Image, Row};
pub(crate) const NAMES: [&str; 33] = include!("names.in");
const FEATURES: &[u8; 33 * 3 * 256] = include_bytes!("runes.bin");

#[derive(Debug, Clone, Copy, Default)]
pub struct Match {
    pub name: Option<&'static str>,
    pub score: f32,
    pub margin: f32,
}

// Compare centered contrast with three reference crops per name. The
// runner-up must be a different rune, not a second crop of the same symbol.
// The generator scales each centered signature to a norm of 460.
fn classify(features: &mut [f32; 256]) -> Match {
    let mean = features.iter().sum::<f32>() / 256.;
    for f in features.iter_mut() {
        *f -= mean;
    }
    let norm = features.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm < 1. {
        return Match::default();
    }
    let mut best = 0.;
    let mut next = 0.;
    let mut winner = None;
    for (name, variants) in NAMES.iter().zip(FEATURES.as_chunks::<768>().0) {
        let score = variants
            .as_chunks::<256>()
            .0
            .iter()
            .map(|template| {
                let dot = features
                    .iter()
                    .zip(template)
                    .map(|(f, t)| f * (*t as f32 - 128.))
                    .sum::<f32>();
                dot / (norm * 460.)
            })
            .fold(0., f32::max);
        if score > best {
            next = best;
            best = score;
            winner = Some(*name);
        } else if score > next {
            next = score;
        }
    }
    let margin = best - next;
    Match {
        name: if best >= 0.48 && margin >= 0.05 {
            winner
        } else {
            None
        },
        score: best,
        margin,
    }
}

// Vote into neighboring bins rather than snapping fine strokes to one cell.
fn vote(hist: &mut [f32; 256], x: f32, y: f32, weight: f32) {
    let u = x.floor() as i32;
    let v = y.floor() as i32;
    for j in v..=v + 1 {
        for k in u..=u + 1 {
            if (0..16).contains(&j) && (0..16).contains(&k) {
                hist[(j * 16 + k) as usize] +=
                    weight * (1. - (x - k as f32).abs()) * (1. - (y - j as f32).abs());
            }
        }
    }
}

fn read(im: &Image<'_>, row: &Row, index: usize) -> Match {
    let pitch = row.width as f32 / 12.;
    let center_x = row.x as f32 + pitch * (index as f32 + 0.46);
    let center_y = row.y as f32 + row.glyph_height() as f32 * 0.49;
    read_center(im, center_x, center_y, pitch)
}

fn read_center(im: &Image<'_>, center_x: f32, center_y: f32, pitch: f32) -> Match {
    let size = (pitch * 0.72).round() as usize;
    let left = (center_x - size as f32 / 2.).round() as usize;
    let top = (center_y - size as f32 / 2.).round() as usize;
    if !(12..=256).contains(&size) || left + size > im.width || top + size > im.height {
        return Match::default();
    }
    let mut values = Vec::with_capacity(size * size);
    let mut histogram = [0usize; 256];
    for y in top..top + size {
        for x in left..left + size {
            let px = im.pixel(x, y);
            let value = (px[1] as usize * 2 + px[2] as usize + px[0] as usize) / 4;
            values.push(value);
            histogram[value] += 1;
        }
    }
    // Estimate parchment brightness locally to compensate for the panel gradient.
    let mut sum = 0;
    let bg = histogram
        .iter()
        .position(|&n| {
            sum += n;
            sum >= size * size * 3 / 4
        })
        .unwrap_or(0);
    if bg < 100 {
        return Match::default();
    }
    let (mut x0, mut y0, mut x1, mut y1) = (size, size, 0, 0);
    let mut ink = 0;
    for (i, &v) in values.iter().enumerate() {
        if v + bg / 3 < bg {
            let (x, y) = (i % size, i / size);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            ink += 1;
        }
    }
    if ink < size * size / 30
        || ink > size * size * 13 / 20
        || x1 < x0 + size / 3
        || y1 < y0 + size / 2
    {
        return Match::default();
    }
    // Recheck borderline cells with a small offset to accommodate fractional UI scaling.
    let mut result = Match::default();
    for (dx, dy) in [(0., 0.), (0., 0.4), (0., -0.4), (0.4, 0.), (-0.4, 0.)] {
        let mut hist = [0.; 256];
        for y in y0..=y1 {
            for x in x0..=x1 {
                let weight = bg.saturating_sub(values[y * size + x] + bg / 10);
                if weight > 0 {
                    vote(
                        &mut hist,
                        dx + ((x - x0) as f32 + 0.5) * 16. / (x1 + 1 - x0) as f32 - 0.5,
                        dy + ((y - y0) as f32 + 0.5) * 16. / (y1 + 1 - y0) as f32 - 0.5,
                        weight as f32,
                    );
                }
            }
        }
        let m = classify(&mut hist);
        if m.score > result.score {
            result = m;
        }
        if result.name.is_some() && result.score > 0.60 && result.margin > 0.10 {
            break;
        }
    }
    result
}

pub fn row(im: &Image<'_>, r: &Row) -> Vec<Match> {
    (0..r.slots).map(|i| read(im, r, i)).collect()
}

// The visible parchment edge can move relative to the icon frames.
// Even one missed glyph can invalidate a reward. Retry shared offsets
// whenever the first pass leaves a gap.
// Never search for an arbitrary best-fitting name in an individual cell.
pub fn aligned_rows(im: &Image<'_>, rows: &[Row]) -> Vec<Vec<Match>> {
    let at = |dx: isize| {
        rows.iter()
            .map(|r| {
                row(
                    im,
                    &Row {
                        x: r.x.saturating_add_signed(dx),
                        ..*r
                    },
                )
            })
            .collect::<Vec<_>>()
    };
    let mut result = best_alignment(rows, at);
    for (r, cells) in rows.iter().zip(&mut result) {
        if cells.iter().all(|m| m.name.is_some()) {
            continue;
        }
        // At fractional scales the glyph band may round up or down. Keep
        // already identified runes fixed and require a complete recipe.
        let agrees = |measured: &Vec<Match>| {
            cells
                .iter()
                .zip(measured)
                .all(|(a, b)| a.name.is_none() || a.name == b.name)
                && crate::planner::has_recipe(measured)
        };
        if let Some(measured) = framed_row(im, r)
            .into_iter()
            .chain([-1, 1].into_iter().map(|dy| {
                row(
                    im,
                    &Row {
                        y: r.y.saturating_add_signed(dy),
                        ..*r
                    },
                )
            }))
            .find(agrees)
        {
            *cells = measured;
        }
    }
    result
}

// Estimate the grid from the dark rules surrounding the glyphs. Measure
// both axes independently, without using any expected reward as a hint.
fn framed_row(im: &Image<'_>, r: &Row) -> Option<Vec<Match>> {
    let pitch = r.width as f32 / 12.;
    let cy = r.y as f32 + r.glyph_height() as f32 * 0.49;
    let rule = |expected: f32, across: f32, vertical: bool| {
        let radius = (pitch * 0.15).round() as isize;
        let center = expected.round() as isize;
        (center - radius..=center + radius)
            .filter(|&v| v >= 0)
            .map(|v| {
                let count = (-7..=7)
                    .filter(|&i| {
                        let u = (across + pitch * i as f32 / 24.).round() as usize;
                        let (x, y) = if vertical {
                            (v as usize, u)
                        } else {
                            (u, v as usize)
                        };
                        x < im.width && y < im.height && im.pixel(x, y)[1] < 138
                    })
                    .count();
                (count, std::cmp::Reverse(v.abs_diff(center)), v)
            })
            .max()
            .filter(|a| a.0 >= 11)
            .map(|a| a.2 as f32)
    };
    let mut centers = Vec::new();
    for i in 0..r.slots {
        let cx = r.x as f32 + pitch * (i as f32 + 0.46);
        let pair = |c, other, vertical| {
            let a = rule(c - pitch * 0.41, other, vertical)?;
            let b = rule(c + pitch * 0.41, other, vertical)?;
            ((0.72..=0.96).contains(&((b - a) / pitch))).then_some((a + b) * 0.5)
        };
        if let Some(x) = pair(cx, cy, true)
            && let Some(y) = pair(cy, x, false)
        {
            centers.push((i, x, y));
        }
    }
    let &(first, x0, _) = centers.first()?;
    let &(last, x1, _) = centers.last()?;
    if first == last {
        return None;
    }
    let spacing = (x1 - x0) / (last - first) as f32;
    if !(0.94..=1.06).contains(&(spacing / pitch)) {
        return None;
    }
    let start = x0 - first as f32 * spacing;
    let y = centers.iter().map(|p| p.2).sum::<f32>() / centers.len() as f32;
    Some(
        (0..r.slots)
            .map(|i| read_center(im, start + spacing * i as f32, y, spacing))
            .collect(),
    )
}

fn best_alignment(rows: &[Row], at: impl Fn(isize) -> Vec<Vec<Match>>) -> Vec<Vec<Match>> {
    let mut best = at(0);
    let quality = |cells: &[Vec<Match>]| {
        let known = cells.iter().flatten().filter(|m| m.name.is_some());
        (
            known.clone().count(),
            known.map(|m| (m.score * 100.) as usize).sum::<usize>(),
        )
    };
    let total = rows.iter().map(|r| r.slots).sum::<usize>();
    let mut best_quality = quality(&best);
    if best_quality.0 < total {
        let offset = (rows[0].width as f64 / 120.).round() as isize;
        for dx in [
            -offset,
            offset,
            1 - offset,
            offset - 1,
            -offset - 1,
            offset + 1,
        ] {
            let alternative = at(dx);
            let q = quality(&alternative);
            if q.0 * 2 > total && q > best_quality {
                best = alternative;
                best_quality = q;
                if q.0 == total {
                    break;
                }
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_when_a_majority_of_glyphs_but_no_rows_are_complete() {
        // Annulment, six level-20 skills, Verisium Pile, support, skill.
        let rows = [6, 5, 5, 5, 5, 5, 5, 3, 3, 3].map(|slots| Row {
            x: 79,
            y: 203,
            width: 643,
            height: 52,
            slots,
        });
        let known = [2, 4, 2, 2, 3, 3, 4, 1, 0, 2];
        let result = best_alignment(&rows, |dx| {
            rows.iter()
                .zip(known)
                .map(|(r, count)| {
                    (0..r.slots)
                        .map(|i| Match {
                            name: (dx == -5 || i < count).then_some("Cyclonic"),
                            ..Match::default()
                        })
                        .collect()
                })
                .collect()
        });
        assert_eq!(
            result.iter().flatten().filter(|m| m.name.is_some()).count(),
            45
        );
        let complete = best_alignment(&rows, |dx| {
            assert_eq!(dx, 0, "complete scans need no retries");
            result.clone()
        });
        assert_eq!(complete.len(), 10);
    }
    #[test]
    fn catalog_is_distinct_and_tolerates_small_perturbations() {
        let mut names = std::collections::HashSet::new();
        for (i, name) in NAMES.iter().enumerate() {
            assert!(names.insert(name));
            for crop in 0..3 {
                let base = (i * 3 + crop) * 256;
                let mut query = std::array::from_fn(|j| {
                    FEATURES[base + j] as f32 * 0.68 + ((j * 37 + i) % 13) as f32
                });
                assert_eq!(classify(&mut query).name, Some(*name));
            }
        }
    }
    #[test]
    fn rejects_empty_ambiguous_and_unrelated_patterns() {
        assert_eq!(classify(&mut [50.; 256]).name, None);
        let mut mixture = std::array::from_fn(|i| FEATURES[i] as f32 + FEATURES[768 + i] as f32);
        assert_eq!(classify(&mut mixture).name, None);
        let mut noise = std::array::from_fn(|i| ((i * 71) % 251) as f32);
        assert_eq!(classify(&mut noise).name, None);
    }
    #[test]
    fn blank_cells_preserve_order() {
        let data = vec![200; 800 * 100 * 4];
        let image = Image {
            data: &data,
            width: 800,
            height: 100,
            pitch: 3200,
        };
        let cells = row(
            &image,
            &Row {
                x: 32,
                y: 20,
                width: 650,
                height: 52,
                slots: 10,
            },
        );
        assert_eq!(cells.len(), 10);
        assert!(cells.iter().all(|m| m.name.is_none()));
    }
}

#[test]
#[ignore = "requires scripts/descriptors.py"]
fn catalog_samples() {
    // Exercise crop, contrast recovery and matching on the original alpha
    // measurements under simulated parchment contrast. Not independent images.
    let mut correct = 0;
    for name in NAMES {
        let alpha = std::fs::read(format!("../../target/runes/{name}.alpha")).unwrap();
        let width = 720;
        let mut data = vec![200; 4 * width * 80];
        for y in 0..56 {
            for x in 0..56 {
                let a = alpha[y * 64 + x] as usize;
                let v = 202 - (a * 175 / 255);
                let idx = 4 * ((y + 10) * width + x + 10);
                data[idx..idx + 3].copy_from_slice(&[(v - 18) as u8, v as u8, (v + 14) as u8]);
            }
        }
        let im = Image {
            data: &data,
            width,
            height: 80,
            pitch: 4 * width,
        };
        let m = read(
            &im,
            &Row {
                x: 6,
                y: 6,
                width: 800,
                height: 64,
                slots: 1,
            },
            0,
        );
        if m.name == Some(name) {
            correct += 1;
        } else {
            println!("{name} => {m:?}");
        }
    }
    assert_eq!(correct, 33);
}
