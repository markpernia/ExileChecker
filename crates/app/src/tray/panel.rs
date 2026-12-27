//! Modeless native settings. Choices are committed one at a time by the tray loop.
use super::*;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::{Graphics::Gdi::*, System::Registry::*, UI::HiDpi::*};
pub const OPEN: usize = 8;
pub const CHOOSE: u32 = WM_APP + 37;
const BASE: usize = 1000;
const STARTUP: usize = BASE;
pub(super) const RUNES: usize = BASE + 3;
pub(super) const INSPECT: usize = BASE + 4;
pub(super) const LIVE: usize = BASE + 5;
const RESET_INSPECTOR: usize = BASE + 6;
pub(super) const LIVE_LABEL: &str = "Live asks · send equipment filters to PoE Trade on Ctrl+C";
pub(super) const INSPECT_LABEL: &str = "Item Inspector · read copied item on Ctrl+C";
const SHOW: usize = BASE + 1;
const MINIMIZE: usize = BASE + 2;
const RUN: windows_sys::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE: windows_sys::core::PCWSTR = w!("ExileChecker");

fn startup() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            VALUE,
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0
    }
}
fn toggle_startup() -> io::Result<()> {
    // Only the explicit Windows sign-in command writes this per-user value.
    let result = unsafe {
        if startup() {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, VALUE)
        } else {
            let path = std::env::current_exe()?;
            let cmd: Vec<u16> = std::iter::once(34)
                .chain(path.as_os_str().encode_wide())
                .chain([34, 0])
                .collect();
            if cmd.len() > 260 {
                return Err(io::Error::other("Startup path exceeds 260 characters"));
            }
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                VALUE,
                REG_SZ,
                cmd.as_ptr().cast(),
                (cmd.len() * 2) as u32,
            )
        }
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result as i32))
    }
}
const PIN: &[&str] = &["Ctrl + F9", "Ctrl + F10", "Disabled"];
const DISMISS: &[&str] = &["Esc", "Esc or Ctrl + F11", "Esc or Ctrl + End"];
const SCALE: &[&str] = &["100%", "85%", "95%", "110%", "125%"];
const OPACITY: &[&str] = &["93%", "100%", "85%", "75%"];
const POSITION: &[&str] = &["Automatic", "Prefer right", "Prefer left"];
const DANGER: &[&str] = &["Warn at 80%", "Warn at 60%", "Warn at 100%", "Hide danger"];
const LANGUAGE: &[&str] = &["English", "Español"];
fn choices(menu: HMENU, title: &str, group: usize, index: usize, items: &[&str]) -> Option<()> {
    let child = submenu(menu, title)?;
    for (i, s) in items.iter().enumerate() {
        add(child, BASE + group * 10 + i, index == i, s)?;
    }
    Some(())
}
fn populate(menu: HMENU, index: usize, s: &Settings, m: &Market) -> Option<()> {
    let u = s.display;
    match index {
        0 => {
            add(menu, RUNES, !u.runes_disabled, "Enable Rune Assistant")?;
            add(menu, INSPECT, u.inspect_items, INSPECT_LABEL)?;
            add(menu, STARTUP, startup(), "Launch at Windows sign-in")?;
            add(menu, SHOW, u.show_settings, "Open settings at launch")?;
            add(menu, MINIMIZE, !u.minimize, "Minimize to tray")?;
            choices(menu, "Overlay language", 1, u.language, LANGUAGE)?;
        }
        1 => {
            let activation = submenu(menu, "Activate or refresh")?;
            for (i, k) in Shortcut::ALL.iter().enumerate() {
                add(activation, KEY + i, s.shortcut == *k, k.label())?;
            }
            choices(menu, "Pin current list", 2, u.pin_key, PIN)?;
            choices(menu, "Dismiss", 3, u.dismiss_key, DISMISS)?;
            choices(
                menu,
                "Opening delay",
                9,
                u.timing,
                &["425 ms (default)", "100 ms", "250 ms", "600 ms"],
            )?;
            add(menu, RELEASE, s.hide_on_release, "Hide on Ctrl release")?;
        }
        2 => {
            choices(menu, "Opacity", 4, u.opacity, OPACITY)?;
            choices(menu, "Scale", 5, u.scale, SCALE)?;
            choices(menu, "Rune card position", 6, u.position, POSITION)?;
            add(
                menu,
                RESET_INSPECTOR,
                false,
                "Reset Item Inspector position",
            )?;
            add(menu, NAMES, s.planner.names_only, "Show rune names only")?;
        }
        3 => {
            targets_menu(menu, &s.planner)?;
            add(
                menu,
                1080,
                u.detailed,
                "Detailed planner instead of value tiers",
            )?;
            choices(menu, "Danger indicator", 7, u.danger, DANGER)?;
        }
        4 => market_menu(menu, m)?,
        5 => {
            add(menu, INSPECT, u.inspect_items, INSPECT_LABEL)?;
            add(menu, LIVE, u.live_asks, LIVE_LABEL)?;
            add(
                menu,
                PRICING,
                m.options.mode == Mode::Off,
                "Offline · prices off",
            )?;
            add(
                menu,
                PRICING + 1,
                m.options.mode == Mode::Cached,
                "Offline · cached prices",
            )?;
            add(menu, LOG, s.diagnostics, "Local diagnostics")?;
        }
        _ => return None,
    }
    Some(())
}
pub fn apply(s: &mut Settings, id: usize) -> io::Result<()> {
    let mut u = s.display;
    let v = id % 10;
    match id {
        RUNES => u.runes_disabled = !u.runes_disabled,
        INSPECT => u.inspect_items = !u.inspect_items,
        LIVE => u.live_asks = !u.live_asks,
        RESET_INSPECTOR => u.inspector_origin = None,
        STARTUP => return toggle_startup(),
        SHOW => u.show_settings = !u.show_settings,
        MINIMIZE => u.minimize = !u.minimize,
        1010..=1011 => u.language = v,
        1020..=1022 => u.pin_key = v,
        1030..=1032 => u.dismiss_key = v,
        1040..=1043 => u.opacity = v,
        1050..=1054 => u.scale = v,
        1060..=1062 => u.position = v,
        1070..=1073 => u.danger = v,
        1080 => u.detailed = !u.detailed,
        1090..=1093 => u.timing = v,
        _ => return Ok(()),
    }
    u.save(&s.dir)?;
    s.display = u;
    Ok(())
}
const GROUPS: [&str; 7] = [
    "General",
    "Hotkeys",
    "Overlay",
    "Recommendations",
    "Market prices",
    "Privacy",
    "About",
];
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        match msg {
            WM_COMMAND => {
                let id = wp & 0xffff;
                if (100..107).contains(&id) && wp >> 16 == 0 {
                    PostMessageW(hwnd, CHOOSE, id - 100, 0);
                } else if id == 2 {
                    ShowWindow(hwnd, SW_HIDE);
                }
                0
            }
            WM_CLOSE => {
                ShowWindow(hwnd, SW_HIDE);
                0
            }
            WM_SIZE
                if wp == SIZE_MINIMIZED as usize && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 =>
            {
                ShowWindow(hwnd, SW_HIDE);
                0
            }
            WM_DPICHANGED if lp != 0 => {
                let r = &*(lp as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                PostMessageW(hwnd, CHOOSE, 99, 0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
#[derive(Default)]
pub struct Panel {
    pub hwnd: HWND,
    font: HFONT,
    dpi: u32,
}
impl Panel {
    pub fn show(&mut self, s: &Settings, m: &Market) -> io::Result<()> {
        unsafe {
            if self.hwnd.is_null() {
                let cls = WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    hInstance: GetModuleHandleW(null()),
                    hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                    hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
                    lpszClassName: w!("ExileChecker.Settings"),
                    ..Default::default()
                };
                if RegisterClassW(&cls) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                    return Err(io::Error::last_os_error());
                }
                self.hwnd = CreateWindowExW(
                    WS_EX_CONTROLPARENT,
                    cls.lpszClassName,
                    w!("ExileChecker  ·  Settings"),
                    WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                    CW_USEDEFAULT,
                    CW_USEDEFAULT,
                    520,
                    380,
                    null_mut(),
                    null_mut(),
                    cls.hInstance,
                    null(),
                );
                if self.hwnd.is_null() {
                    return Err(io::Error::last_os_error());
                }
                for (i, name) in GROUPS.iter().enumerate() {
                    for (id, kind, style) in [
                        (100 + i, w!("BUTTON"), WS_TABSTOP),
                        (200 + i, w!("STATIC"), 0),
                    ] {
                        let h = CreateWindowExW(
                            0,
                            kind,
                            wide(name).as_ptr(),
                            WS_CHILD | WS_VISIBLE | style,
                            0,
                            0,
                            0,
                            0,
                            self.hwnd,
                            id as HMENU,
                            cls.hInstance,
                            null(),
                        );
                        if h.is_null() {
                            return Err(io::Error::last_os_error());
                        }
                    }
                }
            }
            self.update(s, m);
            ShowWindow(self.hwnd, SW_RESTORE);
            SetForegroundWindow(self.hwnd);
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(GetDlgItem(self.hwnd, 100));
        }
        Ok(())
    }
    pub fn update(&mut self, s: &Settings, m: &Market) {
        let h = self.hwnd;
        if h.is_null() {
            return;
        }
        let u = s.display;
        unsafe {
            SetWindowLongPtrW(h, GWLP_USERDATA, u.minimize as isize);
            let dpi = GetDpiForWindow(h).max(96);
            if dpi != self.dpi {
                self.dpi = dpi;
                let px = |v: i32| v * dpi as i32 / 96;
                let mut r = RECT {
                    left: 0,
                    top: 0,
                    right: px(540),
                    bottom: px(364),
                };
                AdjustWindowRectExForDpi(
                    &mut r,
                    WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                    0,
                    WS_EX_CONTROLPARENT,
                    dpi,
                );
                SetWindowPos(
                    h,
                    null_mut(),
                    0,
                    0,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let font = CreateFontW(
                    -px(14),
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
                    w!("Segoe UI"),
                );
                for i in 0..7 {
                    for (id, x, w) in [(100 + i, 16, 154), (200 + i, 186, 344)] {
                        let child = GetDlgItem(h, id);
                        SendMessageW(child, WM_SETFONT, font as usize, 1);
                        MoveWindow(child, px(x), px(16 + 48 * i), px(w), px(39), 1);
                    }
                }
                if !self.font.is_null() {
                    DeleteObject(self.font);
                }
                self.font = font;
            }
            let summaries = [
                format!(
                    "{}  ·  {}\n{} overlay",
                    if startup() {
                        "Launch at sign-in"
                    } else {
                        "Manual launch"
                    },
                    if u.show_settings {
                        "Open settings"
                    } else {
                        "Start in tray"
                    },
                    LANGUAGE[u.language]
                ),
                if u.runes_disabled {
                    if u.inspect_items {
                        "Item Inspector · Ctrl + C\nRune Assistant off"
                    } else {
                        "Shortcuts off\nEnable in General"
                    }
                    .into()
                } else {
                    format!(
                        "{} to scan\nPin {}  ·  {}",
                        s.shortcut.label(),
                        PIN[u.pin_key],
                        DISMISS[u.dismiss_key]
                    )
                },
                format!(
                    "{} opacity  ·  {} scale  ·  {}\n{}",
                    OPACITY[u.opacity],
                    SCALE[u.scale],
                    POSITION[u.position],
                    if s.hide_on_release {
                        "Hide on Ctrl release"
                    } else {
                        "Follow the list"
                    }
                ),
                format!(
                    "{} targets  ·  {}\n{}",
                    s.planner.targets.len(),
                    DANGER[u.danger],
                    if s.planner.names_only {
                        "Rune names only"
                    } else if u.detailed {
                        "Detailed planner"
                    } else {
                        "Value tiers"
                    }
                ),
                format!(
                    "{}\n{:?} currency  ·  {} ex minimum",
                    m.status(),
                    m.options.unit,
                    m.options.minimum
                ),
                format!(
                    "{:?} pricing  ·  Diagnostics {}\nItem clipboard reading {}",
                    m.options.mode,
                    if s.diagnostics { "on" } else { "off" },
                    if u.inspect_items {
                        "on · Ctrl + C"
                    } else {
                        "off"
                    }
                ),
                format!(
                    "ExileChecker {}\nCredits and licenses",
                    env!("CARGO_PKG_VERSION")
                ),
            ];
            for (i, text) in summaries.iter().enumerate() {
                SetDlgItemTextW(h, 200 + i as i32, wide(text).as_ptr());
            }
        }
    }
    pub fn choose(&self, i: usize, s: &Settings, m: &Market) -> usize {
        if i == 6 {
            return ABOUT;
        }
        if i >= 6 {
            return 0;
        }
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return 0;
            }
            let mut r = RECT::default();
            let id = if populate(menu, i, s, m).is_some()
                && GetWindowRect(GetDlgItem(self.hwnd, 100 + i as i32), &mut r) != 0
            {
                TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    r.right,
                    r.top,
                    0,
                    self.hwnd,
                    null(),
                ) as usize
            } else {
                0
            };
            DestroyMenu(menu);
            id
        }
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
    }
}

#[test]
fn feature_toggle_preserves_previous_preferences() {
    let dir = std::env::temp_dir().join(format!("rr-feature-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("display.json");
    std::fs::write(&path, br#"{"scale":4,"pin_key":1,"detailed":true}"#).unwrap();
    let mut s = Settings::load(dir.clone()).unwrap();
    assert!(!s.display.runes_disabled);
    assert!(s.display.detailed);
    assert_eq!(s.display.percent(), 125);
    let old = s.display;
    assert_eq!(old.inspector_origin, None);
    s.display.inspector_origin = Some([31000, 9000]);
    apply(&mut s, RESET_INSPECTOR).unwrap();
    assert_eq!(Settings::load(dir.clone()).unwrap().display, old);
    assert!(!old.inspect_items);
    assert!(!old.live_asks);
    apply(&mut s, LIVE).unwrap();
    assert!(Settings::load(dir.clone()).unwrap().display.live_asks);
    apply(&mut s, LIVE).unwrap();
    apply(&mut s, INSPECT).unwrap();
    assert!(Settings::load(dir.clone()).unwrap().display.inspect_items);
    apply(&mut s, INSPECT).unwrap();
    s.save(false, Shortcut::F8).unwrap();
    apply(&mut s, RUNES).unwrap();
    let mut restored = Settings::load(dir.clone()).unwrap();
    assert!(restored.display.runes_disabled);
    assert_eq!(restored.shortcut, Shortcut::F8);
    apply(&mut restored, RUNES).unwrap();
    assert_eq!(Settings::load(dir.clone()).unwrap().display, old);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(dir.join("settings.toml")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
#[ignore = "interactive Windows desktop"]
fn native_preferences() {
    crate::game::dpi();
    let dir = std::env::temp_dir().join(format!("rr-ui-{}", std::process::id()));
    let mut s = Settings::load(dir.clone()).unwrap();
    let m = Market::open(dir.clone());
    let mut panel = Panel::default();
    panel.show(&s, &m).unwrap();
    unsafe {
        assert_ne!(IsWindowVisible(panel.hwnd), 0);
        apply(&mut s, RUNES).unwrap();
        let mut app = crate::app::App::new(panel.hwnd, &s).unwrap();
        for disabled in [true, false, true, false] {
            if s.display.runes_disabled != disabled {
                apply(&mut s, RUNES).unwrap();
                app.configure(&s).unwrap();
            }
            assert_eq!(app.monitoring(), !disabled);
            let general = CreatePopupMenu();
            populate(general, 0, &s, &m).unwrap();
            let state = GetMenuState(general, RUNES as u32, MF_BYCOMMAND);
            assert_ne!(state, u32::MAX);
            assert_eq!(state & MF_CHECKED != 0, !disabled);
            DestroyMenu(general);
        }
        for id in [INSPECT, RUNES, INSPECT, RUNES] {
            apply(&mut s, id).unwrap();
            app.configure(&s).unwrap();
            assert_eq!(
                app.monitoring(),
                s.display.inspect_items || !s.display.runes_disabled
            );
            let privacy = CreatePopupMenu();
            populate(privacy, 5, &s, &m).unwrap();
            let state = GetMenuState(privacy, INSPECT as u32, MF_BYCOMMAND);
            assert_ne!(state, u32::MAX);
            assert_eq!(state & MF_CHECKED != 0, s.display.inspect_items);
            DestroyMenu(privacy);
        }
        drop(app);
        for i in 0..6 {
            let menu = CreatePopupMenu();
            assert!(populate(menu, i, &s, &m).is_some());
            assert!(GetMenuItemCount(menu) > 0);
            DestroyMenu(menu);
        }
        apply(&mut s, 1054).unwrap();
        panel.update(&s, &m);
        assert_eq!(Settings::load(dir.clone()).unwrap().display.percent(), 125);
        SendMessageW(GetDlgItem(panel.hwnd, 102), BM_CLICK, 0, 0);
        let mut msg = MSG::default();
        assert_ne!(
            PeekMessageW(&mut msg, panel.hwnd, CHOOSE, CHOOSE, PM_REMOVE),
            0
        );
        assert_eq!(msg.wParam, 2);
        SendMessageW(panel.hwnd, WM_CLOSE, 0, 0);
        assert_eq!(IsWindowVisible(panel.hwnd), 0);
    }
    std::fs::remove_file(dir.join("display.json")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
