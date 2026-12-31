//! Ciò che l'utente trascina da una finestra alla scrivania, o alla finestra di un altro programma: vedere le ADR 0267 e
//! 0385.
//!
//! Il servizio tiene il nome per sé. La scrivania, e la finestra su cui passa, conoscono solo il genere. Il contenuto si
//! chiede a chi parte dopo che l'utente lo ha lasciato, e arriva solo alla finestra che lo accetta.

use alloc::vec::Vec;

use nova_display_protocol::{Cargo, Cursor, Destination, EventKind, Load, WindowId};

use crate::input::Part;
use crate::{ClientId, Violation, Window, WindowKey, WindowManager};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Carrying {
    window: WindowKey,
    cargo: Cargo,
    /// Non è più sopra alla finestra di partenza.
    is_out: bool,
    /// L'utente lo ha lasciato fuori, e la scrivania può accettarlo.
    is_dropped: bool,
    /// Finestra su cui passa, e se in questo punto lo riceverebbe.
    over: Option<(WindowKey, bool)>,
}

/// Ciò che passa da un programma a un altro, dopo che l'utente lo ha lasciato.
#[derive(Debug)]
pub(crate) struct Handover {
    source: ClientId,
    target: WindowKey,
    /// Manca finché la finestra di partenza non lo consegna.
    content: Option<Vec<u8>>,
}

impl WindowManager {
    pub(crate) fn carry(&mut self, window: WindowKey, cargo: Option<Cargo>) {
        let current = self.cargo.filter(|carrying| carrying.window == window);
        match (cargo, current) {
            // Dopo il rilascio decide la scrivania.
            (None, Some(Carrying { is_dropped, .. })) if !is_dropped => self.cancel_cargo(),
            (Some(cargo), current) if self.is_held(window) && !self.is_locked => {
                // Un altro genere richiede altre risposte.
                let current = current
                    .filter(|current| !current.is_dropped && current.cargo.load == cargo.load);
                if current.is_none() {
                    self.cancel_cargo();
                }
                self.cargo = Some(Carrying {
                    window,
                    cargo,
                    is_out: current.is_some_and(|current| current.is_out),
                    is_dropped: false,
                    over: current.and_then(|current| current.over),
                });
                self.handover = None;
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
        let under = self.hit(self.hand);
        let is_out = under.map(|(window, _)| window) != Some(carrying.window);
        if is_out != carrying.is_out {
            self.cargo = Some(Carrying { is_out, ..carrying });
            self.tell_out(carrying.window, is_out.then_some(carrying.cargo));
        }
        let over = under
            .filter(|(window, part)| {
                *part == Part::Content && self.can_pass(carrying.window, *window, carrying.cargo)
            })
            .map(|(window, _)| window);
        self.pass_over(over, carrying.cargo.load);
    }

    /// Questa finestra può sapere che le passa sopra qualcosa.
    fn can_pass(&self, source: WindowKey, target: WindowKey, cargo: Cargo) -> bool {
        let is_known = match cargo.load {
            Load::Private => source.client == target.client,
            load => load.is_for_windows(),
        };
        is_known
            && source != target
            && !self.is_locked
            && self
                .window(target)
                .is_some_and(|window| !Window::is_panel(window))
    }

    fn pass_over(&mut self, over: Option<WindowKey>, load: Load) {
        let Some(carrying) = &mut self.cargo else {
            return;
        };
        let old = carrying.over;
        if old.map(|(window, _)| window) != over {
            carrying.over = over.map(|window| (window, false));
            if let Some((old, _)) = old {
                self.send_input(old, EventKind::CargoLeft);
            }
        }
        if let Some(window) = over
            && let Some(position) = self.inside(window, self.hand)
        {
            self.send_input(window, EventKind::CargoOver { load, position });
        }
    }

    /// La finestra su cui passa risponde.
    pub(crate) fn accept_cargo(&mut self, window: WindowKey, is_accepted: bool) {
        if let Some(Carrying {
            over: Some((over, accepted)),
            is_dropped: false,
            ..
        }) = &mut self.cargo
            && *over == window
        {
            *accepted = is_accepted;
        }
    }

    /// Puntatore di ciò che è fuori dalla finestra di partenza. `None` se lo decide lei.
    pub(crate) fn cargo_cursor(&self) -> Option<Cursor> {
        let carrying = self.cargo.filter(|it| it.is_out && !it.is_dropped)?;
        match carrying.over {
            Some((_, true)) => Some(Cursor::Arrow),
            // Dei documenti possono sempre finire nel Cestino.
            _ if carrying.cargo.load == Load::Files => None,
            _ => (carrying.cargo.load.is_for_windows() || carrying.cargo.load == Load::Private)
                .then_some(Cursor::Forbidden),
        }
    }

    fn tell_out(&mut self, window: WindowKey, cargo: Option<Cargo>) {
        let event = EventKind::CargoOut(cargo.map(|cargo| cargo.load));
        self.send_input(window, event);
        if cargo.is_none_or(|cargo| cargo.load != Load::Private) {
            self.tell_desktop(event);
        }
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
                if let Some((target, true)) = carrying.over {
                    self.cargo = None;
                    self.hand_over(window, target);
                } else if carrying.is_out {
                    let over = carrying.over.take();
                    carrying.is_dropped = true;
                    if let Some((over, _)) = over {
                        self.send_input(over, EventKind::CargoLeft);
                    }
                    self.tell_desktop(EventKind::CargoDropped);
                } else {
                    self.cargo = None;
                }
            }
            _ => {}
        }
    }

    /// L'utente lo ha lasciato su una finestra che lo accetta, e che da ora sta usando.
    fn hand_over(&mut self, source: WindowKey, target: WindowKey) {
        self.handover = Some(Handover {
            source: source.client,
            target,
            content: None,
        });
        self.tell_desktop(EventKind::CargoOut(None));
        self.send(source, EventKind::CargoWanted);
        self.focus(target);
    }

    /// La finestra di partenza consegna il contenuto. `read` si chiama solo se qualcuno lo attende.
    pub fn give_cargo(
        &mut self,
        client: ClientId,
        read: impl FnOnce() -> Vec<u8>,
    ) -> Result<(), Violation> {
        let Some(handover) = self
            .handover
            .as_mut()
            .filter(|handover| handover.source == client && handover.content.is_none())
        else {
            return Ok(());
        };
        let content = read();
        if str::from_utf8(&content).is_err() {
            return Err(Violation);
        }
        handover.content = Some(content);
        let target = handover.target;
        self.send(target, EventKind::CargoLanded);
        Ok(())
    }

    /// Chi lo ha ricevuto lo legge, una volta sola.
    pub fn read_cargo(
        &mut self,
        client: ClientId,
        write: impl FnOnce(&[u8]),
    ) -> Result<(), Violation> {
        let handover = self
            .handover
            .take_if(|it| it.target.client == client && it.content.is_some());
        let content = handover.and_then(|it| it.content).unwrap_or_default();
        write(&content);
        self.answer(client, EventKind::Pasted(content.len() as u32))
    }

    /// Un programma non c'è più, o lo schermo è bloccato: ciò che era in viaggio si perde.
    pub(crate) fn forget_handover(&mut self, client: Option<ClientId>) {
        self.handover.take_if(|it| {
            client.is_none_or(|client| it.source == client || it.target.client == client)
        });
    }

    /// Non è stato lasciato: non succede nulla.
    pub(crate) fn cancel_cargo(&mut self) {
        if let Some(carrying) = self.cargo.take()
            && !carrying.is_dropped
        {
            if let Some((over, _)) = carrying.over {
                self.send_input(over, EventKind::CargoLeft);
            }
            if carrying.is_out {
                self.tell_out(carrying.window, None);
            }
        }
    }

    /// La finestra su cui passa si chiude, o ha perso degli eventi: al prossimo movimento si ricomincia.
    pub(crate) fn lose_target(&mut self, window: WindowKey) {
        if let Some(carrying) = &mut self.cargo
            && carrying.over.is_some_and(|(over, _)| over == window)
        {
            carrying.over = None;
            self.send_input(window, EventKind::CargoLeft);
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
