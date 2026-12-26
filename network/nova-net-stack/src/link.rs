use nova_ethernet::MAX_PACKET;
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::time::Instant;

/// Scheda di rete.
pub trait Link {
    /// Vero se si può inviare un pacchetto.
    fn has_room(&self) -> bool;
    /// Invia un pacchetto, dopo che [`Self::has_room`] ha restituito `true`. Può andare perso.
    fn send(&mut self, packet: &[u8]);
    /// Riceve un pacchetto, se c'è, e ne restituisce la lunghezza.
    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Option<usize>;
}

/// Spazio per il pacchetto in arrivo e per quello in partenza.
pub(crate) struct Buffers {
    incoming: [u8; MAX_PACKET],
    outgoing: [u8; MAX_PACKET],
}

impl Buffers {
    pub(crate) const EMPTY: Self = Self {
        incoming: [0; MAX_PACKET],
        outgoing: [0; MAX_PACKET],
    };
}

/// Unisce scheda e spazio nel modo previsto da `smoltcp`.
pub(crate) struct Adapter<'a, L> {
    pub(crate) link: &'a mut L,
    pub(crate) buffers: &'a mut Buffers,
}

pub(crate) struct Incoming<'a>(&'a [u8]);

impl RxToken for Incoming<'_> {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, action: F) -> R {
        action(self.0)
    }
}

pub(crate) struct Outgoing<'a, L> {
    link: &'a mut L,
    buffer: &'a mut [u8; MAX_PACKET],
}

impl<L: Link> TxToken for Outgoing<'_, L> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, length: usize, action: F) -> R {
        // `smoltcp` rispetta il limite dichiarato in `capabilities`.
        let packet = &mut self.buffer[..length];
        let result = action(packet);
        self.link.send(packet);
        result
    }
}

impl<L: Link> Device for Adapter<'_, L> {
    type RxToken<'b>
        = Incoming<'b>
    where
        Self: 'b;
    type TxToken<'b>
        = Outgoing<'b, L>
    where
        Self: 'b;

    fn receive(&mut self, _: Instant) -> Option<(Incoming<'_>, Outgoing<'_, L>)> {
        // Un pacchetto ricevuto può richiedere una risposta immediata: senza posto si aspetta.
        if !self.link.has_room() {
            return None;
        }
        let length = self.link.receive(&mut self.buffers.incoming)?;
        let outgoing = Outgoing {
            link: self.link,
            buffer: &mut self.buffers.outgoing,
        };
        Some((Incoming(&self.buffers.incoming[..length]), outgoing))
    }

    fn transmit(&mut self, _: Instant) -> Option<Outgoing<'_, L>> {
        self.link.has_room().then_some(Outgoing {
            link: self.link,
            buffer: &mut self.buffers.outgoing,
        })
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut capabilities = DeviceCapabilities::default();
        capabilities.medium = Medium::Ethernet;
        capabilities.max_transmission_unit = MAX_PACKET;
        capabilities
    }
}
