//! Modeless update details. Only a deliberate tray action opens this window.
use super::*;
use crate::updates::download::{Event, Job};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;

pub const ACTION: u32 = WM_APP + 39;
pub const LATER: usize = 101;
pub const SKIP: usize = 102;
const CLOSE: usize = 2;
const DOWNLOAD: usize = 104;
const STATUS: usize = 105;

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        match msg {
            WM_COMMAND if matches!(wp, LATER | SKIP | CLOSE | DOWNLOAD) => {
                PostMessageW(hwnd, ACTION, wp, 0);
                0
            }
            WM_CLOSE => {
                PostMessageW(hwnd, ACTION, CLOSE, 0);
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
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

#[derive(Default)]
pub struct Details {
    pub hwnd: HWND,
    font: HFONT,
    version: Option<semver::Version>,
    job: Option<Job>,
}

impl Details {
    pub fn open(&mut self, checks: &Updates) -> io::Result<()> {
        if self.job.is_none() {
            self.create(checks)?;
        }
        if !self.hwnd.is_null() {
            unsafe {
                ShowWindow(self.hwnd, SW_RESTORE);
                if IsWindowVisible(self.hwnd) == 0 {
                    ShowWindow(self.hwnd, SW_SHOW);
                }
                SetForegroundWindow(self.hwnd);
            }
        }
        Ok(())
    }

    fn create(&mut self, checks: &Updates) -> io::Result<()> {
        let Some((v, notes)) = checks.published() else {
            return Err(io::Error::other(
                "Release information unavailable. Check again from Updates.",
            ));
        };
        let next = checks.available().cloned();
        let package = checks.package();
        let signed = package.is_some();
        let saved = package.as_ref().is_some_and(|p| p.exists());
        let status = match package {
            Some(_) if saved => "Saved. The package will be checked again before installation.",
            Some(_) => "Download only. The app will not restart.",
            None => "No signed download for this release.",
        };
        let title = if next.is_some() {
            "Update available"
        } else {
            "Release notes"
        };
        let heading = format!(
            "Installed   v{}     ·     Published   v{v}",
            updates::INSTALLED
        );
        let mut window = Self::default();
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(null()),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
                lpszClassName: w!("ExileChecker.ReleaseNotes"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(io::Error::last_os_error());
            }
            let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let h = CreateWindowExW(
                WS_EX_CONTROLPARENT,
                class.lpszClassName,
                wide(&format!("ExileChecker  ·  {title}")).as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                540,
                400,
                null_mut(),
                null_mut(),
                class.hInstance,
                null(),
            );
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            window.hwnd = h;
            window.version = next;
            let dpi = GetDpiForWindow(h).max(96);
            let px = |n: i32| (n * dpi as i32 + 48) / 96;
            let mut r = RECT {
                right: px(536),
                bottom: px(392),
                ..Default::default()
            };
            AdjustWindowRectExForDpi(&mut r, style, 0, WS_EX_CONTROLPARENT, dpi);
            SetWindowPos(
                h,
                null_mut(),
                0,
                0,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            window.font = CreateFontW(
                -px(15),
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
            let body = if notes.is_empty() {
                "No release notes were provided."
            } else {
                notes
            };
            for (id, kind, caption, flags, x, y, width, height) in [
                (100, w!("STATIC"), heading.as_str(), 0, 16, 14, 504, 25),
                (
                    103,
                    w!("EDIT"),
                    body,
                    WS_TABSTOP
                        | WS_VSCROLL
                        | WS_BORDER
                        | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
                    16,
                    46,
                    504,
                    if window.version.is_some() { 234 } else { 282 },
                ),
                (STATUS, w!("STATIC"), status, 0, 16, 297, 344, 39),
                (
                    DOWNLOAD,
                    w!("BUTTON"),
                    if saved {
                        "Install and restart"
                    } else {
                        "Download"
                    },
                    WS_TABSTOP,
                    366,
                    292,
                    154,
                    32,
                ),
                (
                    LATER,
                    w!("BUTTON"),
                    "Remind me in 4 hours",
                    WS_TABSTOP,
                    16,
                    344,
                    185,
                    32,
                ),
                (
                    SKIP,
                    w!("BUTTON"),
                    "Skip this version",
                    WS_TABSTOP,
                    210,
                    344,
                    150,
                    32,
                ),
                (CLOSE, w!("BUTTON"), "Close", WS_TABSTOP, 410, 344, 110, 32),
            ] {
                if (window.version.is_none() && matches!(id, LATER | SKIP | STATUS | DOWNLOAD))
                    || (id == DOWNLOAD && !signed)
                {
                    continue;
                }
                let control = CreateWindowExW(
                    0,
                    kind,
                    wide(caption).as_ptr(),
                    WS_CHILD | WS_VISIBLE | flags,
                    px(x),
                    px(y),
                    px(width),
                    px(height),
                    h,
                    id as HMENU,
                    class.hInstance,
                    null(),
                );
                if control.is_null() {
                    return Err(io::Error::last_os_error());
                }
                SendMessageW(control, WM_SETFONT, window.font as usize, 1);
            }
        }
        *self = window;
        Ok(())
    }

    fn set_status(&self, message: &str, button: &str, enabled: bool) {
        unsafe {
            SetDlgItemTextW(self.hwnd, STATUS as i32, wide(message).as_ptr());
            SetDlgItemTextW(self.hwnd, DOWNLOAD as i32, wide(button).as_ptr());
            EnableWindow(GetDlgItem(self.hwnd, DOWNLOAD as i32), enabled.into());
            for id in [LATER, SKIP] {
                EnableWindow(GetDlgItem(self.hwnd, id as i32), self.job.is_none().into());
            }
        }
    }

    pub fn progress(&mut self) {
        while let Some(event) = self.job.as_ref().and_then(Job::next) {
            match event {
                Event::Progress(n) => {
                    self.set_status(&format!("Downloading · {n}%"), "Cancel download", true)
                }
                Event::Done(result) => {
                    self.job = None;
                    match result {
                        Ok(()) => self.set_status(
                            "Verified and saved. Install when ready.",
                            "Install and restart",
                            true,
                        ),
                        Err(message) => self.set_status(message, "Try again", true),
                    }
                }
            }
        }
    }

    pub fn choose(&mut self, id: usize, checks: &mut Updates) -> io::Result<()> {
        if id == DOWNLOAD {
            if let Some(job) = &self.job {
                job.cancel();
                self.set_status("Canceling…", "Cancel download", false);
            } else if let Some(package) = checks.package()
                && self.version.as_ref() == checks.available()
            {
                if package.exists() {
                    let prompt = wide(&format!(
                        "Install ExileChecker v{} and restart ExileChecker now?\n\nYour game will stay open. Settings will be kept.",
                        self.version.as_ref().unwrap()
                    ));
                    // SAFETY: this window owns the modal prompt and the text lives through the call.
                    if unsafe {
                        MessageBoxW(
                            self.hwnd,
                            prompt.as_ptr(),
                            w!("ExileChecker update"),
                            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                        )
                    } == IDYES
                    {
                        package.install()?;
                        unsafe {
                            PostQuitMessage(0);
                        }
                    }
                    return Ok(());
                }
                self.job = Some(package.start(self.hwnd as isize)?);
                self.set_status("Checking signature…", "Cancel download", true);
            } else {
                self.set_status("Release changed. Reopen release notes.", "Download", false);
            }
            return Ok(());
        }
        if self.job.is_some() && id != CLOSE {
            return Ok(());
        }
        if let Some(v) = self.version.as_ref()
            && checks.available() == Some(v)
        {
            match id {
                LATER => checks.preference(updates::Choice::Later(v.clone()))?,
                SKIP => checks.preference(updates::Choice::Skip(v.clone()))?,
                _ => {}
            }
        }
        *self = Self::default();
        Ok(())
    }
}

impl Drop for Details {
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
#[ignore = "native Windows release notes controls"]
fn release_notes_controls() {
    let dir = std::env::temp_dir().join(format!("ec-details-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("updates.json");
    let mut details = Details::default();
    for (version, bytes) in [
        ("9999.0.0", Some(5000u64)),
        ("9999.0.2", Some(5000u64)),
        ("9999.0.1", None),
        ("0.0.1", Some(5000)),
    ] {
        let data = serde_json::json!({"manual_only":true,"attempted":1,
            "latest":{"stable":version,"preview":version,"stable_bytes":bytes,"preview_bytes":bytes,"stable_notes":"New feature","preview_notes":"New feature"}});
        std::fs::write(&path, data.to_string()).unwrap();
        let mut checks = Updates::open(&dir);
        let saved = version == "9999.0.2";
        if saved {
            std::fs::create_dir_all(dir.join("updates/v9999.0.2")).unwrap();
        }
        details.create(&checks).unwrap();
        let available = checks.available().is_some();
        unsafe {
            let hwnd = details.hwnd;
            assert_eq!(IsWindowVisible(hwnd), 0);
            assert_eq!(
                !GetDlgItem(hwnd, DOWNLOAD as i32).is_null(),
                available && bytes.is_some()
            );
            if available && bytes.is_some() {
                let mut status = [0u16; 80];
                let n = GetDlgItemTextW(hwnd, DOWNLOAD as i32, status.as_mut_ptr(), 80);
                assert_eq!(
                    String::from_utf16_lossy(&status[..n as usize]),
                    if saved {
                        "Install and restart"
                    } else {
                        "Download"
                    }
                );
                details.set_status("Downloading · 42%", "Cancel download", true);
                let n = GetDlgItemTextW(hwnd, STATUS as i32, status.as_mut_ptr(), 80);
                assert!(String::from_utf16_lossy(&status[..n as usize]).contains("42%"));
                SendMessageW(GetDlgItem(hwnd, DOWNLOAD as i32), BM_CLICK, 0, 0);
                let mut msg = MSG::default();
                assert_ne!(PeekMessageW(&mut msg, hwnd, ACTION, ACTION, PM_REMOVE), 0);
                assert_eq!(msg.wParam, DOWNLOAD);
            }
            let mut buf = [0u16; 256];
            let n = GetDlgItemTextW(hwnd, 100, buf.as_mut_ptr(), 256);
            let header = String::from_utf16_lossy(&buf[..n as usize]);
            assert!(header.contains(updates::INSTALLED) && header.contains(version));
            assert_eq!(GetDlgItemTextW(hwnd, 103, buf.as_mut_ptr(), 256), 11);
            assert_eq!(
                GetWindowLongW(GetDlgItem(hwnd, 103), GWL_STYLE) & ES_READONLY,
                ES_READONLY
            );
            for id in [LATER, SKIP] {
                assert_eq!(!GetDlgItem(hwnd, id as i32).is_null(), available);
            }
            if available {
                SendMessageW(GetDlgItem(hwnd, SKIP as i32), BM_CLICK, 0, 0);
                let mut msg = MSG::default();
                assert_ne!(PeekMessageW(&mut msg, hwnd, ACTION, ACTION, PM_REMOVE), 0);
                assert_eq!(msg.wParam, SKIP);
                details.choose(msg.wParam, &mut checks).unwrap();
                assert!(Updates::open(&dir).skipped());
            } else {
                details.choose(CLOSE, &mut checks).unwrap();
            }
            assert_eq!(IsWindow(hwnd), 0);
        }
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir.join("updates/v9999.0.2")).unwrap();
    std::fs::remove_dir(dir.join("updates")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
