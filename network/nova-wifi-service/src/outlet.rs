//! Scheda offerta al servizio di rete.

use nova_ethernet::{Link, MAX_PACKET};
use nova_ethernet_port::Port;
use nova_rt::ipc::Handle;
use nova_rt::{CallError, MAX_HANDLES};

/// Una porta alla volta: il servizio di rete è uno solo, e dopo un'interruzione ne chiede un'altra.
#[derive(Default)]
pub(crate) struct Outlet {
    port: Option<Port>,
    link: Link,
}

impl Outlet {
    pub(crate) fn open(&mut self) -> Result<[Option<Handle>; MAX_HANDLES], CallError> {
        // La vecchia porta libera la sua memoria prima che ne serva altra.
        self.port = None;
        let (mut port, handles) = Port::create()?;
        port.set_link(self.link);
        self.port = Some(port);
        Ok(handles)
    }

    pub(crate) fn object(&self) -> Option<&Handle> {
        self.port.as_ref().map(Port::event)
    }

    /// La rete è pronta o non lo è più.
    pub(crate) fn set_connected(&mut self, is_connected: bool) {
        if self.link.is_connected == is_connected {
            return;
        }
        self.link = self.link.next(is_connected);
        if let Some(port) = &mut self.port {
            port.set_link(self.link);
        }
    }

    /// Consegna un pacchetto. Senza posto va perso, come con ogni scheda.
    pub(crate) fn send(&mut self, packet: &[u8]) {
        if (nova_ethernet::HEADER..=MAX_PACKET).contains(&packet.len())
            && let Some(port) = &mut self.port
            && port.send(packet).is_err()
        {
            self.port = None;
        }
    }

    pub(crate) fn receive<'a>(&mut self, target: &'a mut [u8; MAX_PACKET]) -> Option<&'a [u8]> {
        match self.port.as_mut()?.receive(target) {
            Ok(length) => Some(&target[..length?]),
            Err(_) => {
                self.port = None;
                None
            }
        }
    }

    pub(crate) fn notify(&mut self) {
        if let Some(port) = &mut self.port
            && port.notify().is_err()
        {
            self.port = None;
        }
    }
}
