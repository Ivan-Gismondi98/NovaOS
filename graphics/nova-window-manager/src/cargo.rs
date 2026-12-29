//! Ciò che l'utente trascina da una finestra alla scrivania: vedere la ADR 0267.
//!
//! Il servizio tiene il nome per sé. La scrivania conosce solo il genere, finché l'utente non lo lascia su qualcosa che lo
//! accetta.

use nova_display_protocol::{Cargo, Destination, EventKind, WindowId};

use crate::{ClientId, WindowKey, WindowManager};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Carrying {
    window: WindowKey,
    cargo: Cargo,
    /// Non è più sopra alla finestra di partenza.
    is_out: bool,
    /// L'utente lo ha lasciato fuori, e la scrivania può accettarlo.
    is_dropped: bool,
}

impl WindowManager {
    pub(crate) fn carry(&mut self, window: WindowKey, cargo: Option<Cargo>) {
        let current = self.cargo.filter(|carrying| carrying.window == window);
        match (cargo, current) {
            // Dopo il rilascio decide la scrivania.
            (None, Some(Carrying { is_dropped, .. })) if !is_dropped => self.cancel_cargo(),
            (Some(cargo), current) if self.is_held(window) && !self.is_locked => {
                if current.is_none_or(|current| current.is_dropped) {
                    self.cancel_cargo();
                }
                self.cargo = Some(Carrying {
                    window,
                    cargo,
                    is_out: current.is_some_and(|current| current.is_out && !current.is_dropped),
                    is_dropped: false,
                });
                self.follow_cargo();
            }
            _ => {}
        }
    }

    /// Dopo ogni movimento: chi parte e la scrivania sanno se è fuori dalla finestra.
    pub(crate) fn follow_cargo(&mut self) {
        let Some(carrying) = self.cargo.filter(|carrying| !carrying.is_dropped) else {
            return;
        };
        let under = self.hit(self.hand).map(|(window, _)| window);
        let is_out = under != Some(carrying.window);
        if is_out == carrying.is_out {
            return;
        }
        self.cargo = Some(Carrying { is_out, ..carrying });
        self.tell_out(carrying.window, is_out.then_some(carrying.cargo));
    }

    fn tell_out(&mut self, window: WindowKey, cargo: Option<Cargo>) {
        let event = EventKind::CargoOut(cargo.map(|cargo| cargo.load));
        self.send_input(window, event);
        self.tell_desktop(event);
    }

    fn tell_desktop(&mut self, event: EventKind) {
        let desktop = self.clients().find(|client| self.is_desktop(*client));
        if let Some(client) = desktop {
            let window = WindowId(0);
            self.send_input(WindowKey { client, window }, event);
        }
    }

    /// Il pulsante, o l'ultimo dito, premuto in questa finestra si è alzato.
    pub(crate) fn drop_cargo(&mut self, window: WindowKey) {
        self.follow_cargo();
        match &mut self.cargo {
            Some(carrying) if carrying.window == window && !carrying.is_dropped => {
                if carrying.is_out {
                    carrying.is_dropped = true;
                    self.tell_desktop(EventKind::CargoDropped);
                } else {
                    self.cargo = None;
                }
            }
            _ => {}
        }
    }

    /// Non è stato lasciato: non succede nulla.
    pub(crate) fn cancel_cargo(&mut self) {
        if let Some(carrying) = self.cargo.take()
            && carrying.is_out
            && !carrying.is_dropped
        {
            self.tell_out(carrying.window, None);
        }
    }

    /// La scrivania ha perso degli eventi: non deve credere che ci sia ancora qualcosa fuori.
    pub(crate) fn lose_cargo(&mut self) {
        self.cancel_cargo();
        self.tell_desktop(EventKind::CargoOut(None));
    }

    /// La finestra non ha più il puntatore o il dito, o non c'è più.
    pub(crate) fn forget_cargo(&mut self, window: WindowKey) {
        let is_held = |carrying: &Carrying| carrying.window == window && !carrying.is_dropped;
        if self.cargo.as_ref().is_some_and(is_held) {
            self.cancel_cargo();
        }
    }

    /// La scrivania lo accetta.
    pub(crate) fn take_cargo(&mut self, desktop: ClientId, destination: Destination) {
        let Some(carrying) = self.cargo.take_if(|carrying| carrying.is_dropped) else {
            // Nel frattempo è stato annullato: la scrivania non deve attenderlo.
            let out = self.cargo.filter(|carrying| carrying.is_out);
            self.tell_desktop(EventKind::CargoOut(out.map(|carrying| carrying.cargo.load)));
            return;
        };
        match destination {
            Destination::Dock => self.accepted = Some((desktop, carrying.cargo)),
            Destination::Trash => self.send(carrying.window, EventKind::CargoDiscarded),
        }
    }
}
