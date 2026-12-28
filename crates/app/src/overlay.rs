use std::{
    io,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};

use crate::settings::Display;
mod icons;
mod inspection;
mod render;
pub use inspection::Inspection;
// Exercise the two text styles once during the opening delay. The DC is
// memory-only and never reads the screen or becomes a visible window.
pub fn prepare_fonts() {
    thread_local! {static READY:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
    if READY.replace(true) {
        return;
    }
    render::prepare_fonts();
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return;
        }
        let bmp = CreateBitmap(160, 48, 1, 32, null());
        if !bmp.is_null() {
            let old = SelectObject(dc, bmp);
            if !old.is_null() {
                let label = RECT {
                    left: 0,
                    top: 0,
                    right: 160,
                    bottom: 48,
                };
                let mark = Mark {
                    inspection: None,
                    label,
                    content_height: 48,
                    scale: 1.,
                    accent: 0xb5dcfa,
                    warning: false,
                    compact: None,
                    lines: vec!["ExileChecker".into(), "Danger 1/5".into()],
                };
                let _ = render::draw(dc, &label, &[mark]);
                SelectObject(dc, old);
            }
            DeleteObject(bmp);
        }
        DeleteDC(dc);
    }
}
#[cfg(test)]
pub fn direct_painted() -> bool {
    render::PAINTED.get()
}
#[cfg(test)]
pub fn reset_paint_flag() {
    assert!(direct_painted());
    render::PAINTED.set(false);
}
pub struct Overlay {
    pub hwnd: HWND,
    pub prices: crate::market::View,
    display: Display,
    inspector_origin: std::cell::Cell<Option<[u16; 2]>>,
    pub pinned: bool,
}
use crate::{
    planner::{self, Action, Preferences},
    vision::Panel,
};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
const CLEAR: u32 = 0x010203;
struct Mark {
    inspection: Option<Box<Inspection>>,
    content_height: i32,
    compact: Option<Compact>,
    scale: f32,
    warning: bool,
    label: RECT,
    lines: Vec<String>,
    accent: u32,
}
struct Compact {
    icons: [&'static str; 2],
    tier: String,
    reward: String,
    hint: String,
    price: String,
    equivalents: String,
    age: String,
    danger: String,
    high: bool,
}
impl Compact {
    fn new(p: &planner::Pick, ui: Display, pinned: bool) -> Self {
        let tr = |s: &str| {
            if ui.language == 1 {
                translate(s)
            } else {
                s.to_owned()
            }
        };
        Self {
            icons: p.icons,
            tier: format!("{}{}", if pinned { "◆ " } else { "" }, tr(p.tier)),
            reward: tr(&p.reward),
            hint: tr(&p.hint),
            price: p.price.clone(),
            equivalents: p.equivalents.clone(),
            age: tr(&p.age),
            high: p.high,
            danger: if ui.danger == 3 {
                String::new()
            } else {
                tr(&format!("Danger {}/{}", p.danger, p.maximum))
            },
        }
    }
    fn lines(&self) -> Vec<String> {
        let mut lines = [
            [&self.tier, &self.reward, &self.price],
            [&self.danger, &self.hint, &self.age],
        ]
        .map(|row| {
            row.into_iter()
                .filter(|s| !s.is_empty())
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("  ·  ")
        });
        if !self.equivalents.is_empty() {
            lines[0].push_str("  ");
            lines[0].push_str(&self.equivalents);
        }
        lines.to_vec()
    }
    fn accent(&self) -> u32 {
        match self.tier.trim_start_matches("◆ ") {
            "BEST" | "MEJOR" => 0x79d6ff,
            "TAKE" | "TOMAR" => 0xa3df9e,
            "SKIP" | "OMITIR" => 0xaaa6a5,
            _ => 0xc7c0ba,
        }
    }
}
thread_local! {static MARKS:std::cell::RefCell<Vec<Mark>>=const{std::cell::RefCell::new(Vec::new())};}

#[cfg(test)]
pub fn displayed_labels() -> Vec<String> {
    MARKS.with_borrow(|marks| marks.iter().map(|m| m.lines.join(" ")).collect())
}

#[cfg(test)]
pub fn card_bounds() -> Vec<(i32, i32)> {
    MARKS.with_borrow(|marks| {
        marks
            .iter()
            .map(|m| (m.label.top, m.label.bottom))
            .collect()
    })
}

// Prefer free space outside the list. Narrow windows use the reward column.
#[cfg(test)]
fn placement(x: i32, strip: i32, frame: i32) -> (i32, i32, i32) {
    place(x, strip, frame, Display::default())
}
fn place(x: i32, strip: i32, frame: i32, ui: Display) -> (i32, i32, i32) {
    let gap = strip / 28;
    let room = (strip * 4 / 5 * ui.percent() / 100)
        .min((frame - x - strip - gap).max(x - gap).max(strip * 3 / 5));
    if (ui.position == 2 || (ui.position == 0 && x > frame - x - strip)) && x >= gap + room {
        (x - gap - room, gap + room, strip + gap + room)
    } else if frame - x - strip >= gap + room {
        (x, 0, strip + gap + room)
    } else if x >= gap + room {
        (x - gap - room, gap + room, strip + gap + room)
    } else {
        (x, 0, strip)
    }
}

fn label(
    matches: &[crate::recognition::Match],
    prefs: &Preferences,
    prices: &crate::market::View,
    resolved: Option<&str>,
) -> (Vec<String>, u32) {
    if !prefs.names_only
        && let Some(a) = planner::evaluate_at(
            matches,
            &prefs.targets,
            prices,
            crate::market::now(),
            resolved,
        )
    {
        let color = match a.action {
            Action::Keep => 0x9be5ad,
            Action::Chase => 0x8ddafd,
            Action::Propagate => 0xf2d595,
            Action::Skip => 0xb3ada9,
            Action::Review => 0x91bcff,
        };
        return (a.lines(), color);
    }
    let unknown = matches.iter().any(|m| m.name.is_none());
    let per_line = if matches.len() > 4 {
        matches.len().div_ceil(2)
    } else {
        4
    };
    let mut lines: Vec<String> = matches
        .chunks(per_line)
        .map(|part| {
            part.iter()
                .map(|m| m.name.unwrap_or("Unknown"))
                .collect::<Vec<_>>()
                .join("  ·  ")
        })
        .collect();
    if unknown && !prefs.names_only {
        lines.insert(0, "Uncertain rune  ·  Scan again".to_owned());
    }
    (lines, if unknown { 0x86c1ff } else { 0xc3e6fa })
}

unsafe fn draw_label(dc: HDC, brush: HBRUSH, mark: &Mark) {
    let mut r = mark.label;
    let h = mark.content_height.min(r.bottom - r.top);
    let line_height = h / mark.lines.len() as i32;
    unsafe {
        SetDCBrushColor(dc, 0x15141b);
        FillRect(dc, &r, brush);
        SetDCBrushColor(dc, mark.accent);
        FrameRect(dc, &r, brush);
        r.top += (r.bottom - r.top - h) / 2;
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, mark.accent);
        r.left += h / 5;
        r.right -= h / 5;
        for (i, line) in mark.lines.iter().enumerate() {
            if i > 0 {
                SetTextColor(dc, 0xd8dfe9);
            }
            let text: Vec<u16> = line.encode_utf16().collect();
            let mut size = (line_height * 4 / 5).min(h * 2 / 5).max(10);
            loop {
                let font = CreateFontW(-size, 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI"));
                let prev = SelectObject(dc, font);
                let mut measured = SIZE::default();
                GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut measured);
                let fits = measured.cx <= r.right - r.left || size <= 10;
                if fits {
                    r.bottom = r.top + line_height;
                    DrawTextW(
                        dc,
                        text.as_ptr(),
                        text.len() as i32,
                        &mut r,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }
                SelectObject(dc, prev);
                DeleteObject(font);
                if fits {
                    break;
                }
                size = (size * (r.right - r.left) / measured.cx)
                    .min(size - 1)
                    .max(10);
            }
            r.top += line_height;
        }
    }
}

unsafe fn outlines(dc: HDC, rect: &RECT, brush: HBRUSH) -> bool {
    MARKS.with_borrow(|marks| {
        if marks.is_empty() {
            return false;
        }
        unsafe {
            if render::draw(dc, rect, marks).is_ok() {
                return true;
            }
            SetDCBrushColor(dc, CLEAR);
            FillRect(dc, rect, brush);
            for mark in marks {
                draw_label(dc, brush, mark);
            }
        }
        true
    })
}

fn layout(origin: POINT, width: i32, height: i32, dpi: u32) -> (i32, i32, i32, i32) {
    let scale = |v: i32| v * dpi.clamp(96, 480) as i32 / 96;
    let w = scale(316).min(width);
    let h = scale(48).min(height);
    (
        origin.x + (width - w) / 2,
        // Keep the banner above the bottom HUD and inside short windows.
        origin.y + (height - h - (height / 10).max(scale(16))).max(0),
        w,
        h,
    )
}

fn header_at(hwnd: HWND, mut p: POINT) -> bool {
    if unsafe { ScreenToClient(hwnd, &mut p) } == 0 {
        return false;
    }
    MARKS.with_borrow(|marks| {
        marks.first().is_some_and(|m| {
            m.inspection.as_ref().is_some_and(|c| c.rarity.is_some())
                && (0..m.label.right).contains(&p.x)
                && p.y >= 0
                && (p.y as f32 * inspection::WIDTH) < inspection::HEADER * m.label.right as f32
        })
    })
}

fn button_at(hwnd: HWND, mut p: POINT) -> Option<crate::input::Action> {
    if unsafe { ScreenToClient(hwnd, &mut p) } == 0 {
        return None;
    }
    MARKS.with_borrow(|marks| {
        let m = marks.first()?;
        let card = m.inspection.as_ref()?;
        let k = inspection::WIDTH / m.label.right.max(1) as f32;
        card.button(p.x as f32 * k, p.y as f32 * k)
    })
}
unsafe extern "system" fn paint(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: Each GDI object is restored before deletion; drawing is scoped
    // to the paint transaction supplied by Windows.
    unsafe {
        match msg {
            WM_SETCURSOR => {
                let mut p = POINT::default();
                if GetCursorPos(&mut p) != 0 && header_at(hwnd, p) {
                    SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                    return 1;
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_NCHITTEST => MARKS.with_borrow(|marks| {
                let point = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                if marks
                    .first()
                    .and_then(|m| m.inspection.as_ref())
                    .is_some_and(|card| card.editor.is_some())
                    || header_at(hwnd, point)
                    || button_at(hwnd, point).is_some()
                {
                    HTCLIENT as isize
                } else {
                    HTTRANSPARENT as isize
                }
            }),
            WM_ERASEBKGND => 1,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut rect = RECT::default();
                GetClientRect(hwnd, &mut rect);
                let brush = GetStockObject(DC_BRUSH) as HBRUSH;
                outlines(dc, &rect, brush);
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

impl Overlay {
    pub fn header(&self, p: POINT) -> bool {
        self.visible() && header_at(self.hwnd, p)
    }

    pub fn drag_to(&self, game: HWND, mut p: POINT, grab: POINT) -> Option<[u16; 2]> {
        let mut game_rect = RECT::default();
        let mut card = RECT::default();
        let mut origin = POINT::default();
        // Both rectangles are client pixels. Convert to desktop coordinates
        // only for SetWindowPos so a monitor left of the primary works too.
        unsafe {
            if !self.visible()
                || GetClientRect(game, &mut game_rect) == 0
                || GetClientRect(self.hwnd, &mut card) == 0
                || ClientToScreen(game, &mut origin) == 0
                || ScreenToClient(game, &mut p) == 0
                || game_rect.right < card.right
                || game_rect.bottom < card.bottom
            {
                return None;
            }
            let client = [game_rect.right, game_rect.bottom];
            let size = [card.right, card.bottom];
            let pos = inspection::anchor([p.x - grab.x, p.y - grab.y], client, size);
            if self.inspector_origin.get() != Some(pos) {
                let [x, y] = inspection::placement(Some(pos), client, size);
                if SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    origin.x + x,
                    origin.y + y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                ) == 0
                {
                    return None;
                }
                self.inspector_origin.set(Some(pos));
            }
            Some(pos)
        }
    }
    pub fn button(&self, p: POINT) -> Option<crate::input::Action> {
        if !self.visible() {
            return None;
        }
        button_at(self.hwnd, p)
    }
    fn interactive(&self, enabled: bool) {
        unsafe {
            let style = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            let next = if enabled {
                style & !WS_EX_TRANSPARENT
            } else {
                style | WS_EX_TRANSPARENT
            };
            if style != next {
                SetWindowLongW(self.hwnd, GWL_EXSTYLE, next as i32);
            }
        }
    }
    pub fn pointer(&self, lp: isize) -> Option<(f32, f32)> {
        let mut r = RECT::default();
        if unsafe { GetClientRect(self.hwnd, &mut r) } == 0 || r.right <= 0 {
            return None;
        }
        let k = inspection::WIDTH / r.right as f32;
        Some((lp as i16 as f32 * k, (lp >> 16) as i16 as f32 * k))
    }
    pub fn configure(&mut self, ui: Display) {
        self.inspector_origin.set(ui.inspector_origin);
        if self.display != ui {
            unsafe {
                SetLayeredWindowAttributes(self.hwnd, CLEAR, ui.alpha(), LWA_ALPHA | LWA_COLORKEY);
            }
            self.display = ui;
        }
    }
    pub fn new() -> io::Result<Self> {
        icons::init();
        // SAFETY: One class and one overlay per application, owned by the UI thread.
        unsafe {
            let cls = WNDCLASSW {
                lpfnWndProc: Some(paint),
                lpszClassName: w!("ExileChecker.Overlay"),
                hInstance: GetModuleHandleW(null()),
                ..Default::default()
            };
            if RegisterClassW(&cls) == 0 {
                return Err(io::Error::last_os_error());
            }
            let window = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                cls.lpszClassName,
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                cls.hInstance,
                null(),
            );
            if window.is_null() {
                let error = io::Error::last_os_error();
                UnregisterClassW(cls.lpszClassName, cls.hInstance);
                return Err(error);
            }
            let overlay = Self {
                hwnd: window,
                prices: Default::default(),
                display: Default::default(),
                inspector_origin: Default::default(),
                pinned: false,
            };
            if SetLayeredWindowAttributes(window, CLEAR, 238, LWA_ALPHA | LWA_COLORKEY) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(overlay)
        }
    }
    pub fn show(&self, game: HWND, label: &str) {
        self.present(game, label, game);
    }
    pub(super) fn present(&self, game: HWND, label: &str, expected_focus: HWND) {
        let label = if self.display.language == 1 {
            translate(label)
        } else {
            label.to_owned()
        };
        self.banner(
            game,
            vec![format!("ExileChecker  ·  {label}")],
            expected_focus,
        );
    }
    pub fn inspect(&self, game: HWND, card: Inspection) {
        self.inspect_window(game, card, game);
    }
    pub(super) fn inspect_window(&self, game: HWND, card: Inspection, focus: HWND) {
        self.show_banner(game, card.fallback(), focus, Some(Box::new(card)));
    }
    pub fn banner(&self, game: HWND, lines: Vec<String>, expected_focus: HWND) {
        self.show_banner(game, lines, expected_focus, None);
    }
    fn show_banner(
        &self,
        game: HWND,
        lines: Vec<String>,
        expected_focus: HWND,
        inspection: Option<Box<Inspection>>,
    ) {
        self.interactive(
            inspection
                .as_ref()
                .is_some_and(|c| c.editor.is_some() || c.rarity.is_some()),
        );
        MARKS.with_borrow_mut(Vec::clear);
        // Use physical client coordinates, including negative monitor origins.
        unsafe {
            let mut r = RECT::default();
            let mut p = POINT::default();
            if GetClientRect(game, &mut r) == 0
                || r.right < 160
                || r.bottom < 48
                || ClientToScreen(game, &mut p) == 0
            {
                return;
            }
            let dpi = GetDpiForWindow(game);
            let (mut x, mut y, mut w, mut h) = layout(p, r.right, r.bottom, dpi);
            if let Some(card) = inspection.as_deref() {
                (w, h) = card.size(r.right, r.bottom, dpi, self.display.percent());
                let [left, top] =
                    inspection::placement(self.inspector_origin.get(), [r.right, r.bottom], [w, h]);
                x = p.x + left;
                y = p.y + top;
            } else if lines.len() > 1 {
                w = (520 * dpi.clamp(96, 480) as i32 / 96).min(r.right);
                x = p.x + (r.right - w) / 2;
                let extra = (h / 3 + (lines.len() as i32 - 2) * h / 2).min(y - p.y);
                h += extra;
                y -= extra;
            }
            MARKS.with_borrow_mut(|marks| {
                marks.push(Mark {
                    inspection,
                    compact: None,
                    content_height: h,
                    label: RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    },
                    lines,
                    scale: 1.,
                    accent: 0xb5dcfa,
                    warning: false,
                })
            });
            if GetForegroundWindow() != expected_focus {
                return;
            }
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.hwnd, null(), 0);
            UpdateWindow(self.hwnd);
        }
    }
    pub fn mark(&self, game: HWND, width: u32, height: u32, panel: &Panel, prefs: &Preferences) {
        self.mark_window(game, width, height, panel, game, prefs)
    }
    pub(super) fn mark_window(
        &self,
        game: HWND,
        width: u32,
        height: u32,
        panel: &Panel,
        expected: HWND,
        prefs: &Preferences,
    ) {
        let Some(first) = panel.rows.first() else {
            return;
        };
        let Some(last) = panel.rows.last() else {
            return;
        };
        // WGC includes the non-client area for decorated windows. Match its
        // physical bounds before drawing, so a resize cannot shift the boxes.
        unsafe {
            let mut r = RECT::default();
            let matches = |r: RECT| {
                (r.right - r.left).abs_diff(width as i32) <= 2
                    && (r.bottom - r.top).abs_diff(height as i32) <= 2
            };
            if DwmGetWindowAttribute(
                game,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut r as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            ) < 0
                || !matches(r)
            {
                let mut origin = POINT::default();
                if GetClientRect(game, &mut r) == 0
                    || !matches(r)
                    || ClientToScreen(game, &mut origin) == 0
                {
                    return;
                }
                r.left = origin.x;
                r.top = origin.y;
            }
            if GetForegroundWindow() != expected {
                return;
            }
            let strip = first.width as i32;
            let (origin, offset, total) = place(first.x as i32, strip, width as i32, self.display);
            let picks = if prefs.names_only || self.display.detailed {
                Vec::new()
            } else {
                planner::picks(
                    &panel.readings,
                    &prefs.targets,
                    &self.prices,
                    crate::market::now(),
                    &panel.resolved,
                )
            };
            let unchanged = MARKS.with_borrow_mut(|marks| {
                let previous = std::mem::take(marks);
                for (row, matches) in panel.rows.iter().zip(&panel.readings) {
                    let top = (row.y - first.y) as i32;
                    let bottom = top + row.height as i32;
                    let icons = (row.width * row.slots / 12) as i32;
                    let (left, right) = if total == strip {
                        ((icons + 4).min(strip / 2), strip - 2)
                    } else if offset == 0 {
                        (strip + strip / 28, total)
                    } else {
                        (0, offset - strip / 28)
                    };
                    let pick = picks.get(marks.len()).and_then(Option::as_ref);
                    let compact = pick
                        .map(|p| Compact::new(p, self.display, self.pinned && marks.is_empty()));
                    let (mut lines, accent) = if let Some(c) = &compact {
                        (c.lines(), c.accent())
                    } else {
                        label(
                            matches,
                            prefs,
                            &self.prices,
                            panel.resolved.get(marks.len()).copied().flatten(),
                        )
                    };
                    let mut warning = false;
                    if let Some(p) = pick {
                        warning =
                            p.danger * 100 >= p.maximum * [80, 60, 100, 101][self.display.danger];
                    } else if let Some((head, danger)) = lines[0].rsplit_once("  ·  Danger ") {
                        if let Some((a, b)) = danger.split_once('/') {
                            let ratio = a.parse::<u32>().unwrap_or(0) * 100
                                / b.parse::<u32>().unwrap_or(1).max(1);
                            warning = ratio >= [80, 60, 100, 101][self.display.danger];
                        }
                        if self.display.danger == 3 {
                            lines[0] = head.to_owned();
                        }
                    }
                    if compact.is_none() && self.pinned && marks.is_empty() {
                        lines[0].insert_str(0, "◆ ");
                    }
                    if compact.is_none() && self.display.language == 1 {
                        for line in &mut lines {
                            *line = translate(line);
                        }
                    }
                    marks.push(Mark {
                        inspection: None,
                        compact,
                        content_height: row.glyph_height() as i32,
                        scale: self.display.percent() as f32 / 100.,
                        warning,
                        label: RECT {
                            left,
                            top,
                            right,
                            bottom,
                        },
                        lines,
                        accent,
                    });
                }
                previous.len() == marks.len()
                    && previous.iter().zip(marks).all(|(a, b)| {
                        a.lines == b.lines
                            && a.content_height == b.content_height
                            && a.accent == b.accent
                            && a.warning == b.warning
                            && a.scale == b.scale
                            && a.compact.as_ref().map(|c| c.icons)
                                == b.compact.as_ref().map(|c| c.icons)
                            && a.label.left == b.label.left
                            && a.label.right == b.label.right
                            && a.label.top == b.label.top
                            && a.label.bottom == b.label.bottom
                            && a.compact.as_ref().map(|c| c.high)
                                == b.compact.as_ref().map(|c| c.high)
                    })
            });
            let mut current = RECT::default();
            if unchanged
                && IsWindowVisible(self.hwnd) != 0
                && GetWindowRect(self.hwnd, &mut current) != 0
                && current.left == r.left + origin
                && current.top == r.top + first.y as i32
                && current.right - current.left == total
            {
                return;
            }
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                r.left + origin,
                r.top + first.y as i32,
                total,
                (last.y + last.height - first.y) as i32,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.hwnd, null(), 0);
            UpdateWindow(self.hwnd);
        }
    }
    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }
    pub fn hide(&self) {
        self.interactive(false);
        MARKS.with_borrow_mut(Vec::clear);
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            // The assistant can be disabled and re-enabled in the same process.
            UnregisterClassW(w!("ExileChecker.Overlay"), GetModuleHandleW(null()));
            MARKS.with_borrow_mut(Vec::clear);
        }
    }
}

#[test]
#[ignore = "native Windows offscreen drag test"]
fn inspector_drag_window() {
    crate::game::dpi();
    // SAFETY: Both windows belong to this test. No input is sent to the game.
    unsafe {
        let focus = GetForegroundWindow();
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN) - 3000;
        let game = CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("BUTTON"),
            null(),
            WS_POPUP,
            left,
            0,
            2400,
            1600,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!game.is_null());
        let mut window = Overlay::new().unwrap();
        let hwnd = window.hwnd;
        let bounds = || {
            let mut r = RECT::default();
            assert_ne!(GetWindowRect(hwnd, &mut r), 0);
            r
        };
        window.inspect_window(game, example_card(), focus);
        let initial = bounds();
        let grab = POINT { x: 30, y: 15 };
        assert!(window.header(POINT {
            x: initial.left + grab.x,
            y: initial.top + grab.y
        }));
        let target = POINT {
            x: left + 250 + grab.x,
            y: 70 + grab.y,
        };
        let pos = window.drag_to(game, target, grab).unwrap();
        let moved = bounds();
        assert_eq!((moved.left, moved.top), (left + 250, 70));
        let mut card = example_card();
        card.editor = Some(crate::trade::editor::advanced_sample());
        window.inspect_window(game, card, focus);
        let edit = bounds();
        assert_eq!((edit.left, edit.top), (moved.left, moved.top));
        window
            .drag_to(
                game,
                POINT {
                    x: left + 2800,
                    y: 1900,
                },
                grab,
            )
            .unwrap();
        let edge = bounds();
        assert_eq!((edge.right, edge.bottom), (left + 2400, 1600));
        window.configure(Display {
            inspector_origin: Some(pos),
            ..Default::default()
        });
        window.inspect_window(game, example_card(), focus);
        assert_eq!(bounds().left, moved.left);
        window.configure(Display::default());
        window.inspect_window(game, example_card(), focus);
        assert_eq!(bounds().left, initial.left);
        window.hide();
        assert!(!window.header(target));
        assert_eq!(GetForegroundWindow(), focus);
        DestroyWindow(game);
    }
}

#[test]
fn secondary_monitor_and_scaling() {
    assert_eq!(
        layout(POINT { x: -1920, y: -100 }, 1920, 1080, 144),
        (-1197, 800, 474, 72)
    );
    assert_eq!(layout(POINT { x: 0, y: 0 }, 240, 64, 192), (0, 0, 240, 64));
}

#[test]
fn banner_is_bottom_centered_at_common_resolutions() {
    for (width, height, dpi) in [(1920, 1080, 96), (3440, 1440, 120), (3840, 2160, 192)] {
        let (x, y, w, h) = layout(POINT { x: 0, y: 0 }, width, height, dpi);
        assert!((x * 2 + w - width).abs() <= 1);
        assert_eq!(height - y - h, height / 10);
    }
}

#[test]
fn label_placement_stays_inside_window() {
    for (x, frame) in [(50, 1920), (1150, 1920), (30, 760)] {
        let (origin, offset, width) = placement(x, 650, frame);
        assert_eq!(origin + offset, x);
        assert!(origin >= 0 && origin + width <= frame);
        assert_eq!(width > 650, frame > 760);
    }
}

#[test]
fn overlay_uses_recognized_row_without_guessing() {
    use crate::recognition::Match;
    let mut prefs = Preferences::default();
    let mut row = ["Vision", "Ward", "Electrocuting", "Stone"].map(|name| Match {
        name: Some(name),
        score: 0.9,
        margin: 0.2,
    });
    let (review, _) = label(&row, &prefs, &Default::default(), None);
    assert!(review[0].starts_with("CHECK"));
    assert!(review[1].contains("Annihilation") && review[1].contains("Heart"));
    prefs.names_only = true;
    assert_eq!(
        label(&row, &prefs, &Default::default(), None).0[0],
        "Vision  ·  Ward  ·  Electrocuting  ·  Stone"
    );
    prefs.names_only = false;
    row[1] = Match::default();
    let (lines, _) = label(&row, &prefs, &Default::default(), None);
    assert!(lines[0].contains("Scan again"));
    assert!(lines[1].contains("Unknown"));
    assert!(!lines.join(" ").contains("Danger"));
}

fn translate(s: &str) -> String {
    let mut out = s.to_owned();
    for (from, to) in [
        ("BEST", "MEJOR"),
        ("TAKE", "TOMAR"),
        ("Below minimum", "Bajo el mínimo"),
        ("Target recipe matched", "Objetivo conseguido"),
        ("Verify the reward in game", "Verifica la recompensa"),
        ("KEEP", "GUARDAR"),
        ("CHASE", "BUSCAR"),
        ("SPREAD", "PROPAGAR"),
        ("SKIP", "OMITIR"),
        ("CHECK", "REVISAR"),
        ("Danger", "Peligro"),
        ("Unknown", "Desconocida"),
        ("Uncertain rune", "Runa dudosa"),
        ("Scan again", "Repetir"),
        ("Next ", "Sigue "),
        ("Need ", "Falta "),
        ("No exact recipe", "Sin receta exacta"),
        ("Avoid spreading ", "No propagar "),
        ("Spread ", "Propagar "),
        ("Random ·", "Al azar ·"),
        ("possible rewards", "recompensas posibles"),
        ("Verify level in game", "Verifica el nivel"),
        ("stale", "anterior"),
        ("Reading runes…", "Leyendo runas…"),
        ("No Runeshape list found", "Lista no encontrada"),
        ("Capture unavailable", "Captura no disponible"),
    ] {
        out = out.replace(from, to);
    }
    out
}

#[test]
#[ignore = "render synthetic cards into a local development preview"]
fn card_preview() {
    let rows = [
        (
            "BEST",
            "3× Greater Exalted Orb",
            "★ Target recipe matched",
            "15.9 ex",
            "<1m",
            9,
        ),
        (
            "TAKE",
            "★ Ward Rune",
            "Target recipe matched",
            "5.3 ex",
            "12m",
            6,
        ),
        ("—", "Mind Rune", "Avoid spreading Fire", "N/A", "", 16),
        (
            "—",
            "2 possible rewards",
            "Unique Staff / Unique Wand",
            "",
            "",
            5,
        ),
        (
            "—",
            "Warding Rune of Annihilation",
            "Avoid spreading Life",
            "2.45 div",
            "stale",
            17,
        ),
    ];
    let mut marks: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, &(tier, reward, hint, price, age, danger))| {
            let top = [0, 108, 171, 234, 297][i];
            let c = Compact::new(
                &planner::Pick {
                    icons: match i {
                        0 => ["Greater Exalted Orb", ""],
                        1 => ["Ward Rune", ""],
                        2 => ["Mind Rune", ""],
                        3 => ["Unique Staff", "Unique Wand"],
                        _ => ["Warding Rune of Annihilation", ""],
                    },
                    tier,
                    reward: reward.into(),
                    hint: hint.into(),
                    price: price.into(),
                    equivalents: match i {
                        0 => "≈ 1.06 Chaos · 0.0318 Div",
                        1 => "≈ 0.0106 Div",
                        _ => "",
                    }
                    .into(),
                    age: age.into(),
                    danger,
                    maximum: 20,
                    high: i == 0,
                },
                Display::default(),
                false,
            );
            Mark {
                inspection: None,
                content_height: 52,
                label: RECT {
                    left: 0,
                    top,
                    right: 516,
                    bottom: top + if i == 0 { 98 } else { 52 },
                },
                lines: c.lines(),
                accent: c.accent(),
                compact: Some(c),
                scale: 1.,
                warning: danger >= 16,
            }
        })
        .collect();
    preview(&marks, 516, 349, "cards");
    // Same physical card size as a 1920 × 1080 game client.
    for mark in &mut marks {
        mark.label.right = 387;
        mark.label.top = mark.label.top * 3 / 4;
        mark.label.bottom = mark.label.bottom * 3 / 4;
        mark.content_height = 39;
    }
    preview(&marks, 387, 262, "cards-1080");
}
#[cfg(test)]
fn preview(marks: &[Mark], width: i32, height: i32, name: &str) {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        assert!(!bitmap.is_null());
        let old = SelectObject(dc, bitmap);
        render::draw(
            dc,
            &RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            marks,
        )
        .unwrap();
        GdiFlush();
        let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize);
        std::fs::write(format!("../../target/{name}.bgra"), pixels).unwrap();
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
    }
}

#[cfg(test)]
pub(crate) fn example_card() -> Inspection {
    use crate::{
        item::parse,
        market::Lookup,
        trade::live::{Offer, Snapshot},
    };
    let item=Lookup::from_item(&parse("Item Class: One Hand Maces\nRarity: Unique\nTrenchtimbre\nRuneforged Spiked Club\n--------\nItem Level: 80\n--------\nCorrupted").unwrap());
    let live = Snapshot {
        league: "Conquerors of Wraeclast".into(),
        total: 442,
        offers: [3, 3, 3, 4, 4]
            .into_iter()
            .zip(["22:03", "15:49", "17:20", "14:35", "07:49"])
            .map(|(amount, time)| Offer {
                amount: amount.into(),
                unit: "Chaos".into(),
                indexed: format!("12-26 {time}"),
            })
            .collect(),
        ..Default::default()
    };
    let mut lines = item.summary.to_vec();
    lines.extend(
        [
            "Uncorrupted reference  242.31 Ex  ≈  0.674 Div",
            "4m ago · 74 listings · -32.6% trend · Conquerors of Wraeclast",
            "Ctrl+F7",
        ]
        .map(str::to_string),
    );
    Inspection::new(
        &item,
        lines,
        &crate::market::Market::example_market(),
        &live,
    )
}
#[test]
fn seller_comparison_tracks_league_and_footer() {
    use crate::{
        input::Action,
        item::parse,
        market::{Lookup, Market},
    };
    let item=Lookup::from_item(&parse("Item Class: Wands\nRarity: Rare\nSample Wand\nWithered Wand\n--------\nItem Level: 80\n--------\n54% increased Damage over Time").unwrap());
    let prices = Market::example_rates();
    let mut live = example_card().live;
    live.offers[1].unit = "Div".into();
    let card = Inspection::new(&item, item.summary.to_vec(), &prices, &live);
    assert!(card.asks.summary.is_some());
    assert!(
        card.fallback()
            .iter()
            .any(|line| line.contains("≈ 1500 Ex"))
    );
    assert_eq!(
        card.button(80., card.height() - 15.),
        Some(Action::Trade(false))
    );
    live.league = "Old league".into();
    let switched = Inspection::new(&item, item.summary.to_vec(), &prices, &live);
    assert!(switched.live.offers.is_empty());
    assert!(switched.asks.summary.is_none());
    assert_eq!(switched.rate_height(), 0.);
}
#[test]
#[ignore = "render synthetic inspector cards offscreen"]
fn inspection_preview() {
    let unique = example_card();
    let mut rare = example_card();
    rare.title = "Sun Grasp".into();
    rare.detail = "Rare · Gold Ring · iLvl 82".into();
    rare.icon = "Unique Ring".into();
    rare.rarity = Some(crate::item::Rarity::Rare);
    rare.live.cached = Some(16);
    rare.live.total = 10000;
    for (row, (value, unit)) in rare.live.offers.iter_mut().zip([
        (10, "Chaos"),
        (15, "Chaos"),
        (250, "Ex"),
        (1, "Div"),
        (2, "Div"),
    ]) {
        row.amount = value.into();
        row.unit = unit.into();
    }
    rare.asks = crate::market::Market::example_rates().seller_prices(&rare.live.offers);
    rare.broad = true;
    rare.market = vec!["Life ≥48 · Fire res ≥16 · Chaos res ≥12".into()];
    let mut stack = example_card();
    stack.title = "5× Greater Exalted Orb".into();
    stack.detail = "Currency · Stackable Currency".into();
    stack.icon = "Greater Exalted Orb".into();
    stack.rarity = Some(crate::item::Rarity::Currency);
    stack.live = Default::default();
    stack.asks = Default::default();
    stack.trade = false;
    stack.market = vec![
        "5.495 Ex each · 27.48 Ex total  ≈  0.0765 Div".into(),
        "9m ago · -2.5% pair".into(),
    ];
    let mut both = example_card();
    both.live = Default::default();
    both.asks = Default::default();
    both.market = vec![
        "Uncorrupted reference  150 Ex  ≈  10 Chaos  ≈  0.3 Div".into(),
        "3m ago · 15 listings".into(),
    ];
    let mut primary_only = example_card();
    primary_only.live = Default::default();
    primary_only.asks = Default::default();
    primary_only.market = vec!["Estimate  10 Chaos".into(), "3m ago · 15 listings".into()];
    let mut editing = example_card();
    let mut draft = crate::trade::editor::sample();
    draft.click(340., 84., false);
    for i in [1, 2, 4] {
        draft.click(45., 165. + i as f32 * crate::trade::editor::STEP, false);
    }
    editing.editor = Some(draft);
    let mut advanced = example_card();
    advanced.title = "Sample Guard".into();
    advanced.detail = "Rare · Iron Crown · iLvl 80".into();
    advanced.rarity = Some(crate::item::Rarity::Rare);
    advanced.icon = "Unique Helmet".into();
    advanced.editor = Some(crate::trade::editor::advanced_sample());
    let mut club = example_card();
    club.detail = "Unique · Runeforged Spiked Club · iLvl 79 · 20% quality · Corrupted".into();
    club.editor = Some(crate::trade::editor::trenchtimbre_sample());
    let mut sceptre = example_card();
    sceptre.title = "Sylvan's Effigy".into();
    sceptre.detail = "Unique · Stoic Sceptre · iLvl 84 · 20% quality · Corrupted".into();
    sceptre.icon = "Unique Sceptre".into();
    sceptre.editor = Some(crate::trade::editor::sceptre_sample());
    for (name, c) in [
        ("sceptre", sceptre),
        ("trenchtimbre", club),
        ("advanced", advanced),
        ("unique", unique),
        ("rare", rare),
        ("stack", stack),
        ("estimate-both", both),
        ("estimate-primary", primary_only),
        ("editor", editing),
    ] {
        let (w, h) = c.size(1920, 1080, 96, 100);
        let m = Mark {
            label: RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            content_height: h,
            scale: 1.,
            accent: 0xb5dcfa,
            warning: false,
            compact: None,
            lines: c.fallback(),
            inspection: Some(Box::new(c)),
        };
        preview(&[m], w, h, name);
    }
}
#[test]
fn inspection_scaling_and_samples() {
    use crate::input::Action;
    let mut card = example_card();
    card.broad = true;
    let foot = card.height() - 15.;
    assert_eq!(card.button(405., 80.), Some(Action::Edit));
    assert_eq!(card.button(80., foot), Some(Action::Trade(false)));
    assert_eq!(card.button(200., foot), Some(Action::Trade(true)));
    assert_eq!(card.button(290., foot), Some(Action::Hide));
    assert_eq!(card.button(380., foot), None);
    assert_eq!(card.button(250., 150.), None);
    card.broad = false;
    assert_eq!(card.button(150., foot), Some(Action::Hide));
    assert_eq!(card.icon, "Unique One Hand Mace");
    let prices = crate::market::Market::example_market();
    assert_eq!(card.asks.summary.as_ref().unwrap().lowest, "3 Chaos");
    for (width, height, dpi, percent) in [
        (1280, 720, 144, 125),
        (1920, 1080, 96, 100),
        (800, 600, 192, 125),
        (3840, 2160, 192, 110),
        (640, 360, 96, 85),
    ] {
        let (w, h) = card.size(width, height, dpi, percent);
        assert!(w <= width && h <= height - height / 10);
    }
    card.live.offers.remove(0);
    card.asks = prices.seller_prices(&card.live.offers);
    assert_eq!(card.asks.summary.as_ref().unwrap().median, "3.5 Chaos");
    card.live.offers[0].unit = "Ex".into();
    card.asks = prices.seller_prices(&card.live.offers);
    assert!(card.asks.summary.is_none());
    card.live.offers.truncate(1);
    card.asks = prices.seller_prices(&card.live.offers);
    assert!(card.asks.summary.is_none());
    card.live.offers.clear();
    card.asks = prices.seller_prices(&card.live.offers);
    assert_eq!(card.height(), 188.); // Includes the 26px filter shortcut.
    card.editor = Some(crate::trade::editor::sample());
    for (width, height, dpi) in [(640, 360, 144), (1280, 720, 192), (1920, 1080, 96)] {
        let (w, h) = card.size(width, height, dpi, 125);
        assert!(w <= width && h <= height - height / 10);
    }
    card.editor = None;
    card.trade = false;
    assert!(card.height() < 170.);
}
