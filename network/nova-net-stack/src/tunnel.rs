//! Percorso verso una VPN: quali pacchetti vi passano, e quali restano fermi mentre è in uso.
//!
//! `smoltcp` sceglie il percorso e il mittente di ogni pacchetto. [`Gate`] lo ricontrolla quando sta per uscire
//! dalla scheda: se una scelta fosse sbagliata il pacchetto si perde, invece di passare fuori dalla VPN.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, SocketAddr};

use nova_ethernet::MAX_PACKET;
use smoltcp::iface::{TUNNEL_HARDWARE_ADDRESS, Tunnel as Route};
use smoltcp::wire::{
    EthernetAddress, EthernetFrame, EthernetProtocol, IpAddress, IpCidr, IpEndpoint, IpProtocol,
    Ipv4Packet, Ipv6Packet,
};

/// Pacchetti in attesa, per direzione. Gli altri si perdono, come in ogni rete troppo occupata.
const MAX_WAITING: usize = 256;
/// Intestazione di un pacchetto Ethernet.
const HEADER: usize = 14;
/// Porte del servizio che assegna gli indirizzi e di chi li chiede.
const DHCP: [u16; 2] = [67, 68];

/// VPN da usare, con [`crate::Stack::set_tunnel`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tunnel {
    /// Indirizzi di questo computer nella VPN.
    pub addresses: Vec<IpAddr>,
    /// Reti raggiunte attraverso la VPN, con i bit che le identificano.
    pub networks: Vec<(IpAddr, u8)>,
    /// Servizi dei nomi da usare al posto di quelli della rete, se ce ne sono.
    pub name_servers: Vec<IpAddr>,
    /// Byte di un pacchetto nella VPN.
    pub mtu: u16,
    /// Porta UDP aperta con [`crate::Stack::bind`] da chi scambia i messaggi cifrati con il server.
    pub port: u16,
    pub server: SocketAddr,
    /// Fuori dalla VPN passano soltanto quei messaggi e ciò che serve a mantenere la rete.
    pub is_exclusive: bool,
}

impl Tunnel {
    /// La dimensione più piccola che ogni rete IPv4 deve accettare.
    pub const MIN_MTU: u16 = 576;
    /// Con le intestazioni e la cifratura entra in un pacchetto Ethernet.
    pub const MAX_MTU: u16 = 1440;

    #[must_use]
    pub fn is_valid(&self) -> bool {
        let is_computer = |address: &IpAddr| {
            !address.is_unspecified() && !address.is_multicast() && !address.is_loopback()
        };
        let is_network = |(address, prefix): &(IpAddr, u8)| match address {
            IpAddr::V4(_) => *prefix <= 32,
            IpAddr::V6(_) => *prefix <= 128,
        };
        !self.addresses.is_empty()
            && self.addresses.iter().all(is_computer)
            && self.networks.iter().all(is_network)
            && self.name_servers.iter().all(is_computer)
            && (Self::MIN_MTU..=Self::MAX_MTU).contains(&self.mtu)
            && self.port != 0
            && self.server.port() != 0
            && is_computer(&self.server.ip())
    }
}

/// Controlla ogni pacchetto che entra ed esce mentre una VPN è in uso.
pub(crate) struct Gate {
    route: Route,
    is_exclusive: bool,
    pub(crate) name_servers: Vec<IpAddress>,
    /// Pacchetti IP da cifrare.
    outgoing: VecDeque<Vec<u8>>,
    /// Pacchetti arrivati dalla VPN, con un'intestazione Ethernet.
    incoming: VecDeque<Vec<u8>>,
}

/// Le parti di un pacchetto che decidono dove può passare.
struct Summary {
    source: IpAddress,
    destination: IpAddress,
    content: Content,
}

enum Content {
    /// Porte di partenza e di arrivo.
    Udp(u16, u16),
    /// Messaggi con cui IPv6 trova i vicini e i router.
    Neighbors,
    Other,
}

impl Gate {
    /// `None` se la VPN non è utilizzabile.
    pub(crate) fn new(tunnel: &Tunnel) -> Option<Self> {
        let networks = tunnel.networks.iter();
        tunnel.is_valid().then(|| Self {
            route: Route {
                networks: networks
                    .map(|(address, prefix)| IpCidr::new((*address).into(), *prefix))
                    .collect(),
                addresses: tunnel.addresses.iter().copied().map(Into::into).collect(),
                mtu: tunnel.mtu.into(),
                port: tunnel.port,
                server: tunnel.server.into(),
            },
            is_exclusive: tunnel.is_exclusive,
            name_servers: tunnel
                .name_servers
                .iter()
                .copied()
                .map(Into::into)
                .collect(),
            outgoing: VecDeque::new(),
            incoming: VecDeque::new(),
        })
    }

    /// Non lascia passare nulla.
    pub(crate) fn closed() -> Self {
        Self {
            route: Route {
                networks: Vec::new(),
                addresses: Vec::new(),
                mtu: Tunnel::MIN_MTU.into(),
                // Nessun messaggio parte da questa porta.
                port: 0,
                server: IpEndpoint::new(IpAddress::Ipv4(Ipv4Addr::UNSPECIFIED), 0),
            },
            is_exclusive: true,
            name_servers: Vec::new(),
            outgoing: VecDeque::new(),
            incoming: VecDeque::new(),
        }
    }

    pub(crate) fn route(&self) -> &Route {
        &self.route
    }

    /// Vero se il pacchetto deve passare dalla VPN.
    pub(crate) fn contains(&self, remote: IpAddr) -> bool {
        self.route.contains(&remote.into())
    }

    /// Vero se è un indirizzo di questo computer nella VPN.
    pub(crate) fn is_own(&self, address: IpAddr) -> bool {
        self.route.addresses.contains(&address.into())
    }

    /// Vero se si può comunicare con quell'indirizzo. `None` se decide la rete a cui il computer è collegato.
    pub(crate) fn can_reach(&self, remote: IpAddr) -> Option<bool> {
        if self.contains(remote) {
            return Some(self.route.source_address(&remote.into()).is_some());
        }
        self.is_exclusive.then_some(false)
    }

    /// Tipi di indirizzi raggiungibili, IPv4 e IPv6, a partire da quelli raggiungibili senza la VPN.
    pub(crate) fn reach(&self, link: [bool; 2]) -> [bool; 2] {
        let has = |is_v4: bool| {
            let is_same = |address: &IpAddress| matches!(address, IpAddress::Ipv4(_)) == is_v4;
            let mut networks = self.route.networks.iter();
            self.route.addresses.iter().any(is_same)
                && networks.any(|network| is_same(&network.address()))
        };
        let [v4, v6] = link.map(|link| link && !self.is_exclusive);
        [v4 || has(true), v6 || has(false)]
    }

    /// Vero per i messaggi cifrati, gli unici diretti al server che non passano dalla VPN.
    pub(crate) fn is_encrypted(&self, port: u16, remote: SocketAddr) -> bool {
        port == self.route.port && IpEndpoint::from(remote) == self.route.server
    }

    /// Vero se una connessione può continuare: usa il percorso che avrebbe se iniziasse ora.
    pub(crate) fn keeps(&self, local: IpAddr, remote: IpAddr) -> bool {
        let is_inside = self.contains(remote);
        is_inside == self.is_own(local) && (is_inside || !self.is_exclusive)
    }

    /// Decide che cosa fare di un pacchetto in partenza. Vero se può uscire dalla scheda.
    pub(crate) fn send(&mut self, packet: &[u8]) -> bool {
        let frame = EthernetFrame::new_unchecked(packet);
        if frame.dst_addr() == TUNNEL_HARDWARE_ADDRESS {
            let is_own = summary(&frame)
                .is_some_and(|summary| self.route.addresses.contains(&summary.source));
            if is_own && self.outgoing.len() < MAX_WAITING {
                self.outgoing.push_back(frame.payload().to_vec());
            }
            return false;
        }
        if frame.ethertype() == EthernetProtocol::Arp {
            return true;
        }
        summary(&frame).is_some_and(|summary| {
            let Summary {
                source,
                destination,
                content,
            } = summary;
            let port_and_server = |port, remote| {
                port == self.route.port && IpEndpoint::new(destination, remote) == self.route.server
            };
            match content {
                Content::Neighbors => true,
                Content::Udp(from, to) if [to, from] == DHCP || port_and_server(from, to) => {
                    !self.route.addresses.contains(&source)
                }
                _ => {
                    !self.is_exclusive
                        && !self.route.addresses.contains(&source)
                        && !self.route.contains(&destination)
                }
            }
        })
    }

    /// Vero se un pacchetto arrivato dalla scheda si può usare. Quelli della VPN arrivano soltanto cifrati.
    pub(crate) fn accepts(&self, packet: &[u8]) -> bool {
        let Ok(frame) = EthernetFrame::new_checked(packet) else {
            return false;
        };
        if frame.ethertype() == EthernetProtocol::Arp {
            return true;
        }
        summary(&frame).is_some_and(|summary| {
            let Summary {
                source,
                destination,
                content,
            } = summary;
            if self.route.addresses.contains(&destination) {
                return false;
            }
            match content {
                Content::Neighbors => true,
                Content::Udp(from, to) if [from, to] == DHCP => true,
                Content::Udp(from, to) if to == self.route.port => {
                    IpEndpoint::new(source, from) == self.route.server
                }
                _ => !self.is_exclusive && !self.route.contains(&source),
            }
        })
    }

    /// Accoda un pacchetto IP arrivato dalla VPN e già decifrato. Il server non può fingersi un altro computer della
    /// rete, né configurarla.
    pub(crate) fn receive(&mut self, packet: &[u8], own: EthernetAddress) {
        let ethertype = match packet.first().map(|first| first >> 4) {
            Some(4) => EthernetProtocol::Ipv4,
            Some(6) => EthernetProtocol::Ipv6,
            _ => return,
        };
        if packet.len() > MAX_PACKET - HEADER || self.incoming.len() == MAX_WAITING {
            return;
        }
        let mut data = alloc::vec![0; HEADER + packet.len()];
        let mut frame = EthernetFrame::new_unchecked(&mut data[..]);
        frame.set_src_addr(TUNNEL_HARDWARE_ADDRESS);
        frame.set_dst_addr(own);
        frame.set_ethertype(ethertype);
        frame.payload_mut().copy_from_slice(packet);
        let is_usable = summary(&EthernetFrame::new_unchecked(&data)).is_some_and(|summary| {
            let is_configuration = match summary.content {
                Content::Udp(from, to) => [from, to] == DHCP,
                Content::Neighbors => true,
                Content::Other => false,
            };
            !is_configuration
                && self.route.addresses.contains(&summary.destination)
                && self.route.contains(&summary.source)
        });
        if is_usable {
            self.incoming.push_back(data);
        }
    }

    /// Prossimo pacchetto da cifrare.
    pub(crate) fn next_outgoing(&mut self) -> Option<Vec<u8>> {
        self.outgoing.pop_front()
    }

    pub(crate) fn next_incoming(&mut self) -> Option<Vec<u8>> {
        self.incoming.pop_front()
    }

    pub(crate) fn has_incoming(&self) -> bool {
        !self.incoming.is_empty()
    }

    pub(crate) fn has_outgoing(&self) -> bool {
        !self.outgoing.is_empty()
    }
}

/// `None` se non è un pacchetto IP intero.
fn summary(frame: &EthernetFrame<&[u8]>) -> Option<Summary> {
    let (source, destination, protocol, is_first, content) = match frame.ethertype() {
        EthernetProtocol::Ipv4 => {
            let packet = Ipv4Packet::new_checked(frame.payload()).ok()?;
            (
                packet.src_addr().into(),
                packet.dst_addr().into(),
                packet.next_header(),
                packet.frag_offset() == 0 && !packet.more_frags(),
                packet.payload(),
            )
        }
        EthernetProtocol::Ipv6 => {
            let packet = Ipv6Packet::new_checked(frame.payload()).ok()?;
            (
                IpAddress::from(packet.src_addr()),
                IpAddress::from(packet.dst_addr()),
                packet.next_header(),
                true,
                packet.payload(),
            )
        }
        _ => return None,
    };
    let content = match (protocol, content) {
        (IpProtocol::Udp, &[a, b, c, d, ..]) if is_first => {
            Content::Udp(u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]))
        }
        // Router e vicini.
        (IpProtocol::Icmpv6, [133..=137, ..]) => Content::Neighbors,
        // Gruppi: si annunciano con un'intestazione in più, che contiene il protocollo.
        (IpProtocol::HopByHop, &[protocol, ..]) if protocol == u8::from(IpProtocol::Icmpv6) => {
            Content::Neighbors
        }
        _ => Content::Other,
    };
    Some(Summary {
        source,
        destination,
        content,
    })
}
