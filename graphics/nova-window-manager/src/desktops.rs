//! Desktop virtuali: ogni finestra sta in uno solo, e se ne vede uno per volta.
//!
//! Un desktop nasce quando serve e scompare quando lo si lascia vuoto, quindi ce n'è sempre almeno uno.

use alloc::vec::Vec;

use nova_display_protocol::Desktops;

use crate::{Window, WindowKey, WindowManager};

impl WindowManager {
    /// Desktop aperti e quello visibile.
    pub fn desktops(&self) -> Desktops {
        self.desktops
    }

    /// Passa al desktop seguente, o a uno nuovo dopo l'ultimo.
    pub fn next_desktop(&mut self) {
        self.show_desktop(self.desktops.current + 1);
    }

    pub fn previous_desktop(&mut self) {
        if let Some(previous) = self.desktops.current.checked_sub(1) {
            self.show_desktop(previous);
        }
    }

    /// Mostra il desktop con questo indice. Quello dopo l'ultimo è nuovo, e si apre solo se quello attuale non è vuoto.
    pub(crate) fn show_desktop(&mut self, index: u8) {
        let Desktops { current, count } = self.desktops;
        if self.is_locked || index == current || !self.reaches(index) {
            return;
        }
        if index == count {
            if self.is_empty(current) {
                return;
            }
            self.desktops.count += 1;
        }
        self.enter(index);
    }

    /// Sposta una finestra in un altro desktop, anche nuovo, e la segue.
    pub(crate) fn move_to_desktop(&mut self, number: u64, index: u8) {
        let window = self.windows.iter().find(|window| window.number == number);
        let Some(window) = window.filter(|window| !window.is_panel()) else {
            return;
        };
        let (key, desktop) = (window.key, window.desktop);
        if self.is_locked || index == desktop || !self.reaches(index) {
            return;
        }
        if index == self.desktops.count {
            let is_alone = self.of(desktop).count() == 1;
            // Da sola in un desktop, ne lascerebbe uno vuoto per averne uno uguale.
            if is_alone {
                return;
            }
            self.desktops.count += 1;
        }
        if let Some(window) = self.window_mut(key) {
            window.desktop = index;
            window.is_minimized = false;
        }
        self.enter(index);
        self.focus(key);
        self.hover_if_idle();
    }

    /// Riduce a icona una finestra. Il programma continua a lavorare, e la tastiera passa alla finestra usata prima.
    pub fn minimize(&mut self, key: WindowKey) {
        let is_shown = |window: &Window| !window.is_panel() && self.is_here(window);
        if self.is_locked || !self.window(key).is_some_and(is_shown) {
            return;
        }
        self.leave_window(key);
        let Some(index) = self.windows.iter().position(|window| window.key() == key) else {
            return;
        };
        // Va davanti alle altre: così tra quelle ridotte a icona la più recente resta la prima a tornare.
        let mut window = self.windows.remove(index);
        window.is_minimized = true;
        self.windows.insert(self.highest(), window);
        if self.focus == Some(key) {
            self.return_keyboard();
        }
        self.hover_if_idle();
    }

    /// Porta davanti una finestra, anche ridotta a icona, mostrando il suo desktop.
    pub(crate) fn reveal(&mut self, key: WindowKey) {
        if let Some(window) = self.window_mut(key) {
            window.is_minimized = false;
        }
        if let Some(desktop) = self.window(key).map(|window| window.desktop) {
            self.show_desktop(desktop);
        }
        self.focus(key);
        self.hover_if_idle();
    }

    /// Si vede nel desktop attuale. Le superfici della scrivania si vedono in tutti, ma una finestra a schermo
    /// intero nasconde barra e dock. Con lo schermo bloccato si vede solo
    /// la schermata di accesso, che altrimenti è sempre nascosta.
    pub(crate) fn is_here(&self, window: &Window) -> bool {
        if self.is_locked || self.is_guard(window.key.client) {
            return self.is_locked && self.is_guard(window.key.client);
        }
        if window.is_panel() {
            return !self.is_veiled(window);
        }
        window.desktop == self.desktops.current && !window.is_minimized
    }

    fn reaches(&self, index: u8) -> bool {
        index <= self.desktops.count && index < Desktops::MAX
    }

    fn of(&self, desktop: u8) -> impl Iterator<Item = &Window> {
        let windows = self.windows.iter();
        windows.filter(move |window| !window.is_panel() && window.desktop == desktop)
    }

    fn is_empty(&self, desktop: u8) -> bool {
        self.of(desktop).next().is_none()
    }

    fn enter(&mut self, index: u8) {
        if index != self.desktops.current {
            let hidden: Vec<WindowKey> = self.of(self.desktops.current).map(Window::key).collect();
            self.desktops.current = index;
            for key in hidden {
                self.leave_window(key);
            }
        }
        self.remove_empty();
        // La panoramica resta aperta mentre si passa da un desktop all'altro.
        if self
            .overview()
            .is_none_or(|window| self.focus != Some(window.key))
        {
            self.return_keyboard();
        }
        self.hover_if_idle();
    }

    /// Toglie i desktop vuoti, tranne quello visibile.
    fn remove_empty(&mut self) {
        for index in (0..self.desktops.count).rev() {
            if index == self.desktops.current || !self.is_empty(index) {
                continue;
            }
            self.desktops.count -= 1;
            if self.desktops.current > index {
                self.desktops.current -= 1;
            }
            for window in &mut self.windows {
                if window.desktop > index {
                    window.desktop -= 1;
                }
            }
        }
    }
}
