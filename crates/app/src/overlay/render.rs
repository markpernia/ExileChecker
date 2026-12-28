//! Draw into the existing layered, nonactivating window. All COM objects
//! live on the UI thread, and the DC is borrowed only during WM_PAINT.
use super::Mark;
mod inspector;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::HDC,
        },
    },
    core::{Result, w},
};
fn color(rgb: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (rgb >> 16 & 255) as f32 / 255.,
        g: (rgb >> 8 & 255) as f32 / 255.,
        b: (rgb & 255) as f32 / 255.,
        a: 1.,
    }
}
fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}
thread_local! {
    static FONTS:Option<IDWriteFactory>=unsafe{DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()};
    // Keep the factory on the UI thread, never the temporary paint DC.
    static D2D:Option<ID2D1Factory>=unsafe{D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED,None).ok()};
}
pub(super) fn prepare_fonts() {
    FONTS.with(|_| ());
}
struct Painter {
    target: ID2D1DCRenderTarget,
    fonts: IDWriteFactory,
    ink: ID2D1SolidColorBrush,
}
impl Painter {
    fn icon(&self, name: &str, x: f32, y: f32, r: f32) -> bool {
        super::icons::ICONS.with(|icons| {
            let Some((icon, tier)) = super::icons::resolve(icons, name) else {
                return false;
            };
            let scale = r / icon.width.max(icon.height) as f32;
            let w = icon.width as f32 * scale;
            let h = icon.height as f32 * scale;
            unsafe {
                let Ok(bitmap) = self.target.CreateBitmap(
                    D2D_SIZE_U {
                        width: icon.width,
                        height: icon.height,
                    },
                    Some(icon.pixels.as_ptr().cast()),
                    icon.width * 4,
                    &D2D1_BITMAP_PROPERTIES {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.,
                        dpiY: 96.,
                    },
                ) else {
                    return false;
                };
                self.target.DrawBitmap(
                    &bitmap,
                    Some(&rect(x - w, y - h, x + w, y + h)),
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
            if !tier.is_empty() {
                let unit = r / 16.;
                let right = x + r;
                let bottom = y + r;
                let left = right - if tier == "III" { 16. } else { 12. } * unit;
                self.fill(rect(left, bottom - 12. * unit, right, bottom), 0x160f09);
                let _ = self.text(
                    tier,
                    rect(left + 2. * unit, bottom - 12. * unit, right, bottom),
                    10. * unit,
                    0xffdf96,
                    true,
                );
            }
            true
        })
    }
    fn fill(&self, r: D2D_RECT_F, c: u32) {
        unsafe {
            self.ink.SetColor(&color(c));
            self.target.FillRectangle(&r, &self.ink);
        }
    }
    fn text(&self, s: &str, r: D2D_RECT_F, size: f32, c: u32, heading: bool) -> Result<()> {
        if s.is_empty() || r.right <= r.left {
            return Ok(());
        }
        let chars: Vec<_> = s.encode_utf16().collect();
        unsafe {
            let format = self.fonts.CreateTextFormat(
                if heading {
                    w!("Georgia")
                } else {
                    w!("Segoe UI")
                },
                None,
                if heading {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let width = r.right - r.left;
            let layout = self
                .fonts
                .CreateTextLayout(&chars, &format, width, r.bottom - r.top)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            if metrics.width > width {
                let fit = (size * width / metrics.width * 0.99).max(8.0_f32.min(size));
                layout.SetFontSize(
                    fit,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: chars.len() as u32,
                    },
                )?;
                if fit * metrics.width > size * width {
                    let ellipsis = self.fonts.CreateEllipsisTrimmingSign(&format)?;
                    layout.SetTrimming(
                        &DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            ..Default::default()
                        },
                        &ellipsis,
                    )?;
                }
            }
            self.ink.SetColor(&color(c));
            self.target.DrawTextLayout(
                D2D_POINT_2F {
                    x: r.left,
                    y: r.top,
                },
                &layout,
                &self.ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
        Ok(())
    }
    // Original, resolution-independent currency medallions. The unit is
    // also printed so the distinction never depends on color alone.
    fn orb(&self, x: f32, y: f32, r: f32, div: bool) {
        let disc = |dx: f32, dy: f32, size: f32, c: u32| unsafe {
            self.ink.SetColor(&color(c));
            self.target.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: x + dx * r,
                        y: y + dy * r,
                    },
                    radiusX: r * size,
                    radiusY: r * size,
                },
                &self.ink,
            );
        };
        let (rim, shade, metal, glint) = if div {
            (0xffe6ad, 0x775039, 0xe5ccac, 0xfffcdd)
        } else {
            (0xffcc67, 0x733610, 0xd78b30, 0xffea98)
        };
        disc(0., 0., 1., rim);
        disc(0., 0., 0.88, shade);
        disc(-0.06, -0.09, 0.72, metal);
        disc(0.06, 0.07, 0.58, shade);
        if div {
            for i in -5i32..=5 {
                let width = r * (6 - i.abs()) as f32 * 0.063;
                let top = y + r * i as f32 * 0.11;
                self.fill(rect(x - width, top, x + width, top + 0.12 * r), glint);
            }
        } else {
            for (dx, dy) in [(0., -0.31), (-0.31, 0.22), (0.31, 0.22)] {
                disc(dx, dy, 0.25, metal);
                disc(dx - 0.04, dy - 0.08, 0.15, glint);
            }
        }
        disc(-0.48, -0.53, 0.12, glint);
    }
    fn card(&self, m: &Mark) -> Result<()> {
        if let Some(card) = &m.inspection {
            return self.inspection(card, m.label.right as f32, m.label.bottom as f32);
        }
        let r = m.label;
        let (l, t, b, right) = (r.left as f32, r.top as f32, r.bottom as f32, r.right as f32);
        let h = (m.content_height as f32).min(b - t);
        let step = (h / 52.).clamp(0.65, 3.);
        let accent = m.accent.swap_bytes() >> 8;
        let gold = 0xb08a55;
        self.fill(rect(l, t, right, b), 0x100f10);
        let best = m
            .compact
            .as_ref()
            .is_some_and(|c| c.tier.ends_with("BEST") || c.tier.ends_with("MEJOR"));
        self.fill(
            rect(l + 1., t + 1., right - 1., b - 1.),
            if best { 0x382a18 } else { 0x211c19 },
        );
        for y in (r.top + 2..r.bottom - 2).step_by(3) {
            let tone = if best {
                0x352819
            } else if y % 2 == 0 {
                0x241e1a
            } else {
                0x1e1b19
            };
            self.fill(rect(l + 2., y as f32, right - 2., y as f32 + 1.), tone);
        }
        let edge = step.round().max(1.);
        for y in [t, b - edge] {
            self.fill(
                rect(l, y, right, y + edge),
                if best { 0xebc274 } else { 0x785d3c },
            );
            for x in [l, right - 18. * step] {
                self.fill(rect(x, y, x + 18. * step, y + edge), gold);
            }
        }
        self.fill(rect(l, t, l + edge, b), gold);
        self.fill(rect(right - edge, t, right, b), gold);
        let mid = (t + b) * 0.5;
        // The frame spans the full reward. Keep type and icons centered at
        // the same scale as adjacent single-line cards.
        let (outer_top, outer_bottom) = (t, b);
        let (t, b) = (mid - h * 0.5, mid + h * 0.5);
        if let Some(c) = &m.compact {
            let unit = step.min((right - l) / 440.);
            let font = (17. * unit * m.scale).min(h * 0.37);
            let small = (14. * unit * m.scale).min(h * 0.33);
            let a = l + 12. * unit;
            let left = l + 94. * unit;
            let end = right - 10. * unit;
            let converted = !c.equivalents.is_empty();
            let split = if c.price.is_empty() {
                end
            } else if c.price == "N/A" {
                end - 52. * unit
            } else if converted {
                end - 154. * unit
            } else {
                end - 109. * unit
            };
            self.fill(
                rect(l, outer_top + edge, l + 3. * unit, outer_bottom - edge),
                accent,
            );
            self.fill(
                rect(
                    left - 9. * unit,
                    t + 8. * unit,
                    left - 8. * unit,
                    b - 8. * unit,
                ),
                0x6a5237,
            );
            self.text(
                &c.tier,
                rect(a, t + 2. * unit, left - 12. * unit, mid + unit),
                font,
                accent,
                true,
            )?;
            self.text(
                &c.danger,
                rect(a, mid, left - 12. * unit, b - 2. * unit),
                small,
                if m.warning { 0xff9579 } else { 0xc6b69b },
                false,
            )?;
            let left =
                if c.icons.iter().any(|item| {
                    !item.is_empty() && self.icon(item, left + 15. * unit, mid, 16. * unit)
                }) {
                    left + 35. * unit
                } else {
                    left
                };
            let title = if c.hint.is_empty() {
                rect(left, t, split, b)
            } else {
                rect(left, t + unit, split, mid + 2. * unit)
            };
            self.text(
                &c.reward,
                title,
                font,
                if best { 0xffe5a5 } else { 0xf6e9d1 },
                false,
            )?;
            self.text(
                &c.hint,
                rect(left, mid, split, b - 2. * unit),
                small,
                0xcfc0ac,
                false,
            )?;
            if !c.price.is_empty() {
                let old = c.age == "stale" || c.age == "anterior";
                let y = if c.age.is_empty() {
                    mid
                } else {
                    mid - 10. * unit
                };
                if c.price != "N/A"
                    && !self.icon(
                        if c.price.ends_with("div") {
                            "Divine Orb"
                        } else if c.price.ends_with("chaos") {
                            "Chaos Orb"
                        } else {
                            "Exalted Orb"
                        },
                        split + 16. * unit,
                        y,
                        13. * unit,
                    )
                {
                    self.orb(split + 16. * unit, y, 10. * unit, c.price.ends_with("div"));
                }
                let ink = if old {
                    0xbaafa1
                } else if c.high {
                    0xffce68
                } else {
                    0xf2e5ce
                };
                let price_end = if converted { end - 37. * unit } else { end };
                self.text(
                    &c.price,
                    rect(
                        split + if c.price == "N/A" { 6. } else { 31. } * unit,
                        y - 12. * unit,
                        price_end,
                        y + 12. * unit,
                    ),
                    font,
                    ink,
                    true,
                )?;
                let age_rect = if converted {
                    self.text(
                        &c.equivalents,
                        rect(split + 4. * unit, mid, end, b - 2. * unit),
                        small,
                        0xd8c6a6,
                        false,
                    )?;
                    rect(price_end + 3. * unit, y - 12. * unit, end, y + 12. * unit)
                } else {
                    rect(split + 31. * unit, mid, end, b - 2. * unit)
                };
                self.text(
                    &c.age,
                    age_rect,
                    small,
                    if old { 0xff9975 } else { 0xb9ac96 },
                    false,
                )?;
                if c.high {
                    self.fill(
                        rect(
                            right - 4. * unit,
                            outer_top + edge,
                            right - edge,
                            outer_bottom - edge,
                        ),
                        0xf3bd55,
                    );
                }
            }
            return Ok(());
        }
        let x = l + 12. * step;
        for i in -5i32..=5 {
            let w = (6 - i.abs()) as f32 * step;
            let y = mid + i as f32 * step;
            self.fill(rect(x - w, y, x + w, y + step), accent);
        }
        self.fill(
            rect(x - step, mid - step, x + step, mid + 2. * step),
            0x211c19,
        );
        let left = l + 24. * step;
        let end = right - 10. * step;
        let n = m.lines.len() as f32;
        let line = (h - 4. * step) / n;
        let size = ((line * 0.82).min(17. * step) * m.scale).min(line * 0.86);
        for (i, s) in m.lines.iter().enumerate() {
            let y = t + 2. * step + line * i as f32;
            let mut area = rect(left, y, end, y + line);
            if i == 0 {
                let mut head = s.as_str();
                if let Some((a, d)) = s
                    .rsplit_once("  ·  ")
                    .filter(|(_, d)| d.starts_with("Danger ") || d.starts_with("Peligro "))
                {
                    head = a;
                    let width = ((end - left) * 0.23).min(102. * step);
                    area.right -= width;
                    self.text(
                        d,
                        rect(area.right + 8. * step, y, end, y + line),
                        size * 0.88,
                        if m.warning { 0xff9579 } else { 0xd6bd91 },
                        false,
                    )?;
                }
                if let Some((action, reward)) = head
                    .split_once("  ·  ")
                    .filter(|(a, _)| a.chars().count() < 15)
                {
                    let span = ((action.chars().count() as f32 * 0.76 + 1.) * size)
                        .min((area.right - left) * 0.32);
                    self.text(
                        action,
                        rect(left, y, left + span - 3., y + line),
                        size,
                        accent,
                        true,
                    )?;
                    area.left += span;
                    self.text(reward, area, size, 0xf5e6ca, false)?;
                } else {
                    self.text(head, area, size, accent, true)?;
                }
            } else {
                self.text(s, area, size * 0.94, 0xdecfb8, false)?;
            }
        }
        Ok(())
    }
}
#[cfg(test)]
thread_local! {pub static PAINTED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub(super) fn draw(
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    bounds: &windows_sys::Win32::Foundation::RECT,
    marks: &[Mark],
) -> Result<()> {
    unsafe {
        let factory = D2D
            .with(Clone::clone)
            .ok_or_else(windows::core::Error::from_win32)?;
        let fonts = FONTS
            .with(Clone::clone)
            .ok_or_else(windows::core::Error::from_win32)?;
        let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.,
            dpiY: 96.,
            ..Default::default()
        })?;
        target.BindDC(
            HDC(dc as isize),
            &RECT {
                left: 0,
                top: 0,
                right: bounds.right,
                bottom: bounds.bottom,
            },
        )?;
        let ink = target.CreateSolidColorBrush(&color(0xffffff), None)?;
        let p = Painter { target, fonts, ink };
        p.target.BeginDraw();
        p.target
            .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        p.target.Clear(Some(&color(0x030201)));
        let result = marks.iter().try_for_each(|m| p.card(m));
        p.target.EndDraw(None, None)?;
        #[cfg(test)]
        PAINTED.set(result.is_ok());
        result
    }
}
