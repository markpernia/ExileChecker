//! Manual item copy only. No listener, clipboard writes, retry loop or history.
use crate::{game, item};
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{DataExchange::*, Memory::*},
    UI::WindowsAndMessaging::*,
};
pub const READ: usize = 80;
pub const HIDE: usize = 81;
const UNICODE_TEXT: u32 = 13;
const MAX_BYTES: usize = 65536;
const DEADLINE: Duration = Duration::from_millis(650);

#[derive(Default)]
pub struct Inspector {
    // Metadata only. PoE can finish copying before our C key-down is dispatched.
    control: Option<(u32, Instant)>,
    pending: Option<(u32, Instant)>,
    visible: bool,
}
impl Inspector {
    pub fn active(&self) -> bool {
        self.visible || self.pending.is_some()
    }
    pub fn control_down(&mut self) {
        self.control = Some((unsafe { GetClipboardSequenceNumber() }, Instant::now()));
    }
    pub fn control_up(&mut self) {
        self.control = None;
    }
    pub fn start(&mut self, tray: HWND) {
        let prior = self
            .control
            .take()
            .filter(|(_, t)| t.elapsed() <= DEADLINE)
            .map(|(seq, _)| seq)
            .unwrap_or_else(|| unsafe { GetClipboardSequenceNumber() });
        self.cancel(tray);
        if prior != 0 && unsafe { SetTimer(tray, READ, 120, None) } != 0 {
            self.pending = Some((prior, Instant::now()));
        }
    }
    pub fn cancel(&mut self, tray: HWND) -> bool {
        self.control = None;
        if !self.active() {
            return false;
        }
        self.pending = None;
        unsafe {
            KillTimer(tray, READ);
            KillTimer(tray, HIDE);
        }
        std::mem::take(&mut self.visible)
    }
    pub fn finish(&mut self, tray: HWND, target: HWND) -> Option<[String; 2]> {
        let (before, started) = self.pending?;
        // A message already in the queue can survive KillTimer.
        if started.elapsed() < Duration::from_millis(90) {
            return None;
        }
        self.pending = None;
        unsafe {
            KillTimer(tray, READ);
        }
        if started.elapsed() > DEADLINE || target.is_null() || game::focused() != target {
            return None;
        }
        let result = read_once(tray, target, before);
        if game::focused() != target || unsafe { SetTimer(tray, HIDE, 3200, None) } == 0 {
            return None;
        }
        self.visible = true;
        Some(result.unwrap_or_else(|| {
            [
                "No fresh item found".into(),
                "Hover an English item and press Ctrl+C again".into(),
            ]
        }))
    }
    pub fn expire(&mut self, tray: HWND) -> bool {
        unsafe {
            KillTimer(tray, HIDE);
        }
        std::mem::take(&mut self.visible)
    }
}
fn same_process(a: HWND, b: HWND) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    let (mut x, mut y) = (0, 0);
    unsafe {
        GetWindowThreadProcessId(a, &mut x);
        GetWindowThreadProcessId(b, &mut y);
    }
    x != 0 && x == y
}
fn fresh(before: u32, now: u32) -> bool {
    before != 0 && now != 0 && before != now
}
fn decode(words: &[u16]) -> Option<[String; 2]> {
    let end = words.iter().position(|&w| w == 0)?;
    let text = String::from_utf16(&words[..end]).ok()?;
    Some(item::parse(&text)?.summary())
}
struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
fn read_once(tray: HWND, target: HWND, before: u32) -> Option<[String; 2]> {
    // Check owner and sequence while the clipboard is locked against changes.
    // Unknown owners fail closed. Only request text from the foreground client.
    unsafe {
        if OpenClipboard(tray) == 0 {
            return None;
        }
        let _guard = Open;
        let seq = GetClipboardSequenceNumber();
        if !fresh(before, seq)
            || !same_process(target, GetClipboardOwner())
            || IsClipboardFormatAvailable(UNICODE_TEXT) == 0
            || GetForegroundWindow() != target
        {
            return None;
        }
        let handle = GetClipboardData(UNICODE_TEXT);
        if handle.is_null() {
            return None;
        }
        let words = copy_text(handle)?;
        drop(_guard);
        decode(&words)
    }
}

// SAFETY: caller keeps this HGLOBAL valid until the copy completes.
unsafe fn copy_text(handle: windows_sys::Win32::Foundation::HGLOBAL) -> Option<Vec<u16>> {
    unsafe {
        let size = GlobalSize(handle);
        if !(2..=MAX_BYTES).contains(&size) {
            return None;
        }
        let ptr = GlobalLock(handle).cast::<u16>();
        if ptr.is_null() {
            return None;
        }
        // Stop at the terminator. GlobalSize may include unused allocator padding.
        let mut words = Vec::new();
        for i in 0..size / 2 {
            let unit = ptr.add(i).read();
            words.push(unit);
            if unit == 0 {
                break;
            }
        }
        GlobalUnlock(handle);
        Some(words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    #[test]
    fn stale_and_foreign_guards() {
        assert!(!fresh(0, 7));
        assert!(!fresh(7, 0));
        assert!(!fresh(7, 7));
        assert!(fresh(7, 8));
        assert!(!same_process(null_mut(), null_mut()));
    }
    #[test]
    fn invalid_clipboard_text() {
        assert!(decode(&[0xd800, 0]).is_none());
        assert!(decode(&[65, 66]).is_none());
        assert!(decode(&[65, 66, 0]).is_none());
    }
    #[test]
    fn windows_global_memory_copy() {
        // Real movable Win32 memory, without touching the user's clipboard.
        let text = "Item Class: Stackable Currency\r\nRarity: Currency\r\nDivine Orb\r\n--------\r\nStack Size: 2/10\0trailing bytes";
        let data: Vec<_> = text.encode_utf16().collect();
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
            assert!(!handle.is_null());
            let p = GlobalLock(handle).cast::<u16>();
            assert!(!p.is_null());
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            GlobalUnlock(handle);
            let words = copy_text(handle).unwrap();
            windows_sys::Win32::Foundation::GlobalFree(handle);
            assert!(words.len() < data.len());
            assert_eq!(decode(&words).unwrap()[0], "2× Divine Orb");
            let huge = GlobalAlloc(GMEM_MOVEABLE, MAX_BYTES + 2);
            assert!(!huge.is_null());
            assert!(copy_text(huge).is_none());
            windows_sys::Win32::Foundation::GlobalFree(huge);
        }
    }
}
