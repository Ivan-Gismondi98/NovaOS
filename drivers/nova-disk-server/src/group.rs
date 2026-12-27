use nova_block::removable;
use nova_driver::{MAX_CLIENTS, Reply, Request};
use nova_rt::Rights;
use nova_rt::ipc::Event;

/// Client di un driver che ha più dischi, consegnati con il protocollo [`removable`].
///
/// Ogni client usa un solo disco, indicato dal suo posto, oppure ne cerca.
#[derive(Default)]
pub struct Group {
    /// Disco usato da ogni client.
    clients: [Option<usize>; MAX_CLIENTS],
    /// Client il cui disco non c'è più.
    closing: [bool; MAX_CLIENTS],
    /// Client da avvisare dei dischi nuovi.
    watcher: Option<(usize, Event)>,
}

impl Group {
    #[must_use]
    pub fn disk(&self, client: usize) -> Option<usize> {
        self.clients[client]
    }

    /// Un client che usa un disco ne ha ottenuto una parte per un altro.
    pub fn share(&mut self, client: usize, other: usize) {
        self.clients[other] = self.clients[client];
    }

    pub fn disconnect(&mut self, client: usize) {
        self.clients[client] = None;
        self.closing[client] = false;
        self.watcher.take_if(|(watcher, _)| *watcher == client);
    }

    /// Un disco non c'è più: i suoi client vanno chiusi. Li restituisce.
    pub fn remove(&mut self, disk: usize) -> impl Iterator<Item = usize> {
        let users = self.clients.map(|used| used == Some(disk));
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

    /// Risponde a chi cerca dischi. `ready` sono i posti di quelli utilizzabili.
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
                let disk = ready.find(|disk| !self.clients.contains(&Some(*disk)));
                let (Some(disk), Some(free)) = (disk, request.free) else {
                    return Reply::new(removable::NONE);
                };
                self.clients[free] = Some(disk);
                Reply {
                    share: true,
                    ..Reply::new(removable::DISK)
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

    /// Avvisa che c'è un disco nuovo.
    pub fn announce(&self) {
        if let Some((_, event)) = &self.watcher {
            // Se non è possibile, il client lo trova alla prossima richiesta.
            let _ = event.signal();
        }
    }
}
