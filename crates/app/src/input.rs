//! Single Raw Input subscription and shortcut decoder shared by game features.
use crate::settings::{Display, Shortcut};
use std::io;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::ScreenToClient,
    UI::{
        Input::{KeyboardAndMouse::*, *},
        WindowsAndMessaging::*,
    },
};
pub fn register(target: HWND) -> io::Result<()> {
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
pub struct Keys {
    inspect: bool,
    copy_held: bool,
    edit_held: bool,
    trade_held: [bool; 2],
    ctrl_held: bool,
    f8: bool,
    pin: u16,
    dismiss: u16,
    held: bool,
}
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Action {
    ControlDown,
    CopyItem,
    Edit,
    Trade(bool),
    MiddleUp,
    ClickUp,
    Pin,
    None,
    Start,
    Disarm,
    Release,
    Recheck,
    Scroll,
    Movement,
    Hide,
}
impl Keys {
    pub fn reset(&mut self) {
        self.ctrl_held = false;
        self.copy_held = false;
        self.edit_held = false;
        self.trade_held = [false; 2];
        self.f8 = false;
        self.held = false;
    }
    pub fn configure(&mut self, display: Display) {
        self.inspect = display.inspect_items;
        self.pin = [VK_F9, VK_F10, 0][display.pin_key];
        self.dismiss = [0, VK_F11, VK_END][display.dismiss_key];
    }
    pub fn action(&mut self, lp: isize, shortcut: Shortcut, hwnd: HWND) -> Action {
        let action = self.read(lp, shortcut);
        if action == Action::Start
            && (!activation(shortcut, down) || (shortcut != Shortcut::F8 && !inside(hwnd)))
        {
            return Action::Disarm;
        }
        action
    }

    fn keyboard(&mut self, key: u16, up: bool, shortcut: Shortcut) -> Action {
        self.key_event(key, up, shortcut, || {
            ctrl_only() || (key == VK_C && activation(Shortcut::Left, down))
        })
    }
    fn key_event(
        &mut self,
        key: u16,
        up: bool,
        shortcut: Shortcut,
        ctrl_only: impl Fn() -> bool,
    ) -> Action {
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
            VK_CONTROL | VK_LCONTROL | VK_RCONTROL => {
                let first = !self.ctrl_held;
                self.ctrl_held = !up;
                if up {
                    Action::Release
                } else if first && self.inspect {
                    Action::ControlDown
                } else {
                    Action::None
                }
            }
            VK_SPACE if self.inspect => {
                let first = !up && !self.edit_held;
                self.edit_held = !up;
                if first && ctrl_only() {
                    Action::Edit
                } else {
                    Action::None
                }
            }
            VK_F6 | VK_F7 if self.inspect => {
                let held = &mut self.trade_held[(key - VK_F6) as usize];
                let first = !up && !*held;
                *held = !up;
                if first && ctrl_only() {
                    Action::Trade(key == VK_F6)
                } else {
                    Action::None
                }
            }
            VK_C if self.inspect => {
                let first = !up && !self.copy_held;
                self.copy_held = !up;
                if first && ctrl_only() {
                    Action::CopyItem
                } else {
                    Action::None
                }
            }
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

pub fn down(key: u16) -> bool {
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
impl Action {
    pub fn dismisses(self, hold_to_show: bool, pinned: bool) -> bool {
        matches!(self, Self::Hide | Self::Movement | Self::Scroll)
            || (self == Self::Release && hold_to_show && !pinned)
    }
}
#[test]
fn focus_reset_clears_held_keys_but_preserves_bindings() {
    let mut keys = Keys::default();
    keys.configure(Display {
        pin_key: 1,
        dismiss_key: 2,
        ..Display::default()
    });
    keys.held = true;
    assert_eq!(keys.keyboard(VK_F8, false, Shortcut::F8), Action::Start);
    keys.reset();
    assert!(!keys.held);
    assert_eq!((keys.pin, keys.dismiss), (VK_F10, VK_END));
    assert_eq!(keys.keyboard(VK_F8, false, Shortcut::F8), Action::Start);
    assert_eq!(keys.keyboard(VK_C, false, Shortcut::F8), Action::None);
}
#[test]
fn copy_is_opt_in_once_per_press() {
    let mut keys = Keys::default();
    let copy = |k: &mut Keys, up, ctrl| k.key_event(VK_C, up, Shortcut::Left, || ctrl);
    assert_eq!(copy(&mut keys, false, true), Action::None);
    keys.configure(Display {
        inspect_items: true,
        ..Default::default()
    });
    assert_eq!(copy(&mut keys, false, false), Action::None);
    assert_eq!(copy(&mut keys, false, true), Action::None);
    assert_eq!(copy(&mut keys, true, true), Action::None);
    assert_eq!(
        keys.keyboard(VK_CONTROL, false, Shortcut::Left),
        Action::ControlDown
    );
    assert_eq!(
        keys.keyboard(VK_CONTROL, false, Shortcut::Left),
        Action::None
    );
    assert_eq!(copy(&mut keys, false, true), Action::CopyItem);
    assert_eq!(copy(&mut keys, false, true), Action::None);
    keys.reset();
    assert_eq!(copy(&mut keys, false, true), Action::CopyItem);
}
#[test]
fn pin_only_overrides_ctrl_release() {
    for pinned in [false, true] {
        for action in [Action::Movement, Action::Hide, Action::Scroll] {
            assert!(action.dismisses(false, pinned));
        }
        assert!(!Action::Release.dismisses(false, pinned));
        assert_eq!(Action::Release.dismisses(true, pinned), !pinned);
    }
}

#[test]
fn editor_shortcut_needs_inspection_and_control() {
    let mut keys = Keys::default();
    assert_eq!(
        keys.key_event(VK_SPACE, false, Shortcut::Left, || true),
        Action::None
    );
    keys.inspect = true;
    let mut event = |up, ctrl| keys.key_event(VK_SPACE, up, Shortcut::Left, || ctrl);
    assert_eq!(event(false, false), Action::None);
    event(true, false);
    assert_eq!(event(false, true), Action::Edit);
    assert_eq!(event(false, true), Action::None);
    event(true, true);
    assert_eq!(event(false, true), Action::Edit);
}
#[test]
fn trade_shortcuts_are_opt_in_and_ignore_repeats() {
    let mut keys = Keys::default();
    for key in [VK_F6, VK_F7] {
        assert_eq!(
            keys.key_event(key, false, Shortcut::Left, || true),
            Action::None
        );
    }
    keys.inspect = true;
    for key in [VK_F6, VK_F7] {
        let mut event = |up, ctrl| keys.key_event(key, up, Shortcut::Left, || ctrl);
        assert_eq!(event(false, false), Action::None);
        event(true, false);
        assert_eq!(event(false, true), Action::Trade(key == VK_F6));
        assert_eq!(event(false, true), Action::None);
        assert_eq!(event(true, true), Action::None);
    }
}
