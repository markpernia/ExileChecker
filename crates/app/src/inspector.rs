//! Manual item copy only. Wait briefly for metadata, then read text at most once.
use crate::{
    game, item,
    market::{Lookup, Market},
    overlay::Inspection,
};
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
const WAIT: Duration = Duration::from_millis(360);

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Unchanged,
    Busy,
    Foreign,
    NotText,
    Invalid,
    Unsupported,
}
impl Failure {
    fn wait(&self, elapsed: Duration) -> bool {
        elapsed < WAIT && matches!(self, Self::Busy | Self::Unchanged)
    }
    fn banner(self) -> [String; 2] {
        let (label, hint) = match self {
            Self::Unchanged => (
                "Clipboard unchanged",
                "Release Ctrl, hover the item and press Ctrl+C",
            ),
            Self::Busy => ("Clipboard busy", "Press Ctrl+C again"),
            Self::Foreign => (
                "Copy belongs to another app",
                "Check clipboard tools and copy again in PoE 2",
            ),
            Self::NotText => (
                "No item text copied",
                "Hover an inventory item and press Ctrl+C",
            ),
            Self::Invalid => ("Unreadable clipboard text", "Copy one item at a time"),
            Self::Unsupported => (
                "Item format not recognized",
                "Try an English item in your inventory",
            ),
        };
        [label.into(), hint.into()]
    }
}

#[derive(Default)]
pub struct Inspector {
    // Metadata only. PoE can finish copying before our C key-down is dispatched.
    control: Option<(u32, Instant)>,
    pending: Option<(u32, Instant)>,
    visible: bool,
    current: Option<Lookup>,
    live: crate::trade::live::Live,
    editor: Option<crate::trade::editor::Editor>,
}
impl Inspector {
    pub fn disable_live(&mut self) {
        self.live.disable();
    }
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
        if unsafe { SetTimer(tray, READ, 60, None) } != 0 {
            self.pending = Some((prior, Instant::now()));
        }
    }
    pub fn cancel(&mut self, tray: HWND) -> bool {
        self.editor = None;
        self.live.clear();
        self.control = None;
        self.current = None;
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
    pub fn refreshed(&self, prices: &Market) -> Option<Inspection> {
        let item = self.current.as_ref()?;
        let mut card = Inspection::new(
            item,
            prices.item_lines(item, crate::market::now()),
            prices,
            &self.live.snapshot,
        );
        card.editor = self.editor.clone();
        Some(card)
    }
    pub fn editing(&self) -> bool {
        self.editor.is_some()
    }
    pub fn toggle(&mut self, tray: HWND, prices: &Market, live: bool) {
        if self.editor.take().is_some() {
            unsafe {
                SetTimer(tray, HIDE, 11000, None);
            }
        } else if self.visible
            && prices.trade_league().is_some()
            && let Some(s) = self.current.as_ref().and_then(|i| i.trade.as_ref())
        {
            self.editor = Some(crate::trade::editor::Editor::new(s, live));
            unsafe {
                KillTimer(tray, HIDE);
            }
        }
    }
    pub fn click(&mut self, tray: HWND, prices: &Market, x: f32, y: f32, fast: bool) -> bool {
        use crate::trade::editor::Event;
        let (Some(editor), Some(league), Some(item)) =
            (&mut self.editor, prices.trade_league(), &mut self.current)
        else {
            return false;
        };
        match editor.click(x, y, fast) {
            Event::Edit => return false,
            Event::Cancel => {}
            Event::Search => {
                if !editor.live {
                    match editor.search.open(league, false) {
                        Some(true) => return true,
                        Some(false) => editor.warning = "Could not open browser".into(),
                        None => {
                            editor.warning = "Search link too long · Select fewer modifiers".into()
                        }
                    }
                    return false;
                }
                if let Some(reason) = self.live.wait_reason(&editor.search, league) {
                    editor.warning = reason;
                    return false;
                }
                self.live.start(tray, &editor.search, league);
                item.trade = Some(editor.search.clone());
            }
        }
        self.editor = None;
        unsafe {
            SetTimer(tray, HIDE, 18000, None);
        }
        false
    }
    pub fn trade_ready(&mut self, tray: HWND) -> bool {
        if self.live.collect() && self.visible && self.current.is_some() && !self.editing() {
            unsafe {
                SetTimer(tray, HIDE, 11000, None);
            }
            return true;
        }
        false
    }
    pub fn compare(&self, prices: &Market, broad: bool) -> Option<bool> {
        if !self.visible {
            return None;
        }
        let search = self.current.as_ref()?.trade.as_ref()?;
        if broad && !search.can_broaden() {
            return None;
        }
        Some(search.open(prices.trade_league()?, broad).unwrap_or(false))
    }
    pub fn finish(
        &mut self,
        tray: HWND,
        target: HWND,
        prices: &mut Market,
        live: bool,
    ) -> Option<Inspection> {
        let (before, started) = self.pending?;
        // A message already in the queue can survive KillTimer.
        let elapsed = started.elapsed();
        if elapsed < Duration::from_millis(40) {
            return None;
        }
        if elapsed > DEADLINE || target.is_null() || game::focused() != target {
            self.cancel(tray);
            return None;
        }
        let result = read_once(tray, target, before);
        // Only failures before GetClipboardData may keep this timer armed.
        if result.as_ref().is_err_and(|e| e.wait(elapsed)) {
            return None;
        }
        self.pending = None;
        unsafe {
            KillTimer(tray, READ);
        }
        if game::focused() != target || unsafe { SetTimer(tray, HIDE, 5500, None) } == 0 {
            return None;
        }
        self.visible = true;
        Some(match result {
            Ok(item) => {
                let lines = prices.inspect(tray as isize, &item);
                if live {
                    prices.request_ask_rates(tray as isize, &item);
                }
                if live
                    && let Some(search) = &item.trade
                    && let Some(league) = prices.trade_league()
                {
                    self.live.start(tray, search, league);
                    unsafe {
                        SetTimer(tray, HIDE, 18000, None);
                    }
                }
                let panel = Inspection::new(&item, lines, prices, &self.live.snapshot);
                self.current = Some(item);
                panel
            }
            Err(error) => Inspection::notice(error.banner()),
        })
    }
    pub fn expire(&mut self, tray: HWND) -> bool {
        if self.editing() {
            return false;
        }
        self.live.clear();
        self.current = None;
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
fn decode(words: &[u16]) -> Option<Lookup> {
    let end = words.iter().position(|&w| w == 0)?;
    let text = String::from_utf16(&words[..end]).ok()?;
    Some(Lookup::from_item(&item::parse(&text)?))
}
struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
fn source(before: u32, seq: u32, owner: Option<bool>) -> Result<(), Failure> {
    if !fresh(before, seq) {
        return Err(Failure::Unchanged);
    }
    // Windows may expose the game's text without an owning HWND. A named
    // owner must still resolve to the foreground game's process.
    if owner == Some(false) {
        return Err(Failure::Foreign);
    }
    Ok(())
}
fn read_once(tray: HWND, target: HWND, before: u32) -> Result<Lookup, Failure> {
    unsafe {
        if !fresh(before, GetClipboardSequenceNumber()) {
            return Err(Failure::Unchanged);
        }
        if OpenClipboard(tray) == 0 {
            return Err(Failure::Busy);
        }
        let _guard = Open;
        let seq = GetClipboardSequenceNumber();
        let owner = GetClipboardOwner();
        source(
            before,
            seq,
            (!owner.is_null()).then(|| same_process(target, owner)),
        )?;
        if IsClipboardFormatAvailable(UNICODE_TEXT) == 0 {
            return Err(Failure::NotText);
        }
        if GetForegroundWindow() != target {
            return Err(Failure::Foreign);
        }
        let handle = GetClipboardData(UNICODE_TEXT);
        if handle.is_null() {
            return Err(Failure::Invalid);
        }
        let words = copy_text(handle).ok_or(Failure::Invalid)?;
        drop(_guard);
        decode(&words).ok_or(Failure::Unsupported)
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
    fn ownerless_text_needs_a_fresh_copy() {
        assert_eq!(source(11, 12, None), Ok(()));
        assert_eq!(source(11, 11, None), Err(Failure::Unchanged));
        assert_eq!(source(11, 12, Some(false)), Err(Failure::Foreign));
        assert_eq!(source(11, 12, Some(true)), Ok(()));
    }
    #[test]
    fn wait_only_before_text_access() {
        for error in [Failure::Busy, Failure::Unchanged] {
            assert!(error.wait(Duration::from_millis(120)));
            assert!(!error.wait(WAIT));
        }
        for error in [
            Failure::Invalid,
            Failure::Unsupported,
            Failure::Foreign,
            Failure::NotText,
        ] {
            assert!(!error.wait(Duration::ZERO));
        }
    }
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
            assert_eq!(decode(&words).unwrap().summary[0], "2× Divine Orb");
            let huge = GlobalAlloc(GMEM_MOVEABLE, MAX_BYTES + 2);
            assert!(!huge.is_null());
            assert!(copy_text(huge).is_none());
            windows_sys::Win32::Foundation::GlobalFree(huge);
        }
    }
}
