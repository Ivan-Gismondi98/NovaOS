//! Rete simulata per le prove: un router che assegna gli indirizzi, traduce i nomi e rimanda indietro ciò
//! che riceve alla porta 7, con TCP e UDP. Alla porta 9 fa da ponte: si collega a sua volta a chi glielo
//! chiede. Le altre porte rifiutano le connessioni, gli altri indirizzi non rispondono.
//!
//! Funziona solo su Linux e non è in contatto con reti vere. **Non è adatto a reti vere**: si interrompe
//! davanti a messaggi errati, che nelle prove indicano un difetto.

mod bridge;
mod names;

use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::time::Duration;

use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{tcp, udp};
use smoltcp::time::Instant;
use smoltcp::wire::{
    DhcpMessageType, DhcpPacket, DhcpRepr, EthernetAddress, IpAddress, IpCidr, IpEndpoint,
};

use bridge::Bridge;
pub use names::{ADDRESSES, ALIAS, MANY, MISSING, SILENT};

/// Durata di un indirizzo, in secondi.
pub const LEASE: u32 = 600;
/// Porta dell'eco.
pub const ECHO: u16 = 7;
/// Porta del ponte. I primi due byte indicano, prima il più basso, una porta di chi si collega: il router
/// vi apre una connessione e trasferisce i dati tra le due, in entrambe le direzioni. Con UDP rimanda il
/// resto del messaggio a quella porta.
pub const BRIDGE: u16 = 9;
const MASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);
/// Intestazione e contenuto di un pacchetto Ethernet.
const MAX_PACKET: usize = 1514;
/// Connessioni contemporanee all'eco.
const ECHOES: usize = 8;

/// Pacchetti in arrivo al router e in partenza.
#[derive(Default)]
struct Wire {
    incoming: VecDeque<Vec<u8>>,
    outgoing: Vec<Vec<u8>>,
}

struct Incoming(Vec<u8>);

impl RxToken for Incoming {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, action: F) -> R {
        action(&self.0)
    }
}

struct Outgoing<'a>(&'a mut Vec<Vec<u8>>);

impl TxToken for Outgoing<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, length: usize, action: F) -> R {
        let mut packet = vec![0; length];
        let result = action(&mut packet);
        self.0.push(packet);
        result
    }
}

impl Device for Wire {
    type RxToken<'a> = Incoming;
    type TxToken<'a> = Outgoing<'a>;

    fn receive(&mut self, _: Instant) -> Option<(Incoming, Outgoing<'_>)> {
        let packet = self.incoming.pop_front()?;
        Some((Incoming(packet), Outgoing(&mut self.outgoing)))
    }

    fn transmit(&mut self, _: Instant) -> Option<Outgoing<'_>> {
        Some(Outgoing(&mut self.outgoing))
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut capabilities = DeviceCapabilities::default();
        capabilities.medium = Medium::Ethernet;
        capabilities.max_transmission_unit = MAX_PACKET;
        capabilities
    }
}

pub struct Router {
    address: Ipv4Addr,
    wire: Wire,
    interface: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    names: SocketHandle,
    message_echo: SocketHandle,
    message_bridge: SocketHandle,
    echoes: Vec<SocketHandle>,
    bridge: Bridge,
    /// Indirizzo e router da assegnare, per prove con valori errati.
    pub forced: Option<Ipv4Addr>,
    pub forced_router: Option<Ipv4Addr>,
    /// Indirizzi assegnati o rinnovati finora.
    pub acknowledged: usize,
}

fn instant(now: Duration) -> Instant {
    Instant::from_micros(i64::try_from(now.as_micros()).unwrap_or(i64::MAX))
}

#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
impl Router {
    /// `address` è quello del router. I computer della stessa rete, con 24 bit in comune, ricevono come
    /// ultimo numero l'ultimo byte dell'indirizzo della propria scheda.
    #[must_use]
    pub fn new(address: Ipv4Addr) -> Self {
        let mut wire = Wire::default();
        let config = Config::new(EthernetAddress([2, 0, 0, 0, 0, 1]).into());
        let mut interface = Interface::new(config, &mut wire, Instant::ZERO);
        interface.update_ip_addrs(|list| {
            list.push(IpCidr::new(IpAddress::Ipv4(address), 24))
                .unwrap();
        });
        let mut sockets = SocketSet::new(Vec::new());
        let mut message_port = |port| {
            let buffer =
                || udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 8], vec![0; 8192]);
            let mut socket = udp::Socket::new(buffer(), buffer());
            socket.bind(port).unwrap();
            sockets.add(socket)
        };
        let dhcp = message_port(67);
        let names = message_port(53);
        let message_echo = message_port(ECHO);
        let message_bridge = message_port(BRIDGE);
        let buffer = || tcp::SocketBuffer::new(vec![0; 8192]);
        let echoes = (0..ECHOES)
            .map(|_| sockets.add(tcp::Socket::new(buffer(), buffer())))
            .collect();
        let bridge = Bridge::new(&mut sockets);
        Self {
            address,
            wire,
            interface,
            sockets,
            dhcp,
            names,
            message_echo,
            message_bridge,
            echoes,
            bridge,
            forced: None,
            forced_router: None,
            acknowledged: 0,
        }
    }

    /// Consegna un pacchetto al router, che lo elabora alla prossima chiamata di [`Self::poll`].
    pub fn receive(&mut self, packet: Vec<u8>) {
        self.wire.incoming.push_back(packet);
    }

    /// Elabora i pacchetti ricevuti e restituisce quelli da inviare. `now` non torna mai indietro.
    pub fn poll(&mut self, now: Duration) -> Vec<Vec<u8>> {
        let now = instant(now);
        self.interface.poll(now, &mut self.wire, &mut self.sockets);
        while self.assign() {}
        self.answer_names();
        self.echo();
        self.bridge.poll(&mut self.interface, &mut self.sockets);
        self.interface.poll(now, &mut self.wire, &mut self.sockets);
        std::mem::take(&mut self.wire.outgoing)
    }

    /// Tempo massimo prima della prossima chiamata a [`Self::poll`], se non arrivano pacchetti.
    pub fn next_poll(&mut self, now: Duration) -> Option<Duration> {
        let delay = self.interface.poll_delay(instant(now), &self.sockets);
        delay.map(Duration::from)
    }

    fn answer_names(&mut self) {
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(self.names);
        while let Ok((data, sender)) = socket.recv() {
            if let Some(answer) = names::answer(data, self.address) {
                socket.send_slice(&answer, sender.endpoint).unwrap();
            }
        }
    }

    fn echo(&mut self) {
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(self.message_echo);
        while let Ok((data, sender)) = socket.recv() {
            let data = data.to_vec();
            socket.send_slice(&data, sender.endpoint).unwrap();
        }
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(self.message_bridge);
        while let Ok((data, sender)) = socket.recv() {
            let (port, data) = data.split_first_chunk().unwrap();
            let target = IpEndpoint::new(sender.endpoint.addr, u16::from_le_bytes(*port));
            let data = data.to_vec();
            socket.send_slice(&data, target).unwrap();
        }
        for handle in &self.echoes {
            let socket = self.sockets.get_mut::<tcp::Socket<'_>>(*handle);
            if !socket.is_open() {
                socket.listen(ECHO).unwrap();
            }
            if socket.can_recv() && socket.can_send() {
                let room = socket.send_capacity() - socket.send_queue();
                let data = socket
                    .recv(|data| {
                        let count = data.len().min(room);
                        (count, data[..count].to_vec())
                    })
                    .unwrap();
                assert_eq!(socket.send_slice(&data), Ok(data.len()));
            } else if socket.state() == tcp::State::CloseWait && socket.recv_queue() == 0 {
                socket.close();
            }
        }
    }

    /// Risponde a una richiesta di indirizzo. Falso se non ce ne sono.
    fn assign(&mut self) -> bool {
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(self.dhcp);
        let Ok((data, _)) = socket.recv() else {
            return false;
        };
        let data = data.to_vec();
        let packet = DhcpPacket::new_checked(&data[..]).unwrap();
        let request = DhcpRepr::parse(&packet).unwrap();
        let message_type = match request.message_type {
            DhcpMessageType::Discover => DhcpMessageType::Offer,
            DhcpMessageType::Request => {
                self.acknowledged += 1;
                DhcpMessageType::Ack
            }
            _ => return true,
        };
        let [first, second, third, _] = self.address.octets();
        let last = request.client_hardware_address.0[5];
        let answer = DhcpRepr {
            message_type,
            your_ip: self
                .forced
                .unwrap_or(Ipv4Addr::new(first, second, third, last)),
            server_ip: self.address,
            router: Some(self.forced_router.unwrap_or(self.address)),
            subnet_mask: Some(MASK),
            server_identifier: Some(self.address),
            dns_servers: Some(std::iter::once(self.address).collect()),
            lease_duration: Some(LEASE),
            client_ip: Ipv4Addr::UNSPECIFIED,
            requested_ip: None,
            client_identifier: None,
            parameter_request_list: None,
            max_size: None,
            ..request
        };
        let mut data = vec![0; answer.buffer_len()];
        answer
            .emit(&mut DhcpPacket::new_unchecked(&mut data[..]))
            .unwrap();
        let remote = IpEndpoint::new(IpAddress::Ipv4(Ipv4Addr::BROADCAST), 68);
        socket.send_slice(&data, remote).unwrap();
        true
    }
}
