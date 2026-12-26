//! Windows game identity and foreground notifications. Owned by the tray thread.
use std::{cell::Cell, io, ptr::null_mut};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::Threading::*,
        UI::{Accessibility::*, HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};
pub const FOCUS: u32 = WM_APP + 10;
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

pub fn is_game(hwnd: HWND) -> bool {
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

pub fn focused() -> HWND {
    let hwnd = unsafe { GetForegroundWindow() };
    if is_game(hwnd) { hwnd } else { null_mut() }
}

pub struct Monitor(HWINEVENTHOOK);
impl Monitor {
    pub fn new(tray: HWND) -> io::Result<Self> {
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
            TARGET.set(null_mut());
            return Err(io::Error::last_os_error());
        }

        Ok(Self(hook))
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe {
            UnhookWinEvent(self.0);
        }
        TARGET.set(null_mut());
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
