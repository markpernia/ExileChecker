//! Runeshape feature. Only this module owns scan jobs, panel state and capture timers.
use crate::{
    capture,
    game::is_game,
    input::{Action, down},
    overlay::Overlay,
    settings::Shortcut,
};
#[cfg(test)]
use crate::{
    game::{dpi, running},
    input::register,
};
use std::{
    io,
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::ScreenToClient,
    UI::{Input::KeyboardAndMouse::VK_CONTROL, WindowsAndMessaging::*},
};
#[cfg(test)]
use windows_sys::core::w;
const DONE: u32 = WM_APP + 11;
const AGE: usize = 73;
const RETIRE: usize = 74;

const EXPIRE: usize = 72;
// Header close button relative to the first parchment strip, in client pixels.
fn close_hit(row: &crate::vision::Row, p: POINT) -> bool {
    let w = row.width as i32;
    let dx = p.x - (row.x as i32 + w + w * 32 / 1000);
    let dy = p.y - (row.y as i32 - w * 204 / 1000);
    dx.abs() <= w / 32 && dy.abs() <= w / 32
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScanKind {
    Open,
    Refresh,
    Check,
}
struct Job {
    cancel: Arc<AtomicBool>,
    result: mpsc::Receiver<Option<capture::Scan>>,
}
struct Request {
    kind: ScanKind,
    not_before: std::time::Instant,
    game: isize,
    cancel: Arc<AtomicBool>,
    result: mpsc::Sender<Option<capture::Scan>>,
}
// A list may still be opening in the first frame. Retry only a new opening,
// never a close check. The capture worker waits interruptibly until each due time.
fn retry_at(
    kind: ScanKind,
    attempt: usize,
    first: std::time::Instant,
    now: std::time::Instant,
) -> Option<std::time::Instant> {
    use std::time::Duration;
    if kind != ScanKind::Open {
        return None;
    }
    let offset = *[90, 225, 410].get(attempt)?;
    let next = (first + Duration::from_millis(offset)).max(now + Duration::from_millis(45));
    (next <= first + Duration::from_millis(600)).then_some(next)
}

fn prepare(tray: isize) -> io::Result<mpsc::Sender<Request>> {
    let (tx, rx) = mpsc::channel::<Request>();
    thread::Builder::new()
        .name("window-capture".into())
        .spawn(move || {
            let mut graphics = capture::Graphics::new().ok();
            'requests: while let Ok(request) = rx.recv() {
                let active = || {
                    !request.cancel.load(Ordering::Acquire)
                        && unsafe { GetForegroundWindow() as isize == request.game }
                        && is_game(request.game as HWND)
                };
                let notify = |frame| {
                    if request.result.send(frame).is_ok() {
                        unsafe {
                            PostMessageW(tray as HWND, DONE, 0, 0);
                        }
                    }
                };
                let mut due = request.not_before;
                let mut attempt = 0;
                let mut miss = None;
                while active() {
                    if graphics.is_none() {
                        graphics = capture::Graphics::new().ok();
                    }
                    let Some(gpu) = graphics.as_ref() else { break };
                    match gpu.capture(request.game, active, due, |scan| {
                        if scan.panel.is_some() || request.kind != ScanKind::Open {
                            notify(Some(scan));
                            true
                        } else {
                            miss = Some(scan);
                            false
                        }
                    }) {
                        Ok(true) => continue 'requests,
                        Ok(false) => {}
                        Err(_) if !active() => break,
                        Err(_) => graphics = None,
                    }
                    let Some(next) = retry_at(
                        request.kind,
                        attempt,
                        request.not_before,
                        std::time::Instant::now(),
                    ) else {
                        break;
                    };
                    due = next;
                    attempt += 1;
                }
                notify(miss);
            }
        })?;
    Ok(tx)
}
pub struct RuneAssistant {
    tray: HWND,
    game: HWND,
    job: Option<Job>,
    requests: Option<mpsc::Sender<Request>>,
    overlay: Overlay,
    showing_panel: bool,
    opening_ms: u64,
    pending_check: bool,
    armed: Option<Shortcut>,
    last_panel: Option<(u32, u32, crate::vision::Panel)>,
    hide_on_release: bool,
}
impl RuneAssistant {
    pub fn overlay(&self) -> &Overlay {
        &self.overlay
    }
    pub fn new(tray: HWND) -> io::Result<Self> {
        let overlay = Overlay::new()?;
        Ok(Self {
            tray,
            game: null_mut(),

            job: None,
            requests: None,
            overlay,
            showing_panel: false,
            opening_ms: 425,
            pending_check: false,
            armed: None,
            last_panel: None,
            hide_on_release: false,
        })
    }
    pub fn cancel(&mut self) {
        unsafe {
            KillTimer(self.tray, AGE);

            KillTimer(self.tray, EXPIRE);
            if self.requests.is_some() && SetTimer(self.tray, RETIRE, 10000, None) == 0 {
                self.requests = None;
            }
        }
        self.showing_panel = false;
        self.pending_check = false;
        self.armed = None;
        self.overlay.pinned = false;
        self.last_panel = None;
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Release);
        }
        self.overlay.hide();
    }

    pub fn attach(&mut self, game: HWND) {
        self.cancel();
        self.requests = None;
        unsafe {
            KillTimer(self.tray, RETIRE);
        }
        self.game = game;
    }
    fn active(&self) -> bool {
        !self.game.is_null()
    }
    fn ready_worker(&mut self) -> io::Result<()> {
        unsafe {
            KillTimer(self.tray, RETIRE);
        }
        if self.requests.is_none() {
            self.requests = Some(prepare(self.tray as isize)?);
        }
        Ok(())
    }
    fn activate(&mut self) -> io::Result<()> {
        self.start_scan(if self.showing_panel {
            ScanKind::Refresh
        } else {
            ScanKind::Open
        })
    }
    fn start_scan(&mut self, kind: ScanKind) -> io::Result<()> {
        let recheck = kind == ScanKind::Check;
        if !self.active() || !is_game(self.game) {
            return Ok(());
        }
        if !recheck {
            if let Some(old) = self.job.take() {
                old.cancel.store(true, Ordering::Release);
            }
            self.pending_check = false;
            self.overlay.pinned = false;
            unsafe {
                KillTimer(self.tray, EXPIRE);
            }
            if !self.showing_panel {
                self.overlay.hide();
            }
        }
        self.ready_worker()?;
        let Some(requests) = &self.requests else {
            return Ok(());
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, result) = mpsc::channel();
        requests
            .send(Request {
                kind,
                not_before: std::time::Instant::now()
                    + std::time::Duration::from_millis(match kind {
                        ScanKind::Check => 100,
                        ScanKind::Open if self.armed.is_some() => self.opening_ms,
                        _ => 0,
                    }),
                game: self.game as isize,
                cancel: cancel.clone(),
                result: tx,
            })
            .map_err(|_| io::Error::other("Capture worker unavailable"))?;
        self.job = Some(Job { cancel, result });
        if !recheck {
            crate::overlay::prepare_fonts();
        }
        Ok(())
    }
    // Start immediately. Coalesce input during a capture into one follow-up.
    fn schedule_check(&mut self) -> io::Result<()> {
        if self.job.is_some() {
            self.pending_check = true;
        } else if self.showing_panel {
            self.start_scan(ScanKind::Check)?;
        }
        Ok(())
    }
    fn finish(&mut self, prefs: &crate::planner::Preferences) {
        let Some(job) = &self.job else {
            return;
        };
        let Ok(frame) = job.result.try_recv() else {
            return;
        };
        let valid = !job.cancel.load(Ordering::Acquire);

        self.job = None;
        if valid
            && (!self.hide_on_release || self.overlay.pinned || down(VK_CONTROL))
            && unsafe { GetForegroundWindow() == self.game }
            && is_game(self.game)
        {
            match frame {
                Some(capture::Scan {
                    width,
                    height,
                    panel: Some(panel),
                }) => {
                    if let Some((w, h, old)) = &self.last_panel
                        && (*w != width
                            || *h != height
                            || old.rows != panel.rows
                            || old.resolved != panel.resolved
                            || !old.readings.iter().flatten().map(|m| m.name).eq(panel
                                .readings
                                .iter()
                                .flatten()
                                .map(|m| m.name)))
                    {
                        self.overlay.pinned = false;
                        if self.hide_on_release && !down(VK_CONTROL) {
                            self.cancel();
                            return;
                        }
                    }
                    self.showing_panel = true;
                    self.last_panel = Some((width, height, panel));
                    self.redraw(prefs);
                }
                _ if self.showing_panel => self.cancel(),
                other => {
                    self.overlay.pinned = false;
                    if self.hide_on_release && !down(VK_CONTROL) {
                        self.cancel();
                        return;
                    }
                    self.overlay.show(
                        self.game,
                        if other.is_some() {
                            "No Runeshape list found"
                        } else {
                            "Capture unavailable"
                        },
                    );
                    if !self.hide_on_release
                        && unsafe { SetTimer(self.tray, EXPIRE, 2200, None) } == 0
                    {
                        self.cancel();
                    }
                }
            }
        } else {
            self.cancel();
        }
        let pending = std::mem::take(&mut self.pending_check);
        if pending && self.schedule_check().is_err() {
            self.cancel();
        }
    }
    /// Only an explicit scan can request a market refresh.
    pub fn apply(&mut self, action: Action, shortcut: Shortcut) -> io::Result<bool> {
        if action.dismisses(self.hide_on_release, self.overlay.pinned)
            && (self.armed.is_some()
                || self.job.is_some()
                || self.showing_panel
                || self.overlay.visible())
        {
            self.cancel();
            return Ok(false);
        }
        match action {
            Action::Pin if self.showing_panel || self.job.is_some() => {
                self.overlay.pinned = !self.overlay.pinned;
                if self.showing_panel {
                    self.schedule_check()?;
                }
            }
            Action::ClickUp | Action::MiddleUp
                if self.armed == Some(shortcut)
                    && matches!(
                        (action, shortcut),
                        (Action::ClickUp, Shortcut::Left) | (Action::MiddleUp, Shortcut::Middle)
                    ) =>
            {
                self.activate()?;
                self.armed = None;
                return Ok(true);
            }

            Action::Recheck | Action::MiddleUp | Action::ClickUp => {
                let mut point = POINT::default();
                if action == Action::ClickUp
                    && let Some((_, _, panel)) = &self.last_panel
                    && let Some(row) = panel.rows.first()
                    && unsafe {
                        GetCursorPos(&mut point) != 0 && ScreenToClient(self.game, &mut point) != 0
                    }
                    && close_hit(row, point)
                {
                    self.cancel();
                } else if self.showing_panel || self.job.is_some() {
                    self.schedule_check()?;
                }
            }
            Action::Start => {
                if shortcut == Shortcut::F8 {
                    self.activate()?;
                    return Ok(true);
                } else {
                    // Remember the modifiers from mouse-down. The game may only
                    // open the list on release, even after Ctrl or Alt is up.
                    self.armed = Some(shortcut);
                    self.ready_worker()?;
                    // A missing button-up must not keep an idle worker alive.
                    unsafe {
                        SetTimer(self.tray, RETIRE, 10000, None);
                    }
                }
            }
            Action::Disarm => self.armed = None,
            _ => {}
        }

        Ok(false)
    }
    pub fn update_prices(
        &mut self,
        view: crate::market::View,
        prefs: &crate::planner::Preferences,
    ) {
        self.overlay.prices = view;
        self.redraw(prefs);
    }
    fn redraw(&self, prefs: &crate::planner::Preferences) {
        unsafe {
            KillTimer(self.tray, AGE);
        }
        if let Some((w, h, panel)) = &self.last_panel
            && self.showing_panel
            && unsafe { GetForegroundWindow() } == self.game
        {
            self.overlay.mark(self.game, *w, *h, panel, prefs);
            if !prefs.names_only
                && let Some(ms) = self.overlay.prices.next_update(crate::market::now())
            {
                unsafe {
                    SetTimer(self.tray, AGE, ms, None);
                }
            }
        }
    }

    pub fn configure(&mut self, settings: &crate::settings::Settings) {
        self.opening_ms = [425, 100, 250, 600][settings.display.timing];
        self.hide_on_release = settings.hide_on_release;
        self.overlay.configure(settings.display);
    }
    pub fn handle(&mut self, msg: &MSG, prefs: &crate::planner::Preferences) {
        match msg.message {
            DONE => self.finish(prefs),
            WM_TIMER if msg.wParam == AGE => self.redraw(prefs),
            WM_TIMER if msg.wParam == RETIRE => {
                unsafe {
                    KillTimer(self.tray, RETIRE);
                }
                if self.job.is_none() && !self.showing_panel {
                    self.requests = None;
                }
            }
            WM_TIMER if msg.wParam == EXPIRE => {
                unsafe {
                    KillTimer(self.tray, EXPIRE);
                }
                if !self.showing_panel && self.job.is_none() {
                    self.cancel();
                }
            }

            _ => {}
        }
    }
    pub fn repaint_pin(&self, prefs: &crate::planner::Preferences) {
        if let Some((w, h, p)) = &self.last_panel {
            self.overlay.mark(self.game, *w, *h, p, prefs);
        }
    }
}
impl Drop for RuneAssistant {
    fn drop(&mut self) {
        self.cancel();
        unsafe {
            KillTimer(self.tray, RETIRE);
        }
    }
}
#[cfg(test)]
#[test]
#[ignore = "requires open PoE2 rune list"]
fn inspect_list() {
    let hwnd = unsafe { GetForegroundWindow() };
    assert!(is_game(hwnd), "PoE2 not focused");
    let gpu = capture::Graphics::new().unwrap();
    let scan = gpu
        .capture(
            hwnd as isize,
            || unsafe { GetForegroundWindow() == hwnd },
            std::time::Instant::now(),
            std::convert::identity,
        )
        .unwrap();
    println!("{} x {}", scan.width, scan.height);
    let panel = scan.panel.expect("List not detected");
    println!("Resolved: {:?}", panel.resolved);
    for (r, ms) in panel.rows.iter().zip(panel.readings) {
        println!(
            "{r:?} {:?}",
            ms.iter()
                .map(|m| (m.name.unwrap_or("?"), (m.score * 100.) as u8))
                .collect::<Vec<_>>()
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_opening_has_three_bounded_retries_but_closing_never_waits() {
        use std::time::{Duration, Instant};
        let first = Instant::now();
        let mut now = first;
        for (attempt, delay) in [90, 225, 410].into_iter().enumerate() {
            now = retry_at(ScanKind::Open, attempt, first, now).unwrap();
            assert_eq!(now - first, Duration::from_millis(delay));
        }
        assert!(retry_at(ScanKind::Open, 3, first, now).is_none());
        assert!(retry_at(ScanKind::Open, 0, first, first + Duration::from_millis(600)).is_none());
        for kind in [ScanKind::Refresh, ScanKind::Check] {
            assert!(retry_at(kind, 0, first, first).is_none());
        }
    }

    #[test]
    fn close_button_scales_without_dismissing_on_runes() {
        for scale in [1, 2] {
            let row = crate::vision::Row {
                x: 79 * scale,
                y: 203 * scale,
                width: 644 * scale,
                height: 52 * scale,
                slots: 6,
            };
            let point = |x, y| POINT {
                x: x * scale as i32,
                y: y * scale as i32,
            };
            assert!(close_hit(&row, point(744, 70)));
            assert!(!close_hit(&row, point(100, 226)));
            assert!(!close_hit(&row, point(700, 70)));
        }
    }
}
#[test]
#[ignore = "interactive Windows desktop with scripts/fixtures.ps1"]
fn desktop_integration() {
    dpi();
    println!("PoE2 detected: {}", running());
    unsafe {
        let fixture = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("BUTTON"),
            w!("ExileChecker capture test"),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            1920,
            1080,
            null_mut(),
            null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!fixture.is_null());
        let original = GetForegroundWindow();
        windows_sys::Win32::Graphics::Gdi::UpdateWindow(fixture);
        assert_eq!(GetForegroundWindow(), original);
        assert!(!is_game(fixture));
        // The fixture uses its own capture worker. Do not warm a second
        // graphics device for a real game that happens to be in focus.
        let mut game = RuneAssistant::new(fixture).unwrap();
        assert!(!game.active());
        register(fixture).unwrap();
        register(null_mut()).unwrap();
        use windows_sys::Win32::Graphics::Gdi::*;
        let bytes = std::fs::read("../../target/fixtures/overlay.jpeg.bgra").unwrap();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 1664,
                biHeight: -1179,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(bytes.len(), 8 + 1664 * 1179 * 4);
        let show_list = |bytes: &[u8]| {
            let dc = GetDC(fixture);
            assert!(
                StretchDIBits(
                    dc,
                    0,
                    0,
                    1664,
                    1179,
                    0,
                    0,
                    1664,
                    1179,
                    bytes[8..].as_ptr().cast(),
                    &info,
                    DIB_RGB_COLORS,
                    SRCCOPY
                ) > 0
            );
            ReleaseDC(fixture, dc);
            GdiFlush();
        };
        let mut pixels = Some(bytes);
        let (ready, ready_rx) = mpsc::channel();
        let start = std::time::Instant::now();
        let target = fixture as isize;
        let (opened, scan_rx) = mpsc::channel();
        let (close, next) = mpsc::channel();
        let worker = thread::spawn(move || {
            let pressed = std::time::Instant::now();
            let released = pressed + std::time::Duration::from_millis(65);
            ready.send(released).unwrap();
            let gpu = capture::Graphics::new().unwrap();
            gpu.capture(
                target,
                || true,
                released + std::time::Duration::from_millis(425),
                |scan| opened.send(scan).unwrap(),
            )
            .unwrap();
            next.recv().unwrap();
            gpu.capture(
                target,
                || true,
                std::time::Instant::now(),
                std::convert::identity,
            )
        });
        let mut opening = None;
        let mut shown = None;
        let first = loop {
            if let Ok(t) = ready_rx.try_recv() {
                opening = Some(t);
                crate::overlay::prepare_fonts();
            }
            if shown.is_none()
                && opening.is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(390))
            {
                show_list(&pixels.take().unwrap());
                shown = Some(std::time::Instant::now());
            }
            if let Ok(scan) = scan_rx.try_recv() {
                break scan;
            }
            assert!(!worker.is_finished());
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            thread::sleep(std::time::Duration::from_millis(5));
        };
        let capture::Scan {
            width,
            height,
            panel,
        } = first;
        let mut panel = panel.expect("Runeshape panel in captured fixture");
        assert_eq!(panel.rows.len(), 11);
        for (row, expected) in panel
            .readings
            .iter()
            .zip(include_str!("labels.txt").lines().skip(7))
        {
            assert_eq!(
                row.iter()
                    .map(|m| m.name.unwrap_or("Unknown"))
                    .collect::<Vec<_>>()
                    .join(" "),
                expected
            );
        }
        println!("Test frame {width} x {height} in {:?}", start.elapsed());
        assert_eq!((width, height), (1920, 1080));
        let paint_start = std::time::Instant::now();
        game.overlay.mark_window(
            fixture,
            width,
            height,
            &panel,
            original,
            &crate::planner::Preferences::default(),
        );
        let labels = crate::overlay::displayed_labels();
        println!("Overlay paint {:?}", paint_start.elapsed());
        println!("List shown to first paint {:?}", shown.unwrap().elapsed());
        crate::overlay::reset_paint_flag();
        game.overlay.mark_window(
            fixture,
            width,
            height,
            &panel,
            original,
            &crate::planner::Preferences::default(),
        );
        assert!(
            !crate::overlay::direct_painted(),
            "unchanged panel should not repaint"
        );
        assert_eq!(labels.len(), 11);
        assert!(
            labels[0].contains("Warding Rune of Symbiosis")
                && labels[0].contains("Avoid spreading Life")
        );
        assert!(labels[2].contains("Annihilation"));
        if panel.resolved.get(2).is_some_and(Option::is_some) {
            assert!(!labels[2].contains("possible rewards"));
            assert!(labels[3].contains("Warding Rune of Heart"));
        }
        assert!(labels[6].contains("Thaumaturgic Flux"));
        assert!(labels[10].contains("Uhtred's Boon"));
        let dc = GetDC(fixture);
        PatBlt(dc, 0, 0, width as i32, height as i32, WHITENESS);
        ReleaseDC(fixture, dc);
        GdiFlush();
        let closed = std::time::Instant::now();
        close.send(()).unwrap();
        while !worker.is_finished() {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(worker.join().unwrap().unwrap().panel.is_none());
        println!("Closed list detected in {:?}", closed.elapsed());
        assert_ne!(IsWindowVisible(game.overlay.hwnd), 0);
        assert_eq!(GetForegroundWindow(), original);
        let mut r = RECT::default();
        GetWindowRect(game.overlay.hwnd, &mut r);
        assert!(r.left.abs_diff(67) < 6 && r.top.abs_diff(144) < 6);
        assert!((r.bottom - r.top).abs_diff(682) < 6);
        assert_eq!(
            WindowFromPoint(POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2
            }),
            fixture
        );
        game.showing_panel = true;
        game.armed = Some(Shortcut::Left);
        game.apply(Action::Release, Shortcut::Left).unwrap();
        assert_eq!(game.armed, Some(Shortcut::Left));
        game.armed = None;
        game.apply(Action::Release, Shortcut::Left).unwrap();
        assert_ne!(IsWindowVisible(game.overlay.hwnd), 0);
        game.hide_on_release = true;
        game.apply(Action::Pin, Shortcut::Left).unwrap();
        game.apply(Action::Release, Shortcut::Left).unwrap();
        assert_ne!(IsWindowVisible(game.overlay.hwnd), 0);
        game.apply(Action::Pin, Shortcut::Left).unwrap();
        game.apply(Action::Release, Shortcut::Left).unwrap();
        assert_eq!(IsWindowVisible(game.overlay.hwnd), 0);
        // A tall last row must fit entirely inside the native overlay.
        panel.rows.truncate(4);
        panel.readings.truncate(4);
        for (row, (top, h)) in
            panel
                .rows
                .iter_mut()
                .zip([(203, 52), (266, 98), (374, 52), (437, 98)])
        {
            row.y = top;
            row.height = h;
        }
        game.overlay.mark_window(
            fixture,
            width,
            height,
            &panel,
            original,
            &crate::planner::Preferences::default(),
        );
        GetWindowRect(game.overlay.hwnd, &mut r);
        assert_eq!(r.bottom - r.top, 332);
        assert_eq!(
            crate::overlay::card_bounds(),
            [(0, 52), (63, 161), (171, 223), (234, 332)]
        );
        game.showing_panel = true;
        game.last_panel = Some((width, height, panel));
        game.apply(Action::Scroll, Shortcut::Left).unwrap();
        assert!(game.last_panel.is_none() && !game.showing_panel && game.job.is_none());
        assert_eq!(IsWindowVisible(game.overlay.hwnd), 0);
        game.apply(Action::Movement, Shortcut::Left).unwrap();
        assert!(!game.showing_panel);
        game.overlay
            .present(fixture, "No Runeshape list found", original);
        let mut client = RECT::default();
        let mut origin = POINT::default();
        GetClientRect(fixture, &mut client);
        ClientToScreen(fixture, &mut origin);
        GetWindowRect(game.overlay.hwnd, &mut r);
        assert!((r.left + r.right - 2 * origin.x - client.right).abs() <= 1);
        assert_eq!(origin.y + client.bottom - r.bottom, client.bottom / 10);
        assert_eq!(GetForegroundWindow(), original);
        game.overlay.banner(
            fixture,
            vec![
                "5× Greater Exalted Orb".into(),
                "Currency · Stackable Currency".into(),
                "10 Ex each · 50 Ex total  ≈  0.25 Div".into(),
                "1m ago · +2.5% pair · Test".into(),
            ],
            original,
        );
        assert!(game.overlay.visible());
        assert_eq!(GetForegroundWindow(), original);
        assert!(crate::overlay::displayed_labels()[0].contains("5× Greater Exalted Orb"));
        assert!(crate::overlay::displayed_labels()[0].contains("50 Ex total"));
        GetWindowRect(game.overlay.hwnd, &mut r);
        assert!(r.bottom - r.top >= 112);
        assert_eq!(origin.y + client.bottom - r.bottom, client.bottom / 10);
        crate::overlay::reset_paint_flag();
        let mut editing = crate::overlay::example_card();
        editing.editor = Some(crate::trade::editor::sample());
        game.overlay.inspect_window(fixture, editing, original);
        assert_eq!(
            GetWindowLongW(game.overlay.hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT,
            0
        );
        assert_eq!(
            SendMessageW(game.overlay.hwnd, WM_NCHITTEST, 0, 0),
            HTCLIENT as isize
        );
        assert_eq!(
            SendMessageW(game.overlay.hwnd, WM_MOUSEACTIVATE, 0, 0),
            MA_NOACTIVATE as isize
        );
        assert_eq!(GetForegroundWindow(), original);
        game.overlay
            .inspect_window(fixture, crate::overlay::example_card(), original);
        assert_eq!(
            GetWindowLongW(game.overlay.hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT,
            0
        );
        assert_eq!(
            SendMessageW(game.overlay.hwnd, WM_NCHITTEST, 0, 0),
            HTTRANSPARENT as isize
        );
        GetWindowRect(game.overlay.hwnd, &mut r);
        let x = r.left + (r.right - r.left) * 410 / 480;
        let y = r.top + (r.right - r.left) * 80 / 480;
        let point = (x as u16 as isize) | ((y as u16 as isize) << 16);
        assert_eq!(
            SendMessageW(game.overlay.hwnd, WM_NCHITTEST, 0, point),
            HTCLIENT as isize
        );
        assert!(crate::overlay::direct_painted());
        assert!(crate::overlay::displayed_labels()[0].contains("14:35 UTC"));
        assert_eq!(GetForegroundWindow(), original);
        GetWindowRect(game.overlay.hwnd, &mut r);
        assert!(r.top >= origin.y);
        assert_eq!(origin.y + client.bottom - r.bottom, client.bottom / 10);
        // A lost focus event must invalidate both the capture and queued input.
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, result) = mpsc::channel();
        game.job = Some(Job {
            cancel: cancel.clone(),
            result,
        });
        game.pending_check = true;
        game.armed = Some(Shortcut::Left);
        game.overlay.pinned = true;
        game.attach(null_mut());
        assert!(cancel.load(Ordering::Acquire));
        assert!(sender.send(None).is_err());
        assert!(!game.pending_check && !game.overlay.pinned && game.armed.is_none());
        assert!(!game.apply(Action::ClickUp, Shortcut::Left).unwrap());
        assert_eq!(IsWindowVisible(game.overlay.hwnd), 0);
        assert!(crate::overlay::displayed_labels().is_empty());
        drop(game);
        DestroyWindow(fixture);
    }
}
