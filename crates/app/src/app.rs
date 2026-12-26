//! Tray-thread coordinator. Only a focused, enabled feature gets input.
//! No worker or timer is needed to watch for game focus changes.
use crate::{
    game,
    input::{self, Action, Keys},
    market::Market,
    runes::RuneAssistant,
    settings::Settings,
};
use std::{io, ptr::null_mut};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

pub struct App {
    tray: HWND,
    target: HWND,
    monitor: Option<game::Monitor>,
    keys: Keys,
    runes: Option<RuneAssistant>,
}

impl App {
    #[cfg(test)]
    pub fn monitoring(&self) -> bool {
        self.monitor.is_some() && self.runes.is_some()
    }

    pub fn new(tray: HWND, settings: &Settings) -> io::Result<Self> {
        let mut app = Self {
            tray,
            target: null_mut(),
            monitor: None,
            keys: Keys::default(),
            runes: None,
        };
        app.configure(settings)?;
        Ok(app)
    }
    pub fn configure(&mut self, settings: &Settings) -> io::Result<()> {
        if settings.display.runes_disabled {
            self.runes = None;
        } else {
            if self.runes.is_none() {
                self.runes = Some(RuneAssistant::new(self.tray)?);
            }
            if let Some(runes) = &mut self.runes {
                runes.configure(settings);
            }
        }
        if self.runes.is_none() {
            self.monitor = None;
        } else if self.monitor.is_none() {
            self.monitor = Some(game::Monitor::new(self.tray)?);
        }
        self.refresh()?;
        self.keys.configure(settings.display);
        Ok(())
    }
    fn refresh(&mut self) -> io::Result<()> {
        let next = if self.monitor.is_some() {
            game::focused()
        } else {
            null_mut()
        };
        if next != self.target {
            if let Some(runes) = &mut self.runes {
                runes.attach(next);
            }
            self.keys.reset();
            input::register(if next.is_null() {
                null_mut()
            } else {
                self.tray
            })?;
            self.target = next;
        }
        Ok(())
    }
    pub fn dismiss(&mut self) {
        if let Some(runes) = &mut self.runes {
            runes.cancel();
        }
    }
    pub fn update_prices(&mut self, prices: &Market, settings: &Settings) {
        if let Some(runes) = &mut self.runes {
            runes.update_prices(prices.view(), &settings.planner);
        }
    }
    pub fn handle(
        &mut self,
        msg: &MSG,
        settings: &Settings,
        prices: &mut Market,
    ) -> io::Result<()> {
        if msg.hwnd != self.tray || self.monitor.is_none() {
            return Ok(());
        }
        match msg.message {
            game::FOCUS => self.refresh()?,
            WM_INPUT => {
                if self.target.is_null() {
                    return Ok(());
                }
                if unsafe { GetForegroundWindow() } != self.target {
                    return self.refresh();
                }
                let action = self.keys.action(msg.lParam, settings.shortcut, self.target);
                if let Some(runes) = &mut self.runes {
                    let scan = runes.apply(action, settings.shortcut)?;
                    if action == Action::Pin {
                        runes.repaint_pin(&settings.planner);
                    }
                    if scan && !settings.planner.names_only {
                        prices.request(self.tray as isize);
                    }
                }
            }
            _ => {
                if let Some(runes) = &mut self.runes {
                    runes.handle(msg, &settings.planner);
                }
            }
        }
        Ok(())
    }
}
impl Drop for App {
    fn drop(&mut self) {
        if !self.target.is_null() {
            let _ = input::register(null_mut());
        }
    }
}
