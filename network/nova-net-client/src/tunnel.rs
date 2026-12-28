//! Traffico da cifrare, riservato al servizio della VPN.

use core::net::{IpAddr, Ipv4Addr, SocketAddr};

use nova_net_protocol::message::{MAX_MESSAGE, MessageReceiver, MessageSender};
use nova_net_protocol::stream::{self, Direction, Wish};
use nova_net_protocol::tunnel::{List, Part};
use nova_net_protocol::{MAX_LENGTH, Request, reply};
use nova_rt::ipc::{Channel, Event};

pub use nova_net_protocol::TUNNEL_SERVICE;
pub use nova_net_protocol::tunnel::{FILE, Start};

use crate::{Error, Network, Shared, map, refusal};

/// I pacchetti contengono già il proprio indirizzo.
const NOBODY: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);

/// Elenchi di [`Network::start_tunnel`]. Ogni indirizzo ha i bit che ne identificano la rete.
#[derive(Clone, Copy, Debug)]
pub struct Lists<'a> {
    /// Indirizzi di questo computer nella VPN.
    pub addresses: &'a [(IpAddr, u8)],
    /// Reti raggiunte attraverso la VPN.
    pub networks: &'a [(IpAddr, u8)],
    /// Servizi dei nomi. Se mancano restano quelli della rete.
    pub name_servers: &'a [(IpAddr, u8)],
}

impl Network {
    /// Affida il traffico alla VPN, che da ora non passa altrove fino a [`Self::stop_tunnel`]. Il canale riceve un
    /// messaggio vuoto a ogni novità e si chiude quando il servizio di rete si interrompe.
    pub fn start_tunnel(
        &self,
        lists: &Lists<'_>,
        start: Start,
    ) -> Result<(TunnelPort, Channel), Error> {
        for (part, entries) in [
            (Part::Address, lists.addresses),
            (Part::Network, lists.networks),
            (Part::NameServer, lists.name_servers),
        ] {
            for entries in entries.chunks(List::MAX) {
                self.request(Request::TunnelList(List::new(part, entries)))?;
            }
        }
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(Request::TunnelStart(start), &mut answer)?;
        if received.kind != reply::TUNNEL {
            return Err(refusal(received.kind, &answer[..received.length]));
        }
        let (memory, other, channel) = map(received.handles)?;
        let port = TunnelPort {
            memory,
            outgoing: MessageSender::new(Direction::Outgoing),
            incoming: MessageReceiver::new(Direction::Incoming),
            other,
        };
        Ok((port, channel))
    }

    /// Il traffico torna a usare la rete, anche se l'aveva affidato alla VPN un servizio che si è interrotto.
    pub fn stop_tunnel(&self) -> Result<(), Error> {
        self.request(Request::TunnelStop)
    }

    /// Vero se il traffico è affidato alla VPN.
    pub fn has_tunnel(&self) -> Result<bool, Error> {
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(Request::TunnelStatus, &mut answer)?;
        match (received.kind, &answer[..received.length]) {
            (reply::TUNNEL_STATUS, &[status @ (0 | 1)]) => Ok(status == 1),
            (kind, answer) => Err(refusal(kind, answer)),
        }
    }

    fn request(&self, request: Request<'_>) -> Result<(), Error> {
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(request, &mut answer)?;
        if received.kind != reply::DONE {
            return Err(refusal(received.kind, &answer[..received.length]));
        }
        Ok(())
    }
}

/// Pacchetti IP scambiati con il servizio di rete, senza attendere. Chi la lascia non ferma il blocco del traffico.
pub struct TunnelPort {
    memory: Shared,
    outgoing: MessageSender,
    incoming: MessageReceiver,
    /// Sveglia il servizio.
    other: Event,
}

impl TunnelPort {
    /// Byte di un pacchetto.
    pub const MAX_PACKET: usize = MAX_MESSAGE;

    /// Consegna un pacchetto arrivato dalla VPN, già decifrato. Falso se bisogna attendere.
    pub fn deliver(&mut self, packet: &[u8]) -> Result<bool, Error> {
        if packet.len() > Self::MAX_PACKET {
            return Err(Error::Length);
        }
        let is_sent = self.outgoing.push(&self.memory, packet, NOBODY)?;
        if self.outgoing.take_signal() {
            self.notify()?;
        }
        Ok(is_sent)
    }

    /// Prossimo pacchetto da cifrare e la sua lunghezza. `None` se bisogna attendere.
    pub fn next(&mut self, target: &mut [u8; Self::MAX_PACKET]) -> Result<Option<usize>, Error> {
        let Some((length, _)) = self.incoming.peek(&self.memory, target)? else {
            return Ok(None);
        };
        self.incoming.advance(&self.memory, length);
        if self.incoming.take_signal() {
            self.notify()?;
        }
        Ok(Some(length))
    }

    fn notify(&self) -> Result<(), Error> {
        self.other.signal().map_err(|_| Error::Unavailable)
    }
}

impl Drop for TunnelPort {
    fn drop(&mut self) {
        stream::set_wish(&self.memory, Wish::Close);
        // Se il servizio non c'è più la memoria è già libera.
        let _ = self.notify();
    }
}
