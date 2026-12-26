//! Tray-thread coordinator. Only a focused, enabled feature gets input.
//! No worker or timer is needed to watch for game focus changes.
use crate::{
    game,
    input::{self, Action, Keys},
    inspector::{self, Inspector},
    market::Market,
    overlay::Overlay,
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
    inspector: Inspector,
    // Exactly one native overlay. Reuse the rune window when both are enabled.
    standalone: Option<Overlay>,
}

impl App {
    #[cfg(test)]
    pub fn monitoring(&self) -> bool {
        self.monitor.is_some() && self.window().is_some()
    }

    pub fn new(tray: HWND, settings: &Settings) -> io::Result<Self> {
        let mut app = Self {
            tray,
            target: null_mut(),
            monitor: None,
            keys: Keys::default(),
            runes: None,
            inspector: Inspector::default(),
            standalone: None,
        };
        app.configure(settings)?;
        Ok(app)
    }
    pub fn configure(&mut self, settings: &Settings) -> io::Result<()> {
        self.dismiss();
        if !settings.display.inspect_items || !settings.display.live_asks {
            self.inspector.disable_live();
        }
        self.keys.reset();
        if settings.display.runes_disabled {
            self.runes = None;
            if settings.display.inspect_items {
                if self.standalone.is_none() {
                    self.standalone = Some(Overlay::new()?);
                }
                if let Some(window) = &mut self.standalone {
                    window.configure(settings.display);
                }
            } else {
                self.standalone = None;
            }
        } else {
            self.standalone = None;
            if self.runes.is_none() {
                self.runes = Some(RuneAssistant::new(self.tray)?);
            }
            if let Some(runes) = &mut self.runes {
                runes.configure(settings);
            }
        }
        if self.runes.is_none() && !settings.display.inspect_items {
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
            self.hide_inspection();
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
        self.hide_inspection();
        if let Some(runes) = &mut self.runes {
            runes.cancel();
        }
    }
    fn window(&self) -> Option<&Overlay> {
        self.standalone
            .as_ref()
            .or_else(|| self.runes.as_ref().map(RuneAssistant::overlay))
    }
    fn hide_inspection(&mut self) {
        if self.inspector.cancel(self.tray)
            && let Some(window) = self.window()
        {
            window.hide();
        }
    }
    fn redraw_inspection(&self, prices: &Market) {
        if !self.target.is_null()
            && game::focused() == self.target
            && let Some(card) = self.inspector.refreshed(prices)
            && let Some(window) = self.window()
        {
            window.inspect(self.target, card);
        }
    }
    pub fn update_prices(&mut self, prices: &Market, settings: &Settings) {
        if let Some(runes) = &mut self.runes {
            runes.update_prices(prices.view(), &settings.planner);
        }
        if let Some(lines) = self.inspector.refreshed(prices)
            && !self.target.is_null()
            && game::focused() == self.target
            && let Some(window) = self.window()
        {
            window.inspect(self.target, lines);
        }
    }
    fn compare(&mut self, prices: &Market, broad: bool) {
        match self.inspector.compare(prices, broad) {
            Some(true) => self.hide_inspection(),
            Some(false) => {
                if let Some(window) = self.window() {
                    window.banner(
                        self.target,
                        vec!["Could not open your default browser".into()],
                        self.target,
                    );
                }
            }
            None => {}
        }
    }
    pub fn handle(
        &mut self,
        msg: &MSG,
        settings: &Settings,
        prices: &mut Market,
    ) -> io::Result<()> {
        if msg.message == WM_LBUTTONUP
            && !self.target.is_null()
            && game::focused() == self.target
            && let Some(window) = self.window().filter(|w| w.hwnd == msg.hwnd)
            && let Some((x, y)) = window.pointer(msg.lParam)
        {
            if !self.inspector.editing() {
                match window.button(msg.pt) {
                    Some(Action::Edit) => {
                        self.inspector
                            .toggle(self.tray, prices, settings.display.live_asks);
                        self.redraw_inspection(prices);
                    }
                    Some(Action::Hide) => self.hide_inspection(),
                    Some(Action::Trade(broad)) => self.compare(prices, broad),
                    _ => {}
                }
                return Ok(());
            }
            // MK_SHIFT modifies the size of one increment.
            if self
                .inspector
                .click(self.tray, prices, x, y, msg.wParam & 4 != 0)
            {
                self.hide_inspection();
            } else {
                self.redraw_inspection(prices);
            }
            return Ok(());
        }
        if msg.hwnd != self.tray || self.monitor.is_none() {
            return Ok(());
        }
        match msg.message {
            game::FOCUS => self.refresh()?,
            crate::trade::live::READY => {
                if self.inspector.trade_ready(self.tray)
                    && !self.target.is_null()
                    && game::focused() == self.target
                    && let Some(lines) = self.inspector.refreshed(prices)
                    && let Some(window) = self.window()
                {
                    window.inspect(self.target, lines);
                }
            }
            WM_TIMER if msg.wParam == inspector::READ && settings.display.inspect_items => {
                if let Some(lines) = self.inspector.finish(
                    self.tray,
                    self.target,
                    prices,
                    settings.display.live_asks,
                ) && let Some(window) = self.window()
                {
                    window.inspect(self.target, lines);
                }
            }
            WM_TIMER if msg.wParam == inspector::HIDE => {
                if self.inspector.expire(self.tray)
                    && let Some(window) = self.window()
                {
                    window.hide();
                }
            }
            WM_INPUT => {
                if self.target.is_null() {
                    return Ok(());
                }
                if unsafe { GetForegroundWindow() } != self.target {
                    return self.refresh();
                }
                let action = self.keys.action(msg.lParam, settings.shortcut, self.target);
                // Let the overlay's own button-up dispatch the click once.
                if matches!(action, Action::ClickUp | Action::Start)
                    && self.inspector.active()
                    && self.window().and_then(|w| w.button(msg.pt)).is_some()
                {
                    return Ok(());
                }
                match action {
                    Action::Edit => {
                        self.inspector
                            .toggle(self.tray, prices, settings.display.live_asks);
                        self.redraw_inspection(prices);
                        return Ok(());
                    }
                    Action::ClickUp
                    | Action::MiddleUp
                    | Action::Scroll
                    | Action::Trade(_)
                    | Action::Recheck
                        if self.inspector.editing() =>
                    {
                        return Ok(());
                    }
                    Action::ControlDown => self.inspector.control_down(),
                    Action::Release => self.inspector.control_up(),
                    Action::Trade(broad) => {
                        self.compare(prices, broad);
                        return Ok(());
                    }
                    Action::CopyItem => {
                        if let Some(runes) = &mut self.runes {
                            runes.cancel();
                        }
                        if let Some(window) = self.window() {
                            window.hide();
                        }
                        self.inspector.start(self.tray);
                        return Ok(());
                    }
                    Action::Hide
                    | Action::Movement
                    | Action::Start
                    | Action::Scroll
                    | Action::ClickUp
                    | Action::MiddleUp
                    | Action::Recheck => self.hide_inspection(),
                    _ => {}
                }
                if self.inspector.active() {
                    return Ok(());
                }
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
            _ if !self.inspector.active() => {
                if let Some(runes) = &mut self.runes {
                    runes.handle(msg, &settings.planner);
                }
            }
            _ => {}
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
