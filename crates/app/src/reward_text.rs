//! Local Windows OCR for reward labels shared by multiple recipes.
use crate::{
    planner::{self, Recipe},
    vision::{Image, Panel},
};
use std::cell::OnceCell;
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    core::{HSTRING, Result},
};

const WIDTH: usize = 896;
const BAND: usize = 88;
pub struct Batch {
    pixels: Vec<u8>,
    indices: Vec<usize>,
}

impl Batch {
    pub fn prepare(image: &Image<'_>, panel: &Panel) -> Option<Self> {
        let indices: Vec<_> = panel
            .readings
            .iter()
            .enumerate()
            .filter(|(_, r)| planner::candidates(r).nth(1).is_some())
            .map(|(i, _)| i)
            .collect();
        if indices.is_empty() || indices.len() > 32 {
            return None;
        }
        let mut pixels = vec![255; WIDTH * BAND * indices.len()];
        for (i, &index) in indices.iter().enumerate() {
            let r = &panel.rows[index];
            let left = if r.wrapped() {
                r.x + r.width / 10
            } else {
                r.x + r.width * r.slots / 12 + 2
            };
            let right = r.x + r.width - r.width / 100;
            let h = r.glyph_height();
            let top = r.reward_top();
            let scale = (64. / h as f32).min((WIDTH - 32) as f32 / (right - left) as f32);
            let w = ((right - left) as f32 * scale) as usize;
            let height = (h as f32 * scale) as usize;
            for y in 0..height {
                let src_y = top + (y as f32 / scale) as usize;
                let row = (i * BAND + (BAND - height) / 2 + y) * WIDTH + WIDTH - 16 - w;
                for x in 0..w {
                    let g = image.pixel(left + (x as f32 / scale) as usize, src_y)[1];
                    pixels[row + x] = g.saturating_sub(65).saturating_mul(3);
                }
            }
        }
        Some(Self { pixels, indices })
    }
}

#[derive(Default)]
pub struct Reader(OnceCell<Option<OcrEngine>>);
impl Reader {
    pub fn resolve(&self, batch: Batch, panel: &mut Panel) {
        let Some(engine) = self.0.get_or_init(|| {
            Language::CreateLanguage(&HSTRING::from("en-US"))
                .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang))
                .ok()
        }) else {
            return;
        };
        let Ok(labels) = batch.read(engine) else {
            return;
        };
        panel.resolved.resize(panel.rows.len(), None);
        for (i, text) in batch.indices.into_iter().zip(labels) {
            panel.resolved[i] = identify(&text, planner::candidates(&panel.readings[i]));
        }
    }
}

impl Batch {
    fn read(&self, engine: &OcrEngine) -> Result<Vec<String>> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(&self.pixels)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Gray8,
            WIDTH as i32,
            (BAND * self.indices.len()) as i32,
        )?;
        let result = engine.RecognizeAsync(&bitmap)?.get()?;
        let mut labels = vec![String::new(); self.indices.len()];
        for line in result.Lines()? {
            for word in line.Words()? {
                let rect = word.BoundingRect()?;
                let index = ((rect.Y + rect.Height * 0.5) as usize) / BAND;
                if let Some(label) = labels.get_mut(index) {
                    label.push(' ');
                    label.push_str(&word.Text()?.to_string());
                }
            }
        }
        Ok(labels)
    }
}

fn normalized(s: &str) -> String {
    s.replace('×', "x")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub(crate) fn identify(
    text: &str,
    candidates: impl Iterator<Item = &'static Recipe>,
) -> Option<&'static str> {
    let text = normalized(text);
    let mut matched = candidates.filter(|r| {
        let name = normalized(r.reward);
        text == format!("{}x{name}", r.qty)
            || (r.qty == 1
                && (text == name || text == format!("lx{name}") || text == format!("ix{name}")))
    });
    let result = matched.next()?;
    matched.next().is_none().then_some(result.label.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local English Windows OCR"]
    fn adjacent_ward_and_mind_labels() {
        use std::ptr::null_mut;
        use windows_sys::Win32::Graphics::Gdi::*;
        let _gpu = crate::capture::Graphics::new().unwrap();
        // Draw two independent text bands like the live English reward list.
        // The middle row has a different recipe and must be skipped.
        let (width, height) = (800, 240);
        let pixels = unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            assert!(!bmp.is_null() && !bits.is_null());
            let old = SelectObject(dc, bmp);
            PatBlt(dc, 0, 0, width, height, WHITENESS);
            let font = CreateFontW(
                -24,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                windows_sys::core::w!("Georgia"),
            );
            let previous = SelectObject(dc, font);
            for (i, s) in ["1x Ward Rune", "1x Divine Orb", "1x Mind Rune"]
                .iter()
                .enumerate()
            {
                let text: Vec<_> = s.encode_utf16().collect();
                TextOutW(
                    dc,
                    540,
                    32 + i as i32 * 63,
                    text.as_ptr(),
                    text.len() as i32,
                );
            }
            GdiFlush();
            let bytes =
                std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize)
                    .to_vec();
            SelectObject(dc, previous);
            DeleteObject(font);
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            bytes
        };
        let im = Image {
            data: &pixels,
            width: 800,
            height: 240,
            pitch: 3200,
        };
        let mut panel = Panel {
            rows: (0..3)
                .map(|i| crate::vision::Row {
                    x: 78,
                    y: 20 + i * 63,
                    width: 645,
                    height: 52,
                    slots: 2,
                })
                .collect(),
            readings: vec![
                ["Volcanic", "Fire"]
                    .map(|name| crate::recognition::Match {
                        name: Some(name),
                        ..Default::default()
                    })
                    .to_vec();
                3
            ],
            resolved: vec![],
            confidence: 100,
        };
        panel.readings[1].clear();
        let batch = Batch::prepare(&im, &panel).unwrap();
        assert_eq!(batch.indices, [0, 2]);
        Reader::default().resolve(batch, &mut panel);
        assert_eq!(panel.resolved, [Some("Ward Rune"), None, Some("Mind Rune")]);
    }
    #[test]
    fn similar_or_incomplete_text_stays_unresolved() {
        let cells = ["Volcanic", "Fire"].map(|name| crate::recognition::Match {
            name: Some(name),
            ..Default::default()
        });
        for text in [
            "",
            "Rune",
            "Ward",
            "1x Ward Rune Mind Rune",
            "Lesser Ward Rune",
            "2× Ward Rune",
            "1x M1nd Rune",
            "Unique Wand",
        ] {
            assert_eq!(identify(text, planner::candidates(&cells)), None);
        }
        for (text, label) in [("1× Ward Rune", "Ward Rune"), ("IX Mind Rune", "Mind Rune")] {
            assert_eq!(identify(text, planner::candidates(&cells)), Some(label));
        }
    }
    #[test]
    #[ignore = "requires local Windows OCR and game fixtures"]
    fn read_fixture_rewards() {
        let _gpu = crate::capture::Graphics::new().unwrap();
        let bytes = std::fs::read("../../target/fixtures/overlay.jpeg.bgra").unwrap();
        let im = Image {
            data: &bytes[8..],
            width: 1664,
            height: 1179,
            pitch: 1664 * 4,
        };
        let mut panel = im.detect().unwrap();
        let batch = Batch::prepare(&im, &panel).unwrap();
        Reader::default().resolve(batch, &mut panel);
        assert_eq!(panel.resolved[2], Some("Warding Rune of Annihilation"));
        assert_eq!(panel.resolved[3], Some("Warding Rune of Heart"));
        assert_eq!(panel.resolved[6], Some("Thaumaturgic Flux (Level 18)"));
    }
}
