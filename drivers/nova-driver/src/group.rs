use nova_driver_manifest::removable;
use nova_rt::Rights;
use nova_rt::ipc::Event;

use crate::{MAX_CLIENTS, Reply, Request};

/// Client di un driver che ha più unità dello stesso tipo, per esempio dischi, consegnate con le richieste di
/// [`removable`].
///
/// Ogni client usa una sola unità, indicata dal suo posto, oppure ne cerca.
#[derive(Default)]
pub struct Group {
    /// Unità usata da ogni client.
    clients: [Option<usize>; MAX_CLIENTS],
    /// Client la cui unità non c'è più.
    closing: [bool; MAX_CLIENTS],
    /// Client da avvisare delle unità nuove.
    watcher: Option<(usize, Event)>,
}

impl Group {
    #[must_use]
    pub fn unit(&self, client: usize) -> Option<usize> {
        self.clients[client]
    }

    /// Un client conservato durante la sospensione usa di nuovo la sua unità.
    pub fn restore(&mut self, client: usize, unit: usize) {
        self.clients[client] = Some(unit);
    }

    /// Un client che usa un'unità ne ha ottenuto una parte per un altro.
    pub fn share(&mut self, client: usize, other: usize) {
        self.clients[other] = self.clients[client];
    }

    pub fn disconnect(&mut self, client: usize) {
        self.clients[client] = None;
        self.closing[client] = false;
        self.watcher.take_if(|(watcher, _)| *watcher == client);
    }

    /// Un'unità non c'è più: i suoi client vanno chiusi. Li restituisce.
    pub fn remove(&mut self, unit: usize) -> impl Iterator<Item = usize> {
        let users = self.clients.map(|used| used == Some(unit));
        for (closing, is_user) in self.closing.iter_mut().zip(users) {
            *closing |= is_user;
        }
        (0..MAX_CLIENTS).filter(move |client| users[*client])
    }

    #[must_use]
    pub fn has_closing(&self) -> bool {
        self.closing.contains(&true)
    }

    /// Prossimo client da chiudere.
    pub fn next_closing(&mut self) -> Option<usize> {
        let client = self.closing.iter().position(|is_closing| *is_closing)?;
        self.closing[client] = false;
        Some(client)
    }

    /// Risponde a chi cerca unità. `ready` sono i posti di quelle utilizzabili.
    pub fn offer(
        &mut self,
        request: &Request,
        mut ready: impl Iterator<Item = usize> + Clone,
    ) -> Reply {
        if request.length != 0 {
            return Reply::new(removable::REFUSED);
        }
        match request.kind {
            removable::WATCH => {
                let reply = self.watch(request.client);
                if reply.kind == removable::WATCHING && ready.next().is_some() {
                    self.announce();
                }
                reply
            }
            removable::TAKE => {
                let unit = ready.find(|unit| !self.clients.contains(&Some(*unit)));
                let (Some(unit), Some(free)) = (unit, request.free) else {
                    return Reply::new(removable::NONE);
                };
                self.clients[free] = Some(unit);
                Reply {
                    share: true,
                    ..Reply::new(removable::FOUND)
                }
            }
            _ => Reply::new(removable::REFUSED),
        }
    }

    fn watch(&mut self, client: usize) -> Reply {
        if let Some((watcher, _)) = &self.watcher
            && *watcher != client
        {
            return Reply::new(removable::BUSY);
        }
        let event = Event::new().and_then(|event| {
            let copy = event.0.duplicate(Rights::WAIT | Rights::TRANSFER)?;
            Ok((event, copy))
        });
        let Ok((event, copy)) = event else {
            return Reply::new(removable::REFUSED);
        };
        self.watcher = Some((client, event));
        Reply {
            handles: [Some(copy), None, None, None],
            ..Reply::new(removable::WATCHING)
        }
    }

    /// Avvisa che c'è un'unità nuova.
    pub fn announce(&self) {
        if let Some((_, event)) = &self.watcher {
            // Se non è possibile, il client la trova alla prossima richiesta.
            let _ = event.signal();
        }
    }
}
