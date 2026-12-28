//! The Win32 handles and unsafe calls stay on the tray thread.
mod details;
mod panel;
use crate::{
    game,
    market::{self, Currency, Market, Mode, Secondary, Unit},
    planner,
    settings::{Settings, Shortcut},
    updates::{self, Channel, Updates},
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
const CHECK: usize = 14;
const AUTO: usize = 15;
const STABLE: usize = 16;
const PREVIEW: usize = 17;
const NOTES: usize = 18;
const ALERTS: usize = 19;
const RESTORE_ALERT: usize = 9;
const SHOW_NOTES: u32 = WM_APP + 38;
const REMINDER: usize = 83;

fn updates_menu(parent: HMENU, checks: &Updates) -> Option<()> {
    let status = checks.status();
    let menu = submenu(parent, &format!("Updates · {status}"))?;
    let installed = wide(&format!("Installed v{}", updates::INSTALLED));
    unsafe {
        if AppendMenuW(menu, MF_GRAYED, 0, installed.as_ptr()) == 0
            || AppendMenuW(menu, MF_GRAYED, 0, wide(&status).as_ptr()) == 0
            || AppendMenuW(menu, MF_SEPARATOR, 0, null()) == 0
            || AppendMenuW(
                menu,
                if checks.checking() {
                    MF_GRAYED
                } else {
                    MF_STRING
                },
                CHECK,
                w!("Check now"),
            ) == 0
        {
            return None;
        }
    }
    add(
        menu,
        AUTO,
        checks.automatic(),
        "Check automatically · every 24 hours",
    )?;
    let channel = submenu(menu, "Channel")?;
    add(
        channel,
        STABLE,
        checks.channel() == Channel::Stable,
        "Stable",
    )?;
    add(
        channel,
        PREVIEW,
        checks.channel() == Channel::Preview,
        "Preview · includes stable releases",
    )?;
    add(menu, ALERTS, checks.alerts(), "Notify me about updates")?;
    if checks.published().is_some() {
        add(menu, NOTES, false, "View release notes…")?;
    }
    if checks.skipped() {
        add(menu, RESTORE_ALERT, false, "Undo skip for this version")?;
    }
    Some(())
}

#[test]
#[ignore = "native Windows menu handles"]
fn updates_submenu_controls() {
    let dir = std::env::temp_dir().join(format!("ec-menu-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut checks = Updates::open(&dir);
    for (auto, channel) in [(false, Channel::Stable), (true, Channel::Preview)] {
        checks.configure(auto, Some(channel)).unwrap();
        unsafe {
            let root = CreatePopupMenu();
            assert!(!root.is_null());
            updates_menu(root, &checks).unwrap();
            let menu = GetSubMenu(root, 0);
            assert_eq!(GetMenuItemID(menu, 3), CHECK as u32);
            assert_eq!(GetMenuItemID(menu, 4), AUTO as u32);
            assert_eq!(
                GetMenuState(menu, AUTO as u32, MF_BYCOMMAND) & MF_CHECKED != 0,
                auto
            );
            let channels = GetSubMenu(menu, 5);
            assert_eq!(GetMenuItemCount(channels), 2);
            for (id, kind) in [(STABLE, Channel::Stable), (PREVIEW, Channel::Preview)] {
                assert_eq!(
                    GetMenuState(channels, id as u32, MF_BYCOMMAND) & MF_CHECKED != 0,
                    kind == channel
                );
            }
            DestroyMenu(root);
        }
    }
    std::fs::remove_file(dir.join("updates.json")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

fn schedule_checks(hwnd: HWND, checks: &mut Updates, manual: bool) {
    checks.request(hwnd as isize, manual);
    // One long-lived tray timer, no polling thread between checks.
    unsafe {
        KillTimer(hwnd, updates::TIMER);
        if checks.automatic() {
            SetTimer(
                hwnd,
                updates::TIMER,
                checks.due_in().max(1) as u32 * 1000,
                None,
            );
        }
    }
}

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
const CONVERSIONS: usize = 84;
const SECONDARY: usize = 85;
const DISPLAY_UNITS: [(Unit, &str); 4] = [
    (Unit::Auto, "Automatic"),
    (Unit::Exalted, "Exalted Orbs"),
    (Unit::Divine, "Divine Orbs"),
    (Unit::Chaos, "Chaos Orbs"),
];
const SECONDARY_UNITS: [(Secondary, &str); 5] = [
    (Secondary::Auto, "Automatic"),
    (Secondary::One(Currency::Exalted), "Exalted Orbs"),
    (Secondary::One(Currency::Divine), "Divine Orbs"),
    (Secondary::One(Currency::Chaos), "Chaos Orbs"),
    (Secondary::Both, "Both other currencies"),
];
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
    for (i, (u, name)) in DISPLAY_UNITS.iter().enumerate() {
        add(unit, UNITS + i, *u == opts.unit, name)?;
    }
    add(menu, CONVERSIONS, opts.show_conversions, "Show conversions")?;
    let secondary = submenu(menu, "Secondary currency")?;
    for (i, &(choice, name)) in SECONDARY_UNITS.iter().enumerate() {
        add(secondary, SECONDARY + i, choice == opts.secondary, name)?;
        if !opts.allows_secondary(choice) {
            // SAFETY: this command was just appended to the owned submenu.
            unsafe {
                EnableMenuItem(secondary, (SECONDARY + i) as u32, MF_BYCOMMAND | MF_GRAYED);
            }
        }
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
        id if id >= SECONDARY => {
            let choice = SECONDARY_UNITS.get(id - SECONDARY)?.0;
            if !o.allows_secondary(choice) {
                return None;
            }
            o.secondary = choice;
        }
        CONVERSIONS => o.show_conversions = !o.show_conversions,
        id if id >= HIGHLIGHT => o.highlight = *FLOORS.get(id - HIGHLIGHT)?,
        LEAGUE => o.league = None,
        id if id > LEAGUE => o.league = Some(prices.leagues().get(id - LEAGUE - 1)?.clone()),
        id if id >= FLOOR => o.minimum = *FLOORS.get(id - FLOOR)?,
        id if id >= UNITS => {
            o.unit = DISPLAY_UNITS.get(id - UNITS)?.0;
            if matches!(o.secondary, Secondary::One(c) if Some(c) == o.unit.fixed()) {
                o.secondary = Secondary::Auto;
            }
        }
        id if id >= PRICING => {
            o.mode = *[Mode::Off, Mode::Cached, Mode::Online].get(id - PRICING)?
        }
        _ => return None,
    }
    Some(o)
}

#[test]
fn currency_choices_survive_restart_and_load_legacy_preferences() {
    let dir = std::env::temp_dir().join(format!("ec-currencies-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("market.json");
    std::fs::write(
        &file,
        r#"{"mode":"Cached","league":"Test","unit":"Divine","minimum":25,"highlight":250}"#,
    )
    .unwrap();
    let mut m = Market::open(dir.clone());
    assert_eq!(m.options.unit, Unit::Divine);
    assert!(m.options.show_conversions);
    assert_eq!(m.options.secondary, Secondary::Auto);
    for (i, (unit, _)) in DISPLAY_UNITS.iter().enumerate() {
        m.configure(market_change(&m, UNITS + i).unwrap()).unwrap();
        for (j, (choice, _)) in SECONDARY_UNITS.iter().enumerate() {
            let result = market_change(&m, SECONDARY + j);
            if matches!(choice,Secondary::One(c) if Some(*c)==unit.fixed()) {
                assert!(result.is_none());
                continue;
            }
            m.configure(result.unwrap()).unwrap();
            m.configure(market_change(&m, CONVERSIONS).unwrap())
                .unwrap();
            let mut reopened = Market::open(dir.clone());
            assert!(!reopened.options.show_conversions);
            assert!(market_change(&reopened, SECONDARY).is_none());
            reopened
                .configure(market_change(&reopened, CONVERSIONS).unwrap())
                .unwrap();
            m = Market::open(dir.clone());
            assert_eq!(m.options.unit, *unit);
            assert_eq!(m.options.secondary, *choice);
            assert!(m.options.show_conversions);
            assert_eq!(m.options.league.as_deref(), Some("Test"));
            assert_eq!(
                (m.options.mode, m.options.minimum, m.options.highlight),
                (Mode::Cached, 25, 250)
            );
        }
    }
    m.options.secondary = Secondary::One(Currency::Exalted);
    assert_eq!(
        market_change(&m, UNITS + 1).unwrap().secondary,
        Secondary::Auto
    );
    assert_eq!(market_change(&m, HIGHLIGHT + 8).unwrap().highlight, 500);
    assert_eq!(market_change(&m, FLOOR).unwrap().minimum, 0);
    assert!(market_change(&m, SECONDARY + SECONDARY_UNITS.len()).is_none());
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
#[ignore = "native Windows menu handles"]
fn currency_menu_controls() {
    let mut prices = Market::open(
        std::env::temp_dir().join(format!("ec-menu-currencies-{}", std::process::id())),
    );
    prices.options.unit = Unit::Chaos;
    prices.options.secondary = Secondary::Both;
    for enabled in [true, false] {
        prices.options.show_conversions = enabled;
        // SAFETY: this test creates and owns the entire popup tree on one thread.
        unsafe {
            let root = CreatePopupMenu();
            assert!(!root.is_null());
            market_menu(root, &prices).unwrap();
            let menu = GetSubMenu(root, 0);
            let primary = GetSubMenu(menu, 6);
            let secondary = GetSubMenu(menu, 8);
            assert_eq!(GetMenuItemCount(primary), 4);
            assert_eq!(GetMenuItemCount(secondary), 5);
            assert_eq!(
                GetMenuState(menu, CONVERSIONS as u32, MF_BYCOMMAND) & MF_CHECKED != 0,
                enabled
            );
            for (i, (unit, _)) in DISPLAY_UNITS.iter().enumerate() {
                let state = GetMenuState(primary, (UNITS + i) as u32, MF_BYCOMMAND);
                assert_ne!(state, u32::MAX);
                assert_eq!(state & MF_CHECKED != 0, *unit == Unit::Chaos);
            }
            for (i, (choice, _)) in SECONDARY_UNITS.iter().enumerate() {
                let state = GetMenuState(secondary, (SECONDARY + i) as u32, MF_BYCOMMAND);
                assert_ne!(state, u32::MAX);
                assert_eq!(state & MF_CHECKED != 0, *choice == Secondary::Both);
                assert_eq!(
                    state & MF_GRAYED != 0,
                    !enabled || *choice == Secondary::One(Currency::Chaos)
                );
            }
            DestroyMenu(root);
        }
    }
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
                if lp as u32 & 0xffff == NIN_BALLOONUSERCLICK {
                    PostMessageW(hwnd, SHOW_NOTES, 0, 0);
                } else if matches!(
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

fn alert_wait(delay: u64, game_visible: impl FnOnce() -> bool) -> Option<u32> {
    if delay > 0 {
        Some(delay.min(4 * 3600) as u32 * 1000)
    } else {
        game_visible().then_some(60_000)
    }
}

#[test]
fn live_game_defers_due_alerts_until_minimized_or_closed() {
    assert_eq!(alert_wait(0, || true), Some(60_000));
    assert_eq!(alert_wait(0, || false), None);
    assert_eq!(
        alert_wait(3600, || panic!("reminder still pending")),
        Some(3_600_000)
    );
}

impl Tray {
    fn notify(&self, checks: &mut Updates) {
        let hwnd = self.0.hWnd;
        unsafe {
            KillTimer(hwnd, REMINDER);
        }
        let Some(delay) = checks.alert_delay(updates::now()) else {
            return;
        };
        if let Some(wait) = alert_wait(delay, || game::running() || !game::focused().is_null()) {
            // Only a pending notification needs a wake-up. Never poll GitHub here.
            unsafe {
                SetTimer(hwnd, REMINDER, wait, None);
            }
            return;
        }
        let Some(v) = checks.available().cloned() else {
            return;
        };
        let mut data = self.0;
        data.uFlags = NIF_INFO | NIF_REALTIME;
        data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME | NIIF_NOSOUND;
        let title = wide("ExileChecker update available");
        let text = wide(&format!(
            "v{} → v{v}\nClick to read the release notes.",
            updates::INSTALLED
        ));
        if text.len() > data.szInfo.len() {
            return;
        }
        data.szInfoTitle[..title.len()].copy_from_slice(&title);
        data.szInfo[..text.len()].copy_from_slice(&text);
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } != 0 {
            let _ = checks.preference(updates::Choice::Announced(v));
        }
    }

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

    fn menu(&self, settings: &Settings, prices: &Market, checks: &Updates) -> io::Result<usize> {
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
                || updates_menu(menu, checks).is_none()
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
    let _capture_runtime = crate::capture::CaptureRuntime::new().map_err(io::Error::other)?;
    let tray = Tray::create()?;
    let mut app = crate::app::App::new(tray.0.hWnd, settings)?;
    let mut prices = Market::open(settings.dir.clone());
    let mut panel = panel::Panel::default();
    let mut checks = Updates::open(&settings.dir);
    let mut details = details::Details::default();
    schedule_checks(tray.0.hWnd, &mut checks, false);
    tray.notify(&mut checks);
    if settings.display.show_settings {
        panel.show(settings, &prices)?;
    }
    app.update_prices(&prices, settings);
    updates::download::install::ready()?;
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
            if !details.hwnd.is_null()
                && (WM_KEYFIRST..=WM_KEYLAST).contains(&msg.message)
                && (msg.hwnd == details.hwnd || IsChild(details.hwnd, msg.hwnd) != 0)
                && IsDialogMessageW(details.hwnd, &msg) != 0
            {
                continue;
            }
            if !panel.hwnd.is_null()
                && (WM_KEYFIRST..=WM_KEYLAST).contains(&msg.message)
                && (msg.hwnd == panel.hwnd || IsChild(panel.hwnd, msg.hwnd) != 0)
                && IsDialogMessageW(panel.hwnd, &msg) != 0
            {
                continue;
            }
            match msg.message {
                updates::download::PROGRESS
                    if !details.hwnd.is_null() && msg.hwnd == details.hwnd =>
                {
                    details.progress()
                }
                updates::READY => {
                    checks.collect();
                    tray.notify(&mut checks);
                }
                WM_TIMER if msg.hwnd == tray.0.hWnd && msg.wParam == REMINDER => {
                    tray.notify(&mut checks)
                }
                SHOW_NOTES if msg.hwnd == tray.0.hWnd => {
                    if let Err(e) = details.open(&checks) {
                        error(&e);
                    }
                }
                details::ACTION if !details.hwnd.is_null() && msg.hwnd == details.hwnd => {
                    if let Err(e) = details.choose(msg.wParam, &mut checks) {
                        error(&e);
                    }
                    tray.notify(&mut checks);
                }
                WM_TIMER if msg.hwnd == tray.0.hWnd && msg.wParam == updates::TIMER => {
                    checks.collect();
                    schedule_checks(tray.0.hWnd, &mut checks, false);
                }
                market::READY => {
                    if prices.collect() {
                        app.update_prices(&prices, settings);
                        panel.update(settings, &prices);
                    }
                }
                RESTORE => {
                    tray.add()?;
                    tray.notify(&mut checks);
                }
                SHOW_MENU | panel::CHOOSE if msg.hwnd == tray.0.hWnd || msg.hwnd == panel.hwnd => {
                    app.dismiss();
                    prices.collect();
                    let id = if msg.message == SHOW_MENU {
                        checks.collect();
                        tray.menu(settings, &prices, &checks)?
                    } else if msg.hwnd == panel.hwnd && !panel.hwnd.is_null() {
                        panel.choose(msg.wParam, settings, &prices)
                    } else {
                        0
                    };
                    match id {
                        NOTES => {
                            if let Err(e) = details.open(&checks) {
                                error(&e);
                            }
                        }
                        ALERTS | RESTORE_ALERT => {
                            let choice = if id == ALERTS {
                                updates::Choice::Toggle
                            } else {
                                updates::Choice::Restore
                            };
                            if let Err(e) = checks.preference(choice) {
                                error(&e);
                            }
                            tray.notify(&mut checks);
                        }
                        CHECK => schedule_checks(tray.0.hWnd, &mut checks, true),
                        AUTO | STABLE | PREVIEW => {
                            let channel = match id {
                                STABLE => Some(Channel::Stable),
                                PREVIEW => Some(Channel::Preview),
                                _ => None,
                            };
                            let auto = checks.automatic() ^ (id == AUTO);
                            if let Err(e) = checks.configure(auto, channel) {
                                error(&e);
                            } else {
                                schedule_checks(tray.0.hWnd, &mut checks, false);
                                tray.notify(&mut checks);
                            }
                        }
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
                                let refresh = id < UNITS || (LEAGUE..HIGHLIGHT).contains(&id);
                                if let Err(e) = prices.configure(options) {
                                    error(&e);
                                } else if refresh {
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
