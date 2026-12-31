//! Schermo bloccato: si vede e riceve input solo la schermata di accesso.
//!
//! Le finestre restano dove sono e i loro programmi continuano a lavorare, come in un desktop che non si vede.

use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{Denial, EventKind, Operation};

use crate::{ClientId, Window, WindowKey, WindowManager};

impl WindowManager {
    pub fn is_locked(&self) -> bool {
        self.is_locked
    }

    pub(crate) fn is_guard(&self, client: ClientId) -> bool {
        self.program(client)
            .is_some_and(|program| program.rights.is_guard)
    }

    /// L'utente può bloccare lo schermo solo se poi può sbloccarlo.
    pub fn set_can_lock(&mut self, can_lock: bool) {
        self.can_lock = can_lock;
    }

    /// L'utente chiede di bloccare lo schermo: accade subito. Falso se non si può.
    pub fn ask_lock(&mut self) -> bool {
        if self.can_lock && !self.is_locked {
            self.lock();
            self.has_asked_lock = true;
        }
        self.can_lock
    }

    /// Dopo quanto tempo senza usare il computer lo schermo si blocca. `None`: mai.
    pub fn set_lock_delay(&mut self, delay: Option<Duration>) {
        self.lock_delay = delay;
    }

    /// L'utente ha usato il computer, con qualsiasi dispositivo.
    pub fn used(&mut self, time: Duration) {
        self.last_use = time;
        self.is_asleep = false;
    }

    /// Quando lo schermo si blocca, se nessuno usa il computer prima.
    #[must_use]
    pub fn next_lock(&self) -> Option<Duration> {
        let can_lock = self.can_lock && !self.is_locked;
        let delay = self.lock_delay.filter(|_| can_lock)?;
        Some(self.last_use + delay)
    }

    /// Blocca lo schermo, se è il momento.
    pub fn lock_if_unused(&mut self, time: Duration) {
        if self.next_lock().is_some_and(|end| end <= time) {
            self.ask_lock();
        }
    }

    /// Dopo quanto tempo senza usare il computer gli schermi si spengono. `None`: mai.
    pub fn set_sleep_delay(&mut self, delay: Option<Duration>) {
        self.sleep_delay = delay;
    }

    /// Vero se gli schermi vanno tenuti spenti: li riaccende [`Self::used`]. Chi li riaccende non vede ancora nulla,
    /// quindi ciò che ha premuto non va eseguito.
    #[must_use]
    pub fn is_asleep(&self) -> bool {
        self.is_asleep
    }

    /// Quando gli schermi si spengono, se nessuno usa il computer prima.
    #[must_use]
    pub fn next_sleep(&self) -> Option<Duration> {
        let delay = self.sleep_delay.filter(|_| !self.is_asleep)?;
        Some(self.last_use + delay)
    }

    /// Spegne gli schermi, se è il momento.
    pub fn sleep_if_unused(&mut self, time: Duration) {
        self.is_asleep |= self.next_sleep().is_some_and(|end| end <= time);
    }

    /// Vero, una sola volta, se l'utente ha bloccato lo schermo.
    pub fn take_lock_request(&mut self) -> bool {
        core::mem::take(&mut self.has_asked_lock)
    }

    /// Nasconde le finestre fino a [`Self::unlock`].
    pub fn lock(&mut self) {
        self.set_locked(true);
        self.forget_handover(None);
        for client in self.sharing.take_captures() {
            let denied = EventKind::Denied(Operation::Capture, Denial::Locked);
            self.answer_later(client, denied);
        }
    }

    /// Mostra di nuovo le finestre, com'erano.
    pub fn unlock(&mut self) {
        self.set_locked(false);
    }

    fn set_locked(&mut self, is_locked: bool) {
        if self.is_locked == is_locked {
            return;
        }
        let here = self.windows.iter().filter(|window| self.is_here(window));
        let hidden: Vec<WindowKey> = here.map(Window::key).collect();
        self.is_locked = is_locked;
        for key in hidden {
            self.leave_window(key);
        }
        self.forget_presses();
        self.return_keyboard();
        self.hover_if_idle();
    }

    /// Finestra della schermata di accesso, se è visibile.
    pub(crate) fn guard_window(&self) -> Option<WindowKey> {
        self.windows().last().map(Window::key)
    }
}
