//! Runeshape layout detection in window-relative physical pixels.
//! No recognition templates, localized strings, or monitor coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub slots: usize,
}
#[derive(Debug)]
pub struct Panel {
    pub resolved: Vec<Option<&'static str>>,
    pub rows: Vec<Row>,
    pub confidence: u8,
    pub readings: Vec<Vec<crate::recognition::Match>>,
}

pub struct Image<'a> {
    pub data: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
}
impl Image<'_> {
    #[inline]
    pub(super) fn pixel(&self, x: usize, y: usize) -> &[u8] {
        let i = y * self.pitch + x * 4;
        &self.data[i..i + 3]
    }
    #[inline]
    fn paper(&self, x: usize, y: usize) -> bool {
        let p = self.pixel(x, y);
        p[2] >= 158
            && p[1] >= 139
            && p[0] >= 107
            && p[2] >= p[1]
            && (6..=85).contains(&p[2].saturating_sub(p[0]))
    }
    fn dim(&self, x: usize, y: usize) -> bool {
        let p = self.pixel(x, y);
        p[2] >= 139
            && p[1] >= 120
            && p[0] >= 93
            && p[2] >= p[1]
            && (6..=85).contains(&p[2].saturating_sub(p[0]))
    }
    // Locate the top and bottom using broad horizontal samples. Text and
    // individual rune strokes should not split a parchment strip.
    fn candidate(&self, left: usize, right: usize, y: usize) -> Option<Row> {
        let span = right - left;
        // The seam between glyphs and wrapped text is darker than the
        // paper used to seed a row. Trace it with the validation threshold.
        let band = |v: usize| {
            (10..48)
                .filter(|i| self.dim(left + span * i / 50, v))
                .count()
                >= 21
        };
        if !band(y) {
            return None;
        }
        // On long recipes, the bottom rules of the rune boxes and the
        // text divider can both interrupt the band. Bridge only thin seams
        // inside a wrapped row, never the full gap between rewards (~1.6%).
        let extent = |gap: usize| {
            let mut top = y;
            let mut end = y + 1;
            for v in (y.saturating_sub(span / 5)..y).rev() {
                if top - v > gap + 1 {
                    break;
                }
                if band(v) {
                    top = v;
                }
            }
            for v in y + 1..self.height.min(y + span / 5 + 1) {
                if v - end > gap {
                    break;
                }
                if band(v) {
                    end = v + 1;
                }
            }
            (top, end)
        };
        let (mut top, mut end) = extent(0);
        if (end - top) * 10 <= span {
            let (start, bottom) = extent(span / 100);
            if (6 * (bottom - start)..=8 * (bottom - start)).contains(&span) {
                (top, end) = (start, bottom);
            }
        }
        let h = end - top;
        if top == 0 || end == self.height || h < 14 || !(6 * h..=16 * h).contains(&span) {
            return None;
        }
        // Refine the edges by voting down columns through the reward strip.
        let column = |x: usize| (1..10).filter(|i| self.paper(x, top + h * i / 10)).count() >= 4;
        let center = (left + right) / 2;
        let edge = |reverse: bool| {
            let mut last = center;
            for d in 0..span {
                let x = if reverse {
                    center.saturating_sub(d)
                } else {
                    center + d
                };
                if x >= self.width || x == 0 {
                    break;
                }
                if column(x) {
                    last = x;
                }
                if x.abs_diff(last) > h / 6 + 1 {
                    break;
                }
            }
            last
        };
        let x = edge(true);
        let width = edge(false) + 1 - x;

        if !((11 * h..=14 * h).contains(&width) || (6 * h..=7 * h).contains(&width))
            || x == 0
            || x + width >= self.width
        {
            return None;
        }
        self.validate(Row {
            x,
            y: top,
            width,
            height: h,
            slots: 0,
        })
    }
    fn validate(&self, mut row: Row) -> Option<Row> {
        let Row {
            x,
            y: top,
            width,
            height: h,
            ..
        } = row;
        if x + width > self.width || top + h >= self.height || top < 2 {
            return None;
        }
        let coverage = |y| (12..49).filter(|i| self.dim(x + width * i / 50, y)).count();

        if coverage(top + h / 4) < 24
            || coverage(top + 3 * h / 4) < 24
            || coverage(top.saturating_sub(h / 10)) > 16
            || coverage(top + h + h.min(self.height - top - h - 1) / 10) > 18
        {
            return None;
        }
        // Longer recipes wrap their reward text onto a second line.
        // Keep the full strip for spacing, but sample only the top glyph band.
        let h = row.glyph_height();
        let text_top = row.reward_top();
        // Each cell is about 1/12 of the strip. Require an inked glyph and
        // a strong vertical frame near the right side, separate from the text.
        for n in 0..10 {
            let start = x + width * n / 12;
            let unit = width / 12;
            let side = (unit * 77 / 100..=unit * 109 / 100).any(|dx| {
                (2..18)
                    .filter(|i| self.pixel(start + dx, top + h * i / 20)[1] < 146)
                    .count()
                    >= 9
            });
            let ink = (3..17)
                .map(|i| {
                    (3..17)
                        .filter(|j| self.pixel(start + unit * j / 20, top + h * i / 20)[1] < 112)
                        .count()
                })
                .sum::<usize>();
            let bottom = (h * 82 / 100..h).any(|dy| {
                (3..17)
                    .filter(|i| self.pixel(start + unit * i / 20, top + dy)[1] < 124)
                    .count()
                    >= 10
            });
            if !(side || bottom || (n >= 2 && ink >= 13)) || !(5..=145).contains(&ink) {
                break;
            }
            // Reward text can run close to the icon strip. Beyond the first
            // four slots require physical frame evidence, not just ink.
            if n >= 4 && !(side && bottom) {
                break;
            }
            row.slots += 1;
        }
        let text = (3..8)
            .map(|i| {
                (55..98)
                    .filter(|j| self.pixel(x + width * j / 100, text_top + h * i / 10)[1] < 110)
                    .count()
            })
            .sum::<usize>();

        // Wrapping depends on available space and label length, not quantity.

        (row.slots >= 2 && (2..=100).contains(&text)).then_some(row)
    }

    pub fn detect(&self) -> Option<Panel> {
        if self.width < 220
            || self.height < 180
            || self.width > 16384
            || self.height > 16384
            || self.pitch < self.width * 4
            || self.data.len() < self.pitch.checked_mul(self.height)?
        {
            return None;
        }
        let gap = (self.height / 80).max(5);
        let mut rows = Vec::<Row>::new();
        let step = (self.height / 280).max(1);
        for y in (0..self.height).step_by(step) {
            let mut x = 0;
            while x < self.width {
                if !self.paper(x, y) {
                    x += 2;
                    continue;
                }
                let left = x;
                let mut last = x;
                let mut count = 0;
                while x < self.width && x - last <= gap {
                    if self.paper(x, y) {
                        last = x;
                        count += 1;
                    }
                    x += 2;
                }
                let span = last + 1 - left;

                if span < 180 || span < self.height / 4 || span > self.height || count * 3 < span {
                    continue;
                }
                if rows
                    .iter()
                    .any(|r| r.x.abs_diff(left) < span / 14 && y >= r.y && y < r.y + r.height)
                {
                    continue;
                }
                if let Some(row) = self.candidate(left, last + 1, y) {
                    rows.push(row);
                    if rows.len() > 80 {
                        return None;
                    }
                }
            }
        }
        rows.sort_by_key(|r| r.y);
        let initial = group(&rows);
        let mut anchors = initial.as_ref().map_or(rows, |p| p.rows.clone());
        anchors.sort_by_key(|r| r.x);
        let seed = *anchors.get(anchors.len() / 2)?;
        // Recover dim strips in either direction. A single bright strip can
        // anchor an otherwise dim list. Never extrapolate across a gap.
        let mut found = vec![seed];
        for before in [true, false] {
            while found.len() < 32 {
                let edge = if before { found[0] } else { *found.last()? };
                let Some(next) = self.neighbor(edge, before) else {
                    break;
                };
                if before {
                    found.insert(0, next);
                } else {
                    found.push(next);
                }
            }
        }
        if found.len() == 1 && initial.is_none() {
            let readings = crate::recognition::aligned_rows(self, &found);
            if !crate::planner::has_recipe(&readings[0]) {
                return None;
            }
            return Some(Panel {
                resolved: Vec::new(),
                rows: found,
                readings,
                confidence: 100,
            });
        }
        let mut panel = [group(&found), initial]
            .into_iter()
            .flatten()
            .filter(|p| p.confidence >= 84)
            .max_by_key(|p| {
                (
                    p.rows.len(),
                    std::cmp::Reverse(p.rows.iter().map(|r| r.x.abs_diff(seed.x)).sum::<usize>()),
                )
            })?;
        panel.readings = crate::recognition::aligned_rows(self, &panel.rows);
        Some(panel)
    }

    fn neighbor(&self, edge: Row, before: bool) -> Option<Row> {
        let w = edge.width;
        let gap = (w * 16 + 500) / 1000;
        let margin = (w / 80).max(2);
        let band = |v| {
            (10..48)
                .filter(|i| self.dim(edge.x + w * i / 50, v))
                .count()
                >= 21
        };
        // The near boundary is shared by both possible heights. Search
        // outwards from the gap to keep the true top and bottom edges.
        for nominal in [80, 150] {
            let height = (w * nominal + 500) / 1000;
            let y = if before {
                let Some(top) = edge.y.checked_sub(gap + height) else {
                    continue;
                };
                top
            } else {
                edge.y + edge.height + gap
            };
            let end = y + height;
            if y < 2 || end >= self.height {
                continue;
            }
            let Some(top) = (y.saturating_sub(margin)..=y + margin).find(|&v| band(v)) else {
                continue;
            };
            let Some(last) = (end - margin..=(end + margin).min(self.height - 1))
                .rev()
                .find(|&v| band(v))
            else {
                continue;
            };
            let h = last + 1 - top;
            if h.abs_diff(height) > margin || top < 2 || last + 2 >= self.height {
                continue;
            }
            let candidate = Row {
                y: top,
                height: h,
                slots: 0,
                ..edge
            };
            if let Some(row) = self
                .validate(candidate)
                .or_else(|| {
                    self.validate(Row {
                        y: top + 1,
                        ..candidate
                    })
                })
                .or_else(|| {
                    self.validate(Row {
                        y: top - 1,
                        ..candidate
                    })
                })
            {
                return Some(row);
            }
        }
        None
    }
}

impl Row {
    pub fn wrapped(&self) -> bool {
        self.height * 8 > self.width
    }
    pub fn glyph_height(&self) -> usize {
        if self.wrapped() {
            self.width * 80 / 1000
        } else {
            self.height
        }
    }
    pub fn reward_top(&self) -> usize {
        self.y + self.height - self.glyph_height()
    }
    fn pitch(&self) -> usize {
        self.height + (self.width * 16 + 500) / 1000
    }
}

fn group(rows: &[Row]) -> Option<Panel> {
    let mut best = Vec::new();
    for &first in rows {
        let mut run = vec![first];
        for &r in rows {
            let prev = run.last()?;
            let pitch = prev.pitch();
            if r.x.abs_diff(first.x) <= first.width / 45
                && r.width.abs_diff(first.width) <= first.width / 30
                && r.y > prev.y + prev.height
                && (r.y - prev.y).abs_diff(pitch) <= pitch / 8
            {
                run.push(r);
            }
        }
        if run.len() > best.len() {
            best = run;
        }
    }
    if best.len() < 2 {
        return None;
    }
    // Geometric agreement score, not a probability. Penalize jitter in
    // alignment, spacing, and width relative to the expected row pitch.
    let pitch = best[0].width * 96 / 1000;
    let deviation = best
        .windows(2)
        .map(|p| {
            let pitch = p[0].pitch();
            p[0].x.abs_diff(p[1].x)
                + p[0].width.abs_diff(p[1].width) / 2
                + (p[1].y - p[0].y).abs_diff(pitch)
        })
        .sum::<usize>();
    let confidence = 100usize.saturating_sub(deviation * 100 / (pitch * (best.len() - 1))) as u8;
    Some(Panel {
        resolved: Vec::new(),
        rows: best,
        confidence,
        readings: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn synthetic_panel(layout: &[(usize, bool)], dark_seam: bool) -> Panel {
        synthetic_panel_with_slots(layout, dark_seam, 6)
    }
    fn synthetic_panel_with_slots(
        layout: &[(usize, bool)],
        dark_seam: bool,
        slots: usize,
    ) -> Panel {
        let mut data = vec![0; 800 * 800 * 4];
        let mut paint = |x: usize, y: usize, w: usize, h: usize, color: [u8; 4]| {
            for v in y..y + h {
                for u in x..x + w {
                    let at = (v * 800 + u) * 4;
                    data[at..at + 4].copy_from_slice(&color);
                }
            }
        };
        for &(y, wrapped) in layout {
            let h = if wrapped { 98 } else { 52 };
            let paper = if wrapped && !dark_seam {
                [111, 134, 152, 255]
            } else {
                [160, 185, 210, 255]
            };
            paint(68, y, 654, h, paper);
            if dark_seam && wrapped {
                paint(68, y + 51, 654, 3, [65, 75, 92, 255]);
            }
            for slot in 0..if wrapped { slots } else { 4 } {
                let x = 68 + slot * 654 / 12;
                paint(x + 13, y + 15, 13, 16, [0; 4]);
                paint(x + 47, y + 2, 3, 48, [0; 4]);
                paint(x + 4, y + 46, 46, 3, [0; 4]);
            }
            for x in (480..712).step_by(13) {
                paint(x, y + h - 30, 5, 14, [0; 4]);
            }
        }
        Image {
            width: 800,
            height: 800,
            pitch: 3200,
            data: &data,
        }
        .detect()
        .unwrap()
    }
    #[test]
    fn two_wrapped_rewards_without_single_line_anchor() {
        let panel = synthetic_panel_with_slots(&[(203, true), (311, true)], true, 8);
        assert_eq!(panel.rows.len(), 2);
        for (row, y) in panel.rows.iter().zip([203, 311]) {
            assert_eq!(
                (row.y, row.height, row.glyph_height(), row.slots),
                (y, 98, 52, 8)
            );
        }
    }
    #[test]
    fn wrapped_rewards_above_single_line_rows() {
        let panel = synthetic_panel(
            &[
                (203, true),
                (311, true),
                (419, true),
                (527, false),
                (590, false),
                (653, false),
            ],
            false,
        );
        assert_eq!(
            panel
                .rows
                .iter()
                .map(|r| (r.y, r.slots))
                .collect::<Vec<_>>(),
            [(203, 6), (311, 6), (419, 6), (527, 4), (590, 4), (653, 4)]
        );
        assert!(panel.rows.iter().all(|r| r.glyph_height() == 52));
        assert_eq!(
            panel.rows.iter().map(|r| r.height).collect::<Vec<_>>(),
            [98, 98, 98, 52, 52, 52]
        );
    }
    #[test]
    fn fading_first_reward_does_not_invent_a_row() {
        let mut data = vec![0; 800 * 800 * 4];
        let edge = Row {
            x: 78,
            y: 266,
            width: 645,
            height: 52,
            slots: 5,
        };
        for y in 203..255 {
            for x in 78..723 {
                let i = 4 * (y * 800 + x);
                data[i..i + 4].copy_from_slice(&[111, 134, 152, 255]);
            }
        }
        let im = Image {
            data: &data,
            width: 800,
            height: 800,
            pitch: 3200,
        };
        assert!(im.neighbor(edge, true).is_none());
    }
    #[test]
    fn every_four_row_order_preserves_gaps_and_height() {
        for mask in 0..16 {
            let mut y = 101;
            let layout: Vec<_> = (0..4)
                .map(|i| {
                    let wrapped = mask & (1 << i) != 0;
                    let top = y;
                    y += if wrapped { 108 } else { 63 };
                    (top, wrapped)
                })
                .collect();
            let panel = synthetic_panel(&layout, mask == 15);
            assert_eq!(panel.rows.len(), 4, "{mask:04b}");
            for (row, (top, wrapped)) in panel.rows.iter().zip(layout) {
                assert_eq!(row.y, top);
                assert_eq!(row.height, if wrapped { 98 } else { 52 });
                assert_eq!(row.glyph_height(), 52);
                assert_eq!(row.slots, if wrapped { 6 } else { 4 });
            }
        }
    }
    #[test]
    fn rejects_noise_and_short_buffers() {
        for data in [&[][..], &[198u8; 320 * 200 * 4][..]] {
            assert!(
                Image {
                    width: 320,
                    height: 200,
                    pitch: 1280,
                    data
                }
                .detect()
                .is_none()
            );
        }
        let row = Row {
            x: 20,
            y: 80,
            width: 650,
            height: 52,
            slots: 3,
        };
        assert!(group(&[row]).is_none());
        assert!(
            group(&[
                row,
                Row {
                    x: 45,
                    y: 143,
                    ..row
                }
            ])
            .is_none()
        );
        assert!(group(&[row, Row { y: 200, ..row }]).is_none());
        assert!(group(&[row, Row { y: 143, ..row }]).unwrap().confidence >= 84);
    }
    #[test]
    #[ignore = "requires scripts/fixtures.ps1"]
    fn screenshots_windowed_1080p() {
        for (name, expected) in [
            ("rune-assistant", 6),
            ("seller-prices", 0),
            ("modifier-filters", 0),
        ] {
            let bytes = std::fs::read(format!("../../target/fixtures/{name}.png.bgra")).unwrap();
            let width = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
            let height = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
            let pitch = width * 4;
            for (x, y, w, h) in [(0, 0, width, height), (2, 30, 1920, 1080)] {
                let im = Image {
                    data: &bytes[8 + y * pitch + x * 4..],
                    width: w,
                    height: h,
                    pitch,
                };
                let panel = im.detect();
                assert_eq!(panel.as_ref().map_or(0, |p| p.rows.len()), expected);
                if let Some(p) = panel {
                    assert_eq!(
                        p.rows.iter().map(|r| r.slots).collect::<Vec<_>>(),
                        [3, 3, 3, 2, 2, 2]
                    );
                    let names = p
                        .readings
                        .iter()
                        .flatten()
                        .map(|m| m.name.unwrap_or("?"))
                        .collect::<Vec<_>>();
                    assert_eq!(
                        names,
                        [
                            "Prismatic",
                            "Celestial",
                            "Bond",
                            "Prismatic",
                            "Toxic",
                            "Tidal",
                            "Prismatic",
                            "Arcane",
                            "Cyclonic",
                            "Prismatic",
                            "Celestial",
                            "Prismatic",
                            "Moon",
                            "Prismatic",
                            "Tidal"
                        ]
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "requires scripts/fixtures.ps1"]
    fn screenshots() {
        for (name, n) in [
            ("rune-overlay.jpeg", 7),
            ("overlay.jpeg", 11),
            ("window.png", 0),
            ("rune-planner.png", 0),
        ] {
            let bytes = std::fs::read(format!("../../target/fixtures/{name}.bgra")).unwrap();
            let width = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
            let height = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
            let mut failed = 0;
            for (w, h) in [
                (width, height),
                (1280, 720),
                (1920, 1080),
                (2560, 1440),
                (3440, 1440),
                (3840, 2160),
            ] {
                let scale = (h as f64 / height as f64).min(w as f64 / width as f64);
                let offset = (w - (width as f64 * scale) as usize) / 2;
                let pitch = w * 4 + 32;
                let mut data = vec![0; pitch * h];
                for y in 0..(height as f64 * scale) as usize {
                    for x in 0..(width as f64 * scale) as usize {
                        let src = 8 + 4
                            * ((y as f64 / scale) as usize * width + (x as f64 / scale) as usize);
                        let dst = y * pitch + 4 * (offset + x);
                        data[dst..dst + 4].copy_from_slice(&bytes[src..src + 4]);
                    }
                }
                let im = Image {
                    data: &data,
                    width: w,
                    height: h,
                    pitch,
                };
                let t = std::time::Instant::now();
                let panel = im.detect();
                let labels = include_str!("labels.txt")
                    .lines()
                    .skip(if n == 7 { 0 } else { 7 });
                let mut correct = 0;
                let mut unknown = 0;
                if let Some(panel) = &panel {
                    if w == width {
                        // Clip the following recipe mid-glyph and verify
                        // that a lone complete row survives independently.
                        let first = panel.rows[0];
                        let mut clipped = data.clone();
                        clipped[(panel.rows[1].y + first.height / 2) * pitch..].fill(0);
                        let single = Image {
                            data: &clipped,
                            ..im
                        }
                        .detect()
                        .unwrap();
                        assert_eq!(single.rows.len(), 1);
                        let advice =
                            crate::planner::analyze(&single.readings[0], &Default::default())
                                .unwrap();
                        assert!(
                            advice.includes(
                                include_str!("rewards.txt")
                                    .lines()
                                    .nth(if n == 7 { 0 } else { 7 })
                                    .unwrap()
                            )
                        );
                        for offset in [-6isize, 6] {
                            let mut shifted = panel.rows.clone();
                            for r in &mut shifted {
                                r.x = r.x.saturating_add_signed(offset);
                            }
                            let recovered = crate::recognition::aligned_rows(&im, &shifted);
                            let names: Vec<_> =
                                recovered.iter().flatten().map(|m| m.name).collect();
                            let expected: Vec<_> =
                                panel.readings.iter().flatten().map(|m| m.name).collect();
                            assert_eq!(names, expected, "{name} offset {offset}");
                        }
                    }
                    assert_eq!(panel.readings.len(), n);
                    let rewards =
                        include_str!("rewards.txt")
                            .lines()
                            .skip(if n == 7 { 0 } else { 7 });
                    for ((matches, line), reward) in panel.readings.iter().zip(labels).zip(rewards)
                    {
                        let advice = crate::planner::analyze(matches, &crate::planner::defaults());
                        if matches.iter().any(|m| m.name.is_none()) {
                            assert!(advice.is_none());
                        } else {
                            assert!(advice.unwrap().includes(reward), "Missing {reward}");
                        }
                        assert_eq!(matches.len(), line.split_whitespace().count());
                        for (m, name) in matches.iter().zip(line.split_whitespace()) {
                            match m.name {
                                Some(label) => {
                                    assert_eq!(label, name, "{w} {m:?}");
                                    correct += 1;
                                }
                                None => unknown += 1,
                            }
                        }
                    }
                    println!("{w} {correct} correct {unknown} unknown");
                    assert_eq!(unknown, 0);
                }
                let rows = panel.map(|p| p.rows).unwrap_or_default();
                let expected = match n {
                    7 => vec![4, 4, 4, 4, 2, 2, 2],
                    11 => vec![4, 4, 4, 4, 4, 4, 3, 3, 3, 3, 3],
                    _ => vec![],
                };
                println!(
                    "{name} {w} {h} {:?} {:?}",
                    t.elapsed(),
                    rows.iter().map(|r| (r.x, r.y, r.slots)).collect::<Vec<_>>()
                );
                if rows.len() != n
                    || rows.iter().enumerate().any(|(i, r)| {
                        let y = if n == 7 { 201 } else { 144 } + 63 * i;
                        (r.y as f64 - y as f64 * scale).abs() > 4.0
                            || r.slots != expected[i]
                            || r.x.abs_diff(offset + (68.0 * scale) as usize)
                                > (8.0 * scale) as usize
                    })
                {
                    failed += 1;
                }
            }
            assert_eq!(failed, 0);
        }
    }
}
