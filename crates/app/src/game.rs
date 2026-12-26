use crate::{capture, overlay::Overlay, settings::Shortcut};
use std::{
    cell::Cell,
    io,
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::ScreenToClient,
        System::Threading::*,
        UI::{
            Accessibility::*,
            HiDpi::*,
            Input::{KeyboardAndMouse::*, *},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const FOCUS: u32 = WM_APP + 10;
const DONE: u32 = WM_APP + 11;
const AGE: usize = 73;
const RETIRE: usize = 74;

const EXPIRE: usize = 72;
thread_local! { static TARGET:Cell<HWND>=const {Cell::new(null_mut())}; }

pub fn running() -> bool {
    is_game(unsafe { FindWindowW(std::ptr::null(), w!("Path of Exile 2")) })
}
pub fn dpi() {
    // Must precede creation of the tray and overlay windows.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

unsafe extern "system" fn foreground(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // Out-of-context events are delivered to the registering thread.
    TARGET.with(|t| unsafe {
        PostMessageW(t.get(), FOCUS, 0, 0);
    });
}

fn client(path: &str, title: &str) -> bool {
    let name = path.rsplit('\\').next().unwrap_or("");
    title == "Path of Exile 2"
        && [
            "PathOfExile.exe",
            "PathOfExile_x64.exe",
            "PathOfExileSteam.exe",
            "PathOfExile_x64Steam.exe",
            "PathOfExile2.exe",
            "PathOfExile2Steam.exe",
        ]
        .iter()
        .any(|n| name.eq_ignore_ascii_case(n))
}

fn is_game(hwnd: HWND) -> bool {
    // Query only the executable path for a matching visible window. The
    // limited-information handle grants no process memory access.
    unsafe {
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return false;
        }
        let mut title = [0u16; 64];
        let n = GetWindowTextW(hwnd, title.as_mut_ptr(), 64);
        let title = String::from_utf16_lossy(&title[..n as usize]);
        if title != "Path of Exile 2" {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        ok != 0 && client(&String::from_utf16_lossy(&path[..len as usize]), &title)
    }
}

fn register(target: HWND) -> io::Result<()> {
    let devices = [2, 6].map(|usage| RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: usage,
        dwFlags: if target.is_null() {
            RIDEV_REMOVE
        } else {
            RIDEV_INPUTSINK
        },
        hwndTarget: target,
    });
    // INPUTSINK observes real input; no suppression or injection flags.
    if unsafe { RegisterRawInputDevices(devices.as_ptr(), 2, size_of::<RAWINPUTDEVICE>() as u32) }
        == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[derive(Default)]
struct Keys {
    f8: bool,
    pin: u16,
    dismiss: u16,
    held: bool,
}
#[derive(Debug, PartialEq, Clone, Copy)]
enum Action {
    MiddleUp,
    ClickUp,
    Pin,
    None,
    Start,
    Release,
    Recheck,
    Scroll,
    Movement,
    Hide,
}
impl Keys {
    fn keyboard(&mut self, key: u16, up: bool, shortcut: Shortcut) -> Action {
        match key {
            k if k != 0 && k == self.pin => {
                let first = !up && !self.held;
                self.held = !up;
                if first && ctrl_only() {
                    Action::Pin
                } else {
                    Action::None
                }
            }
            k if k != 0 && k == self.dismiss && !up && ctrl_only() => Action::Hide,
            VK_CONTROL | VK_LCONTROL | VK_RCONTROL if up => Action::Release,
            VK_MENU | VK_LMENU | VK_RMENU if up => Action::None,
            VK_ESCAPE if !up => Action::Hide,
            VK_W | VK_A | VK_S | VK_D if !up => Action::Movement,

            VK_F8 => {
                let start = !up && !self.f8 && shortcut == Shortcut::F8;
                self.f8 = !up;
                if start { Action::Start } else { Action::None }
            }

            _ => Action::None,
        }
    }
    fn mouse(flags: u32, shortcut: Shortcut) -> Action {
        let button = match shortcut {
            Shortcut::Left => RI_MOUSE_LEFT_BUTTON_DOWN,
            Shortcut::Middle => RI_MOUSE_MIDDLE_BUTTON_DOWN,
            Shortcut::F8 => 0,
        };
        if flags & button != 0 {
            Action::Start
        } else if flags & RI_MOUSE_LEFT_BUTTON_UP != 0 {
            Action::ClickUp
        } else if flags & RI_MOUSE_MIDDLE_BUTTON_UP != 0 {
            Action::MiddleUp
        } else if flags & RI_MOUSE_WHEEL != 0 {
            Action::Scroll
        } else if flags & (RI_MOUSE_RIGHT_BUTTON_UP | RI_MOUSE_BUTTON_4_UP | RI_MOUSE_BUTTON_5_UP)
            != 0
        {
            Action::Recheck
        } else {
            Action::None
        }
    }
    fn read(&mut self, lp: isize, shortcut: Shortcut) -> Action {
        let mut input = RAWINPUT::default();
        let mut len = size_of::<RAWINPUT>() as u32;
        // Only mouse and keyboard devices are registered. Inspect the union
        // using the header type. Never persist raw input or translate text.
        unsafe {
            let bytes = GetRawInputData(
                lp as HRAWINPUT,
                RID_INPUT,
                (&mut input as *mut RAWINPUT).cast(),
                &mut len,
                size_of::<RAWINPUTHEADER>() as u32,
            );
            if bytes == u32::MAX
                || bytes < size_of::<RAWINPUTHEADER>() as u32
                || bytes > size_of::<RAWINPUT>() as u32
                || input.header.dwSize != bytes
            {
                return Action::None;
            }
            match input.header.dwType {
                RIM_TYPEMOUSE => Self::mouse(
                    input.data.mouse.Anonymous.Anonymous.usButtonFlags as u32,
                    shortcut,
                ),
                RIM_TYPEKEYBOARD => {
                    let k = input.data.keyboard;
                    self.keyboard(k.VKey, k.Flags as u32 & RI_KEY_BREAK != 0, shortcut)
                }
                _ => Action::None,
            }
        }
    }
}

fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}
fn ctrl_only() -> bool {
    activation(Shortcut::F8, down)
}
fn activation(shortcut: Shortcut, pressed: impl Fn(u16) -> bool) -> bool {
    pressed(VK_CONTROL)
        && pressed(VK_MENU) == (shortcut == Shortcut::Left)
        && ![VK_SHIFT, VK_LWIN, VK_RWIN].into_iter().any(pressed)
}
fn inside(hwnd: HWND) -> bool {
    let mut p = POINT::default();
    let mut r = RECT::default();
    unsafe {
        GetCursorPos(&mut p) != 0
            && GetClientRect(hwnd, &mut r) != 0
            && ScreenToClient(hwnd, &mut p) != 0
            && p.x >= 0
            && p.y >= 0
            && p.x < r.right
            && p.y < r.bottom
    }
}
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
    not_before: std::time::Instant,
    game: isize,
    cancel: Arc<AtomicBool>,
    result: mpsc::Sender<Option<capture::Scan>>,
}
fn prepare(tray: isize) -> io::Result<mpsc::Sender<Request>> {
    let (tx, rx) = mpsc::channel::<Request>();
    thread::Builder::new()
        .name("window-capture".into())
        .spawn(move || {
            let mut graphics = capture::Graphics::new().ok();
            while let Ok(request) = rx.recv() {
                let active = || {
                    !request.cancel.load(Ordering::Acquire)
                        && unsafe { GetForegroundWindow() as isize == request.game }
                        && is_game(request.game as HWND)
                };
                if graphics.is_none() && active() {
                    graphics = capture::Graphics::new().ok();
                }
                let notify = |frame| {
                    if request.result.send(frame).is_ok() {
                        unsafe {
                            PostMessageW(tray as HWND, DONE, 0, 0);
                        }
                    }
                };
                if !graphics.as_ref().is_some_and(|gpu| {
                    gpu.capture(request.game, active, request.not_before, |scan| {
                        notify(Some(scan))
                    })
                    .is_ok()
                }) {
                    if active() {
                        graphics = None;
                    }
                    notify(None);
                }
            }
        })?;
    Ok(tx)
}
pub struct Game {
    hook: HWINEVENTHOOK,
    tray: HWND,
    game: HWND,
    keys: Keys,
    job: Option<Job>,
    requests: Option<mpsc::Sender<Request>>,
    overlay: Overlay,
    showing_panel: bool,
    opening_ms: u64,
    pending_check: bool,
    armed: Option<Shortcut>,
    last_panel: Option<(u32, u32, crate::vision::Panel)>,
    pub market_requested: bool,
    hide_on_release: bool,
}
impl Game {
    pub fn new(tray: HWND) -> io::Result<Self> {
        let mut app = Self::create(tray)?;
        app.refresh()?;
        Ok(app)
    }
    fn create(tray: HWND) -> io::Result<Self> {
        let overlay = Overlay::new()?;
        TARGET.set(tray);
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            hook,
            tray,
            game: null_mut(),
            keys: Keys::default(),
            job: None,
            requests: None,
            overlay,
            showing_panel: false,
            opening_ms: 425,
            pending_check: false,
            armed: None,
            last_panel: None,
            market_requested: false,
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
    pub fn refresh(&mut self) -> io::Result<()> {
        let hwnd = unsafe { GetForegroundWindow() };
        let next = if is_game(hwnd) { hwnd } else { null_mut() };
        if self.game != next {
            self.cancel();
            self.job = None;
            self.requests = None;
            self.keys = Keys::default();
            register(if next.is_null() {
                null_mut()
            } else {
                self.tray
            })?;
            self.game = next;
        }
        Ok(())
    }
    pub fn active(&self) -> bool {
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
    pub fn finish(&mut self, prefs: &crate::planner::Preferences) {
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
    fn apply(&mut self, action: Action, shortcut: Shortcut) -> io::Result<()> {
        match action {
            Action::Hide => self.cancel(),
            Action::Movement
                if self.showing_panel || self.job.is_some() || self.armed.is_some() =>
            {
                self.cancel()
            }
            Action::Release if self.hide_on_release && !self.overlay.pinned => self.cancel(),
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
                self.market_requested = true;
            }
            Action::Scroll if self.showing_panel || self.job.is_some() => self.cancel(),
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
            Action::Start
                if activation(shortcut, down)
                    && (shortcut == Shortcut::F8 || inside(self.game)) =>
            {
                if shortcut == Shortcut::F8 {
                    self.activate()?;
                    self.market_requested = true;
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
            Action::Start if shortcut != Shortcut::F8 => self.armed = None,
            _ => {}
        }

        Ok(())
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
    pub fn handle(&mut self, msg: &MSG, settings: &crate::settings::Settings) -> io::Result<()> {
        let shortcut = settings.shortcut;
        self.opening_ms = [425, 100, 250, 600][settings.display.timing];
        self.hide_on_release = settings.hide_on_release;
        self.keys.pin = [VK_F9, VK_F10, 0][settings.display.pin_key];
        self.keys.dismiss = [0, VK_F11, VK_END][settings.display.dismiss_key];
        self.overlay.configure(settings.display);
        if msg.hwnd != self.tray {
            return Ok(());
        }
        match msg.message {
            FOCUS => self.refresh()?,
            DONE => self.finish(&settings.planner),
            WM_TIMER if msg.wParam == AGE => self.redraw(&settings.planner),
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
            WM_INPUT if self.active() => {
                if unsafe { GetForegroundWindow() } != self.game {
                    return self.refresh();
                }
                let action = self.keys.read(msg.lParam, shortcut);
                self.apply(action, shortcut)?;
                if action == Action::Pin
                    && let Some((w, h, p)) = &self.last_panel
                {
                    self.overlay.mark(self.game, *w, *h, p, &settings.planner);
                }
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Game {
    fn drop(&mut self) {
        self.cancel();
        if self.active() {
            let _ = register(null_mut());
        }
        unsafe {
            UnhookWinEvent(self.hook);
        }
        TARGET.set(null_mut());
        self.job = None;
        self.requests = None;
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
    #[test]
    fn exact_game_identity() {
        for name in [
            "PathOfExileSteam.exe",
            "PathOfExile_x64Steam.exe",
            "PathOfExile.exe",
            "PathOfExile_x64.exe",
        ] {
            assert!(client(name, "Path of Exile 2"));
            assert!(!client(name, "Path of Exile"));
        }
        assert!(!client("fakePathOfExile.exe", "Path of Exile 2"));
    }
    #[test]
    fn shortcuts_do_not_repeat() {
        assert!(activation(Shortcut::Left, |k| matches!(
            k,
            VK_CONTROL | VK_MENU
        )));
        assert!(!activation(Shortcut::Left, |k| k == VK_CONTROL));
        assert!(!activation(Shortcut::Middle, |k| matches!(
            k,
            VK_CONTROL | VK_MENU
        )));
        assert!(!activation(Shortcut::Left, |k| matches!(
            k,
            VK_CONTROL | VK_MENU | VK_SHIFT
        )));
        let mut k = Keys::default();
        assert_eq!(k.keyboard(VK_F8, false, Shortcut::F8), Action::Start);
        assert_eq!(k.keyboard(VK_F8, false, Shortcut::F8), Action::None);
        assert_eq!(
            k.keyboard(VK_CONTROL, true, Shortcut::Left),
            Action::Release
        );
        assert_eq!(k.keyboard(VK_ESCAPE, false, Shortcut::Middle), Action::Hide);
        for key in [VK_W, VK_A, VK_S, VK_D] {
            assert_eq!(k.keyboard(key, false, Shortcut::Left), Action::Movement);
            assert_eq!(k.keyboard(key, true, Shortcut::Left), Action::None);
        }
        assert_eq!(k.keyboard(VK_SNAPSHOT, false, Shortcut::Left), Action::None);
        assert_eq!(
            Keys::mouse(RI_MOUSE_LEFT_BUTTON_UP, Shortcut::Left),
            Action::ClickUp
        );
        assert_eq!(Keys::mouse(0, Shortcut::Left), Action::None);
        assert_eq!(Keys::mouse(RI_MOUSE_WHEEL, Shortcut::Left), Action::Scroll);
        assert_eq!(k.keyboard(VK_SPACE, true, Shortcut::Left), Action::None);
        assert_eq!(
            Keys::mouse(RI_MOUSE_LEFT_BUTTON_DOWN, Shortcut::Left),
            Action::Start
        );
        assert_eq!(
            Keys::mouse(RI_MOUSE_LEFT_BUTTON_DOWN, Shortcut::Middle),
            Action::None
        );
        assert_eq!(
            Keys::mouse(RI_MOUSE_MIDDLE_BUTTON_DOWN, Shortcut::Middle),
            Action::Start
        );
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
            w!("RuneRunner capture test"),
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
        let mut game = Game::create(fixture).unwrap();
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
        game.cancel();
        assert_eq!(IsWindowVisible(game.overlay.hwnd), 0);
        drop(game);
        DestroyWindow(fixture);
    }
}
