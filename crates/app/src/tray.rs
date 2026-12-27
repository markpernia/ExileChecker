//! The Win32 handles and unsafe calls stay on the tray thread.
mod panel;
use crate::{
    game,
    market::{self, Market, Mode, Unit},
    planner,
    settings::{Settings, Shortcut},
};
use std::{
    io,
    ptr::{null, null_mut},
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const CLICK: u32 = WM_APP + 1;
const RESTORE: u32 = WM_APP + 2;
const SHOW_MENU: u32 = WM_APP + 3;
const LOG: usize = 1;
const ABOUT: usize = 2;
const EXIT: usize = 3;
const RELEASE: usize = 4;
const KEY: usize = 10;
const NAMES: usize = 5;
const CLEAR_TARGETS: usize = 6;
const DEFAULT_TARGETS: usize = 7;
const TARGET: usize = 100;

// Windows recursively destroys attached submenus with the parent.
fn submenu(parent: HMENU, title: &str) -> Option<HMENU> {
    unsafe {
        let child = CreatePopupMenu();
        if child.is_null() {
            return None;
        }
        if AppendMenuW(parent, MF_POPUP, child as usize, wide(title).as_ptr()) == 0 {
            DestroyMenu(child);
            return None;
        }
        Some(child)
    }
}
const PRICING: usize = 20;
const UNITS: usize = 24;
const FLOOR: usize = 28;
const LEAGUE: usize = 40;
const HIGHLIGHT: usize = 75;
const FLOORS: [u32; 9] = [0, 1, 5, 10, 25, 50, 100, 250, 500];
fn add(menu: HMENU, id: usize, checked: bool, title: &str) -> Option<()> {
    let flags = if checked { MF_CHECKED } else { MF_UNCHECKED };
    (unsafe { AppendMenuW(menu, flags, id, wide(title).as_ptr()) } != 0).then_some(())
}
fn market_menu(parent: HMENU, prices: &Market) -> Option<()> {
    let opts = &prices.options;
    let menu = submenu(parent, "Market prices")?;
    unsafe {
        if AppendMenuW(
            menu,
            MF_DISABLED | MF_GRAYED,
            0,
            wide(&prices.status()).as_ptr(),
        ) == 0
            || AppendMenuW(menu, MF_SEPARATOR, 0, null()) == 0
        {
            return None;
        }
    }
    for (i, (mode, name)) in [
        (Mode::Off, "Off"),
        (Mode::Cached, "Cached only"),
        (Mode::Online, "Online · poe.ninja"),
    ]
    .iter()
    .enumerate()
    {
        add(menu, PRICING + i, *mode == opts.mode, name)?;
    }
    let league = submenu(menu, "League")?;
    add(
        league,
        LEAGUE,
        opts.league.is_none(),
        "Current challenge league",
    )?;
    for (i, name) in prices.leagues().iter().enumerate() {
        add(
            league,
            LEAGUE + 1 + i,
            opts.league.as_ref() == Some(name),
            name,
        )?;
    }
    let unit = submenu(menu, "Display currency")?;
    for (i, (u, name)) in [
        (Unit::Auto, "Automatic"),
        (Unit::Exalted, "Exalted Orbs"),
        (Unit::Divine, "Divine Orbs"),
    ]
    .iter()
    .enumerate()
    {
        add(unit, UNITS + i, *u == opts.unit, name)?;
    }
    let minimum = submenu(menu, "Minimum reward value")?;
    for (i, n) in FLOORS.iter().enumerate() {
        let label = if *n == 0 {
            "No minimum".to_owned()
        } else {
            format!("{n} ex")
        };
        add(minimum, FLOOR + i, *n == opts.minimum, &label)?;
    }
    let highlight = submenu(menu, "High-value highlight")?;
    for (i, n) in FLOORS.iter().enumerate() {
        let label = if *n == 0 {
            "Off".to_owned()
        } else {
            format!("{n} ex")
        };
        add(highlight, HIGHLIGHT + i, *n == opts.highlight, &label)?;
    }
    Some(())
}
fn market_change(prices: &Market, id: usize) -> Option<market::Options> {
    let mut o = prices.options.clone();
    match id {
        id if id >= HIGHLIGHT => o.highlight = *FLOORS.get(id - HIGHLIGHT)?,
        LEAGUE => o.league = None,
        id if id > LEAGUE => o.league = Some(prices.leagues().get(id - LEAGUE - 1)?.clone()),
        id if id >= FLOOR => o.minimum = *FLOORS.get(id - FLOOR)?,
        id if id >= UNITS => o.unit = *[Unit::Auto, Unit::Exalted, Unit::Divine].get(id - UNITS)?,
        id if id >= PRICING => {
            o.mode = *[Mode::Off, Mode::Cached, Mode::Online].get(id - PRICING)?
        }
        _ => return None,
    }
    Some(o)
}
fn targets_menu(parent: HMENU, prefs: &planner::Preferences) -> Option<()> {
    let menu = submenu(parent, &format!("Chase targets ({})", prefs.targets.len()))?;
    unsafe {
        if AppendMenuW(menu, MF_STRING, DEFAULT_TARGETS, w!("Restore defaults")) == 0
            || AppendMenuW(menu, MF_STRING, CLEAR_TARGETS, w!("Clear all")) == 0
            || AppendMenuW(menu, MF_SEPARATOR, 0, null()) == 0
        {
            return None;
        }
    }
    let mut offset = 0;
    for group in planner::recipes().chunk_by(|a, b| a.category == b.category) {
        let count = group
            .iter()
            .filter(|r| prefs.targets.contains(&r.label))
            .count();
        let category = submenu(menu, &format!("{} ({count})", group[0].category))?;
        for chunk in group.chunks(18) {
            let bucket = if group.len() > 18 {
                let first = chunk.first()?.reward;
                let last = chunk.last()?.reward;
                let selected = chunk.iter().any(|r| prefs.targets.contains(&r.label));
                submenu(
                    category,
                    &format!("{}{}  –  {}", if selected { "★ " } else { "" }, first, last),
                )?
            } else {
                category
            };
            for r in chunk {
                let flags = if prefs.targets.contains(&r.label) {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                let title = wide(&format!(
                    "{}\t{} runes",
                    r.label.replace('&', "&&"),
                    r.slots
                ));
                if unsafe { AppendMenuW(bucket, flags, TARGET + offset, title.as_ptr()) } == 0 {
                    return None;
                }
                offset += 1;
            }
        }
    }
    Some(())
}
fn change(prefs: &planner::Preferences, id: usize) -> planner::Preferences {
    let mut new = prefs.clone();
    match id {
        NAMES => new.names_only = !new.names_only,
        DEFAULT_TARGETS => new.targets = planner::defaults(),
        CLEAR_TARGETS => new.targets.clear(),
        id if id >= TARGET => {
            if let Some(r) = planner::recipes().get(id - TARGET)
                && !new.targets.remove(&r.label)
            {
                new.targets.insert(r.label.clone());
            }
        }
        _ => {}
    }
    new
}
static TASKBAR: AtomicU32 = AtomicU32::new(0);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn error(e: &io::Error) {
    // SAFETY: Both strings are terminated and live through the modal call.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(&e.to_string()).as_ptr(),
            w!("ExileChecker"),
            MB_ICONERROR,
        );
    }
}

pub struct Instance(HANDLE);
impl Instance {
    pub fn acquire(name: &str) -> io::Result<Option<Self>> {
        let name = wide(name);
        // SAFETY: No custom security descriptor. The handle is owned until Drop.
        unsafe {
            let handle = CreateMutexW(null(), 0, name.as_ptr());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let existing = GetLastError() == ERROR_ALREADY_EXISTS;
            let guard = Self(handle);
            Ok((!existing).then_some(guard))
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

// Keep reentrant Win32 callbacks independent of application state.
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: User32 supplies the window and message parameters.
    unsafe {
        match msg {
            // Explorer can send callbacks directly to this procedure, bypassing
            // GetMessage. Defer the modal menu until the callback has returned.
            CLICK => {
                if matches!(
                    lp as u32 & 0xffff,
                    WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU
                ) {
                    PostMessageW(hwnd, SHOW_MENU, 0, 0);
                }
                0
            }
            WM_CLOSE => {
                PostQuitMessage(0);
                0
            }
            m if m != 0 && m == TASKBAR.load(Ordering::Relaxed) => {
                PostMessageW(hwnd, RESTORE, 0, 0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

// A monochrome diamond rune. Each mask row is one 16-bit scanline.
fn icon() -> io::Result<HICON> {
    let rows: [u16; 16] = [
        0x0180, 0x03c0, 0x07e0, 0x0db0, 0x1998, 0x318c, 0x6186, 0xc183, 0xc183, 0x6186, 0x318c,
        0x1998, 0x0db0, 0x07e0, 0x03c0, 0x0180,
    ];
    let xor = rows.map(u16::to_be);
    let and = xor.map(|r| !r);
    // SAFETY: Both masks contain 16 rows of 16 pixels at one bit per pixel.
    let h = unsafe {
        CreateIcon(
            null_mut(),
            16,
            16,
            1,
            1,
            and.as_ptr().cast(),
            xor.as_ptr().cast(),
        )
    };
    if h.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(h)
    }
}

struct Tray(NOTIFYICONDATAW);
impl Tray {
    fn create() -> io::Result<Self> {
        // SAFETY: The class and callback live for this process. A hidden top-level
        // window receives Explorer restart broadcasts without a visible taskbar entry.
        unsafe {
            let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
            if taskbar == 0 {
                return Err(io::Error::last_os_error());
            }
            TASKBAR.store(taskbar, Ordering::Relaxed);
            let cls = WNDCLASSW {
                hInstance: GetModuleHandleW(null()),
                lpszClassName: w!("ExileChecker.Tray"),
                lpfnWndProc: Some(procedure),
                ..Default::default()
            };
            if RegisterClassW(&cls) == 0 {
                return Err(io::Error::last_os_error());
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                cls.lpszClassName,
                w!("ExileChecker"),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                cls.hInstance,
                null(),
            );
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut tray = Self(NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
                uCallbackMessage: CLICK,
                ..Default::default()
            });
            tray.0.hIcon = icon()?;
            let tip = wide("ExileChecker · Game shortcuts");
            tray.0.szTip[..tip.len()].copy_from_slice(&tip);
            tray.add()?;
            Ok(tray)
        }
    }

    fn add(&self) -> io::Result<()> {
        // SAFETY: The icon and hidden owner window remain valid until Drop.
        if unsafe { Shell_NotifyIconW(NIM_ADD, &self.0) } == 0 {
            return Err(io::Error::other(
                "Windows could not add the ExileChecker tray icon.",
            ));
        }
        Ok(())
    }

    fn menu(&self, settings: &Settings, prices: &Market) -> io::Result<usize> {
        // SAFETY: The popup owns no application data and is destroyed after selection.
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut point = POINT::default();
            let check = if settings.diagnostics {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
            let status = if settings.display.runes_disabled && !settings.display.inspect_items {
                w!("ExileChecker  ·  Game shortcuts off")
            } else if game::running() {
                w!("ExileChecker  ·  PoE2 detected")
            } else {
                w!("ExileChecker  ·  Waiting for PoE2")
            };
            if AppendMenuW(menu, MF_DISABLED | MF_GRAYED, 0, status) == 0
                || AppendMenuW(menu, MF_SEPARATOR, 0, null()) == 0
                || AppendMenuW(menu, MF_STRING, panel::OPEN, w!("Settings…")) == 0
                || add(
                    menu,
                    panel::INSPECT,
                    settings.display.inspect_items,
                    panel::INSPECT_LABEL,
                )
                .is_none()
                || add(
                    menu,
                    panel::LIVE,
                    settings.display.live_asks,
                    panel::LIVE_LABEL,
                )
                .is_none()
                || add(
                    menu,
                    panel::RUNES,
                    !settings.display.runes_disabled,
                    "Enable Rune Assistant",
                )
                .is_none()
                || Shortcut::ALL.iter().enumerate().any(|(i, k)| {
                    let flags = if *k == settings.shortcut {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    };
                    AppendMenuW(menu, flags, KEY + i, wide(k.label()).as_ptr()) == 0
                })
                || AppendMenuW(menu, MF_SEPARATOR, 0, null()) == 0
                || AppendMenuW(
                    menu,
                    if settings.hide_on_release {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    },
                    RELEASE,
                    w!("Hide on Ctrl release"),
                ) == 0
                || targets_menu(menu, &settings.planner).is_none()
                || market_menu(menu, prices).is_none()
                || AppendMenuW(
                    menu,
                    if settings.planner.names_only {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    },
                    NAMES,
                    w!("Show rune names only"),
                ) == 0
                || AppendMenuW(menu, check, LOG, w!("Local diagnostics")) == 0
                || AppendMenuW(menu, MF_STRING, ABOUT, w!("About ExileChecker")) == 0
                || AppendMenuW(menu, MF_SEPARATOR, 0, null()) == 0
                || AppendMenuW(menu, MF_STRING, EXIT, w!("Exit")) == 0
                || GetCursorPos(&mut point) == 0
            {
                let e = io::Error::last_os_error();
                DestroyMenu(menu);
                return Err(e);
            }
            SetForegroundWindow(self.0.hWnd);
            let action = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                self.0.hWnd,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.0.hWnd, WM_NULL, 0, 0);
            Ok(action as usize)
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: This thread owns the window and icon. Detach from Explorer first.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.0);
            if !self.0.hIcon.is_null() {
                DestroyIcon(self.0.hIcon);
            }
            DestroyWindow(self.0.hWnd);
        }
    }
}

pub fn run(settings: &mut Settings) -> io::Result<()> {
    game::dpi();
    let tray = Tray::create()?;
    let mut app = crate::app::App::new(tray.0.hWnd, settings)?;
    let mut prices = Market::open(settings.dir.clone());
    let mut panel = panel::Panel::default();
    if settings.display.show_settings {
        panel.show(settings, &prices)?;
    }
    app.update_prices(&prices, settings);
    let mut msg = MSG::default();
    // SAFETY: GetMessage blocks on this thread's queue and initializes msg on success.
    unsafe {
        loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => return Err(io::Error::last_os_error()),
                0 => return Ok(()),
                _ => {}
            }
            app.handle(&msg, settings, &mut prices)?;
            if !panel.hwnd.is_null()
                && (WM_KEYFIRST..=WM_KEYLAST).contains(&msg.message)
                && (msg.hwnd == panel.hwnd || IsChild(panel.hwnd, msg.hwnd) != 0)
                && IsDialogMessageW(panel.hwnd, &msg) != 0
            {
                continue;
            }
            match msg.message {
                market::READY => {
                    if prices.collect() {
                        app.update_prices(&prices, settings);
                        panel.update(settings, &prices);
                    }
                }
                RESTORE => tray.add()?,
                SHOW_MENU | panel::CHOOSE if msg.hwnd == tray.0.hWnd || msg.hwnd == panel.hwnd => {
                    app.dismiss();
                    prices.collect();
                    let id = if msg.message == SHOW_MENU {
                        tray.menu(settings, &prices)?
                    } else if msg.hwnd == panel.hwnd && !panel.hwnd.is_null() {
                        panel.choose(msg.wParam, settings, &prices)
                    } else {
                        0
                    };
                    match id {
                        panel::OPEN => {
                            if let Err(e) = panel.show(settings, &prices) {
                                error(&e);
                            }
                        }
                        1000.. => {
                            if let Err(e) = panel::apply(settings, id) {
                                error(&e);
                            }
                        }
                        id if (PRICING..TARGET).contains(&id) => {
                            if let Some(options) = market_change(&prices, id) {
                                if let Err(e) = prices.configure(options) {
                                    error(&e);
                                } else {
                                    prices.request(tray.0.hWnd as isize);
                                }
                            }
                        }
                        id if (KEY..KEY + Shortcut::ALL.len()).contains(&id) => {
                            if let Err(e) =
                                settings.save(settings.diagnostics, Shortcut::ALL[id - KEY])
                            {
                                error(&e);
                            }
                        }
                        id @ (NAMES | DEFAULT_TARGETS | CLEAR_TARGETS | TARGET..) => {
                            if let Err(e) = settings.update_planner(change(&settings.planner, id)) {
                                error(&e);
                            }
                        }
                        RELEASE => {
                            if let Err(e) = settings.toggle_release() {
                                error(&e);
                            }
                        }
                        LOG => {
                            if let Err(e) = settings.toggle().and_then(|_| settings.log("enabled"))
                            {
                                error(&e);
                            }
                        }
                        ABOUT => {
                            let text = wide(concat!(
                                "ExileChecker  ",
                                env!("CARGO_PKG_VERSION"),
                                "\n\nActivate again to refresh. Esc dismisses the overlay. A gold diamond marks a pinned list.\n\nRecipe and rune data from PathOfExpedition2, © 2026 iulian.icb, MIT license. Optional pricing from poe.ninja. Game assets belong to their owners.\n\n",
                                include_str!("../../../REFERENCE-LICENSE.txt")
                            ));
                            MessageBoxW(
                                if IsWindowVisible(panel.hwnd) != 0 {
                                    panel.hwnd
                                } else {
                                    tray.0.hWnd
                                },
                                text.as_ptr(),
                                w!("About ExileChecker"),
                                MB_ICONINFORMATION,
                            );
                        }
                        EXIT => return Ok(()),
                        _ => {}
                    }
                    prices.collect();
                    panel.update(settings, &prices);
                    app.configure(settings)?;
                    app.update_prices(&prices, settings);
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

#[test]
fn duplicate_instance_is_rejected_until_guard_drops() {
    let name = format!("Local\\ExileChecker.Test.{}", std::process::id());
    let first = Instance::acquire(&name).unwrap().unwrap();
    assert!(Instance::acquire(&name).unwrap().is_none());
    drop(first);
    assert!(Instance::acquire(&name).unwrap().is_some());
}

#[test]
fn target_menu_actions_persist_without_affecting_shortcuts() {
    let dir = std::env::temp_dir().join(format!("rr-planner-{}", std::process::id()));
    let mut s = Settings::load(dir.clone()).unwrap();
    s.save(false, Shortcut::F8).unwrap();
    for id in [CLEAR_TARGETS, TARGET, NAMES, DEFAULT_TARGETS, TARGET + 322] {
        let prefs = change(&s.planner, id);
        s.update_planner(prefs.clone()).unwrap();
        let saved = Settings::load(dir.clone()).unwrap();
        assert_eq!(saved.planner, prefs);
        assert_eq!(saved.shortcut, Shortcut::F8);
    }
    let menu = unsafe { CreatePopupMenu() };
    assert!(targets_menu(menu, &s.planner).is_some());
    unsafe {
        DestroyMenu(menu);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
