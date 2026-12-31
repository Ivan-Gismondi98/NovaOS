//! Rete simulata per le prove: un router che assegna gli indirizzi, traduce i nomi e rimanda indietro ciò
//! che riceve alla porta 7, con TCP e UDP, IPv4 e IPv6. Alla porta 9 fa da ponte: si collega a sua volta a chi glielo
//! chiede. Alla porta 443 risponde con TLS: vedere [`tls`]. Con [`Router::with_vpn`] è anche un server `WireGuard`: vedere
//! [`vpn`]. Le altre porte rifiutano le connessioni, gli altri indirizzi non rispondono.
//!
//! Funziona solo su Linux e non è in contatto con reti vere. **Non è adatto a reti vere**: si interrompe
//! davanti a messaggi errati, che nelle prove indicano un difetto.

mod bridge;
pub mod hidden;
mod internet;
pub mod names;
pub mod sites;
pub mod time;
pub mod tls;
pub mod vpn;
pub mod web;

use std::collections::VecDeque;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet, TUNNEL_HARDWARE_ADDRESS};
use smoltcp::phy::ChecksumCapabilities;
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{tcp, udp};
use smoltcp::time::Instant;
use smoltcp::wire::{
    DhcpMessageType, DhcpPacket, DhcpRepr, EthernetAddress, EthernetFrame, EthernetProtocol,
    Icmpv6Message, Icmpv6Packet, Icmpv6Repr, IpAddress, IpCidr, IpEndpoint, IpProtocol, Ipv6Packet,
    Ipv6Repr, NdiscPrefixInfoFlags, NdiscPrefixInformation, NdiscRecursiveDns, NdiscRepr,
    NdiscRouterFlags,
};

use bridge::Bridge;
pub use internet::Dial;
use internet::Internet;
pub use names::{ADDRESSES, ADDRESSES_V6, ALIAS, MANY, MISSING, ONLY_V6, SILENT, SILENT_V6};
use rustls::server::ServerConnection;
use vpn::Vpn;

/// Dove si trova un sito. `None` se è il router. L'elenco dei certificati revocati deve essere su Internet.
fn find(internet: &mut Option<Internet>, has_lists: bool, name: &str) -> Option<Option<Ipv4Addr>> {
    if has_lists && name == sites::LISTS {
        return Some(Some(PUBLIC));
    }
    internet.as_mut()?.find(name)
}

/// Durata di un indirizzo, in secondi.
pub const LEASE: u32 = 600;
/// Porta dell'eco.
pub const ECHO: u16 = 7;
/// Porta del ponte. I primi due byte indicano, prima il più basso, una porta di chi si collega: il router
/// vi apre una connessione e trasferisce i dati tra le due, in entrambe le direzioni. Con UDP rimanda il
/// resto del messaggio a quella porta.
pub const BRIDGE: u16 = 9;
/// Porta dell'eco cifrata.
pub const TLS: u16 = 443;
/// Porta UDP a cui chiedere, con un messaggio non vuoto, di scollegare e ricollegare il cavo. Risponde sempre
/// con [`Router::acknowledged`], su un byte.
pub const CABLE: u16 = 10;
/// Indirizzo IPv6 del router. I primi 64 bit sono quelli della rete.
pub const ROUTER_V6: Ipv6Addr = Ipv6Addr::new(0x2001, 0xdb8, 0, 1, 0, 0, 0, 1);
/// Indirizzi che il router usa come se fosse un computer su Internet, con le stesse porte. Quando si collega o
/// scrive di sua iniziativa usa invece quelli della rete locale.
pub const PUBLIC: Ipv4Addr = Ipv4Addr::new(198, 51, 100, 1);
pub const PUBLIC_V6: Ipv6Addr = Ipv6Addr::new(0x2001, 0xdb8, 0, 3, 0, 0, 0, 1);
/// Indirizzo con cui il router si presenta ai computer sullo stesso cavo.
pub const LOCAL_V6: Ipv6Addr = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1);
const CARD: EthernetAddress = EthernetAddress([2, 0, 0, 0, 0, 1]);
const MASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);
/// Intestazione e contenuto di un pacchetto Ethernet.
const MAX_PACKET: usize = 1514;
/// Connessioni contemporanee all'eco.
const ECHOES: usize = 8;
/// Connessioni cifrate contemporanee.
const SESSIONS: usize = 4;

/// Una porta cifrata, e la connessione in corso.
type EncryptedSocket = (SocketHandle, Option<tls::Session>);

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
    message_cable: SocketHandle,
    echoes: Vec<SocketHandle>,
    bridge: Bridge,
    tls: tls::Server,
    sessions: Vec<EncryptedSocket>,
    /// Server della VPN, e le porte per i suoi messaggi e per i comandi.
    vpn: Option<(Vpn, SocketHandle, SocketHandle)>,
    web: Option<web::Server>,
    /// `web` offre l'elenco dei certificati revocati.
    has_lists: bool,
    /// Server dell'ora, con le connessioni per accordarsi sulle chiavi e la porta per l'ora.
    time: Option<(time::Server, Vec<EncryptedSocket>, SocketHandle)>,
    /// Connessioni cifrate con cui si chiedono i nomi.
    private_names: Vec<EncryptedSocket>,
    /// Nomi chiesti in chiaro, e con una connessione cifrata.
    asked_names: [Vec<String>; 2],
    /// Server su questo computer, o altrove, con cui si collega chi cerca un sito.
    internet: Option<Internet>,
    /// Testi da cercare nei pacchetti ricevuti, e se ci sono passati.
    pub watched: Vec<(&'static str, bool)>,
    /// Indirizzo e router da assegnare, per prove con valori errati.
    pub forced: Option<Ipv4Addr>,
    pub forced_router: Option<Ipv4Addr>,
    /// Assegna indirizzi IPv4.
    pub has_v4: bool,
    /// Servizi dei nomi indicati insieme alla rete IPv6. Risponde solo il router.
    pub name_servers: Vec<Ipv6Addr>,
    /// Risponde a chi cerca un router IPv6.
    pub has_v6: bool,
    is_searched: bool,
    /// Bit che indicano la rete IPv6, per prove con valori errati.
    pub prefix_length: u8,
    /// Indirizzi assegnati o rinnovati finora.
    pub acknowledged: usize,
    /// Qualcuno ha chiesto di scollegare il cavo. Lo fa chi usa il router, che poi azzera la richiesta.
    pub is_unplug_requested: bool,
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
        let config = Config::new(CARD.into());
        let mut interface = Interface::new(config, &mut wire, Instant::ZERO);
        interface.update_ip_addrs(|list| {
            for (address, prefix) in [
                (IpAddress::Ipv4(address), 24),
                (IpAddress::Ipv6(LOCAL_V6), 64),
                (IpAddress::Ipv6(ROUTER_V6), 64),
                (IpAddress::Ipv4(PUBLIC), 32),
                (IpAddress::Ipv6(PUBLIC_V6), 128),
            ] {
                list.push(IpCidr::new(address, prefix)).unwrap();
            }
        });
        let mut sockets = SocketSet::new(Vec::new());
        let mut message_port = |port| sockets.add(message_socket(port, 8192));
        let dhcp = message_port(67);
        let names = message_port(53);
        let message_echo = message_port(ECHO);
        let message_bridge = message_port(BRIDGE);
        let message_cable = message_port(CABLE);
        let buffer = || tcp::SocketBuffer::new(vec![0; 8192]);
        let echoes = (0..ECHOES)
            .map(|_| sockets.add(tcp::Socket::new(buffer(), buffer())))
            .collect();
        let bridge = Bridge::new(&mut sockets);
        let sessions = (0..SESSIONS)
            .map(|_| (sockets.add(tcp::Socket::new(buffer(), buffer())), None))
            .collect();
        let private_names = (0..SESSIONS)
            .map(|_| (sockets.add(tcp::Socket::new(buffer(), buffer())), None))
            .collect();
        Self {
            address,
            wire,
            interface,
            sockets,
            dhcp,
            names,
            message_echo,
            message_bridge,
            message_cable,
            echoes,
            bridge,
            tls: tls::Server::new(nova_tls::provider()),
            sessions,
            vpn: None,
            web: None,
            has_lists: false,
            time: None,
            private_names,
            asked_names: [Vec::new(), Vec::new()],
            internet: None,
            watched: Vec::new(),
            forced: None,
            forced_router: None,
            has_v4: true,
            name_servers: vec![ROUTER_V6],
            has_v6: true,
            is_searched: false,
            prefix_length: 64,
            acknowledged: 0,
            is_unplug_requested: false,
        }
    }

    /// Come [`Self::new`], con il server della VPN.
    #[must_use]
    pub fn with_vpn(address: Ipv4Addr) -> Self {
        let mut router = Self::new(address);
        let messages = router.sockets.add(message_socket(vpn::PORT, 1 << 20));
        let control = router.sockets.add(message_socket(vpn::CONTROL, 8192));
        router.vpn = Some((Vpn::new(&mut router.interface), messages, control));
        router
    }

    /// Come [`Self::new`], con un server HTTP a ogni indirizzo del router, compreso [`PUBLIC`].
    #[must_use]
    pub fn with_web(address: Ipv4Addr, answer: web::Answer) -> Self {
        let mut router = Self::new(address);
        router.web = Some(web::Server::new(&mut router.sockets, answer));
        router
    }

    /// Come [`Self::new`], con il server di [`time`] e l'elenco dei certificati revocati. `date` è l'ora vera di adesso, dal 1970.
    #[must_use]
    pub fn with_time(address: Ipv4Addr, date: Duration) -> Self {
        let mut router = Self::new(address);
        let buffer = || tcp::SocketBuffer::new(vec![0; 8192]);
        let keys = (0..SESSIONS)
            .map(|_| {
                let socket = tcp::Socket::new(buffer(), buffer());
                (router.sockets.add(socket), None)
            })
            .collect();
        let port = router.sockets.add(message_socket(time::PORT, 8192));
        router.time = Some((time::Server::new(date), keys, port));
        router.with_lists()
    }

    /// Lo stesso router, con l'elenco dei certificati revocati su [`PUBLIC`].
    #[must_use]
    pub fn with_lists(mut self) -> Self {
        let answer = Box::new(sites::answer_list);
        self.web = Some(web::Server::new(&mut self.sockets, answer));
        self.has_lists = true;
        self
    }

    /// I nomi con cui si è chiesta l'ora finora, con [`Self::with_time`].
    #[must_use]
    pub fn asked_times(&self) -> &[String] {
        self.time.as_ref().map_or(&[], |(time, ..)| &time.asked)
    }

    /// I nomi chiesti finora, prima in chiaro e poi con una connessione cifrata.
    #[must_use]
    pub fn asked_names(&self) -> &[Vec<String>; 2] {
        &self.asked_names
    }

    /// Come [`Self::new`], con un indirizzo pubblico diverso per ogni nome. `dial` si collega davvero con chi risponde a
    /// quel nome: di solito [`sites::Sites`]. Restano come sono i nomi delle altre prove.
    #[must_use]
    pub fn with_internet(address: Ipv4Addr, dial: Dial) -> Self {
        let mut router = Self::new(address);
        // Quelle dell'eco cifrata occupano la stessa porta.
        router.sessions.clear();
        router.interface.set_any_ip(true);
        let routes = router.interface.routes_mut();
        routes.add_default_ipv4_route(PUBLIC).unwrap();
        router.internet = Some(Internet::new(&mut router.sockets, dial));
        router
    }

    /// Che cosa si è visto finora sul cavo con [`Self::with_vpn`].
    #[must_use]
    pub fn seen(&self) -> Option<&vpn::Seen> {
        self.vpn.as_ref().map(|(vpn, ..)| &vpn.seen)
    }

    /// Consegna un pacchetto al router, che lo elabora alla prossima chiamata di [`Self::poll`].
    pub fn receive(&mut self, packet: Vec<u8>) {
        self.is_searched |= is_search(&packet);
        if let Some((vpn, ..)) = &mut self.vpn {
            vpn.observe(&packet);
        }
        for (text, is_seen) in &mut self.watched {
            let text = text.as_bytes();
            *is_seen |= packet.windows(text.len()).any(|part| part == text);
        }
        self.wire.incoming.push_back(packet);
    }

    /// Elabora i pacchetti ricevuti e restituisce quelli da inviare. `now` non torna mai indietro.
    pub fn poll(&mut self, now: Duration) -> Vec<Vec<u8>> {
        let now = instant(now);
        self.interface.poll(now, &mut self.wire, &mut self.sockets);
        // I messaggi della VPN contengono altri pacchetti, e così le risposte.
        while self.decrypt() {
            self.serve(now);
        }
        self.serve(now);
        while self.encrypt() {
            self.interface.poll(now, &mut self.wire, &mut self.sockets);
        }
        std::mem::take(&mut self.wire.outgoing)
    }

    /// Risponde a tutto ciò che è arrivato.
    fn serve(&mut self, now: Instant) {
        self.interface.poll(now, &mut self.wire, &mut self.sockets);
        while self.assign() {}
        if std::mem::take(&mut self.is_searched) && self.has_v6 {
            self.advertise(ROUTER_V6, Duration::from_secs(u64::from(LEASE)));
        }
        self.answer_names();
        self.answer_private_names();
        self.echo();
        self.echo_encrypted();
        self.tell_time(now);
        if let Some(web) = &mut self.web {
            web.poll(&mut self.sockets);
        }
        if let Some(internet) = &mut self.internet {
            internet.poll(&mut self.sockets);
        }
        self.bridge.poll(&mut self.interface, &mut self.sockets);
        self.interface.poll(now, &mut self.wire, &mut self.sockets);
    }

    /// Decifra qualche messaggio della VPN. Falso se non ce ne sono.
    fn decrypt(&mut self) -> bool {
        /// Più pacchetti insieme non entrerebbero nelle code del router.
        const COUNT: usize = 8;
        let Some((vpn, messages, control)) = &mut self.vpn else {
            return false;
        };
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(*control);
        while let Ok((data, sender)) = socket.recv() {
            let answer = vpn.command(data);
            socket.send_slice(&answer, sender).unwrap();
        }
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(*messages);
        let mut count = 0;
        while count < COUNT
            && let Ok((data, sender)) = socket.recv()
        {
            count += 1;
            let source = SocketAddr::new(sender.endpoint.addr.into(), sender.endpoint.port);
            let data = data.to_vec();
            let (answers, packet) = vpn.receive(&data, source);
            for answer in answers {
                socket.send_slice(&answer, sender.endpoint).unwrap();
            }
            self.wire.incoming.extend(packet);
        }
        count > 0
    }

    /// Cifra i pacchetti diretti alla VPN. Falso se non ce ne sono.
    fn encrypt(&mut self) -> bool {
        let Some((vpn, messages, _)) = &mut self.vpn else {
            return false;
        };
        let is_plain = |frame: &mut Vec<u8>| frame.starts_with(TUNNEL_HARDWARE_ADDRESS.as_bytes());
        let plain: Vec<_> = self.wire.outgoing.extract_if(.., is_plain).collect();
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(*messages);
        let messages = plain.iter().filter_map(|frame| vpn.send(frame));
        let messages: Vec<_> = messages.collect();
        let mut has_work = !plain.is_empty();
        for message in messages.into_iter().chain(vpn.tick()) {
            if let Some(client) = vpn.client() {
                has_work = true;
                socket
                    .send_slice(&message, IpEndpoint::from(client))
                    .unwrap();
            }
        }
        has_work
    }

    /// Tempo massimo prima della prossima chiamata a [`Self::poll`], se non arrivano pacchetti.
    pub fn next_poll(&mut self, now: Duration) -> Option<Duration> {
        let delay = self.interface.poll_delay(instant(now), &self.sockets);
        let delay = delay.map(Duration::from);
        let vpn = self.vpn.as_ref().map(|(vpn, ..)| vpn.next_poll());
        let internet = self.internet.as_ref().and_then(Internet::next_poll);
        delay.into_iter().chain(vpn).chain(internet).min()
    }

    /// Comunica a tutti la rete IPv6, indicata dai primi 64 bit di `network`, e per quanto tempo vale. Zero
    /// la ritira.
    pub fn advertise(&mut self, network: Ipv6Addr, time: Duration) {
        let time = time.into();
        let mut prefix = network.octets();
        prefix[8..].fill(0);
        let servers: Vec<u8> = self
            .name_servers
            .iter()
            .flat_map(Ipv6Addr::octets)
            .collect();
        let message = Icmpv6Repr::Ndisc(NdiscRepr::RouterAdvert {
            hop_limit: 64,
            flags: NdiscRouterFlags::empty(),
            router_lifetime: time,
            reachable_time: smoltcp::time::Duration::ZERO,
            retrans_time: smoltcp::time::Duration::ZERO,
            lladdr: Some(CARD.into()),
            mtu: None,
            prefix_info: Some(NdiscPrefixInformation {
                prefix_len: self.prefix_length,
                flags: NdiscPrefixInfoFlags::ON_LINK | NdiscPrefixInfoFlags::ADDRCONF,
                valid_lifetime: time,
                preferred_lifetime: time,
                prefix: prefix.into(),
            }),
            name_servers: (!servers.is_empty()).then_some(NdiscRecursiveDns {
                lifetime: time,
                data: &servers,
            }),
        });
        let everyone = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 1);
        let header = Ipv6Repr {
            src_addr: LOCAL_V6,
            dst_addr: everyone,
            next_header: IpProtocol::Icmpv6,
            payload_len: message.buffer_len(),
            hop_limit: 255,
        };
        let length = 14 + header.buffer_len() + message.buffer_len();
        let mut frame = EthernetFrame::new_unchecked(vec![0; length]);
        frame.set_src_addr(CARD);
        frame.set_dst_addr(EthernetAddress([0x33, 0x33, 0, 0, 0, 1]));
        frame.set_ethertype(EthernetProtocol::Ipv6);
        let mut packet = Ipv6Packet::new_unchecked(frame.payload_mut());
        header.emit(&mut packet);
        message.emit(
            &LOCAL_V6,
            &everyone,
            &mut Icmpv6Packet::new_unchecked(packet.payload_mut()),
            &ChecksumCapabilities::default(),
        );
        self.wire.outgoing.push(frame.into_inner());
    }

    fn answer_names(&mut self) {
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(self.names);
        while let Ok((data, sender)) = socket.recv() {
            self.asked_names[0].push(names::asked(data));
            let internet = &mut self.internet;
            let has_lists = self.has_lists;
            let find = |name: &str| find(internet, has_lists, name);
            if let Some(answer) = names::answer(data, self.address, find) {
                socket.send_slice(&answer, sender).unwrap();
            }
        }
    }

    fn answer_private_names(&mut self) {
        let (address, asked) = (self.address, &mut self.asked_names[1]);
        let internet = &mut self.internet;
        let has_lists = self.has_lists;
        let answer = |_: &ServerConnection, message: &[u8]| {
            asked.push(names::asked(message.get(2..).unwrap_or_default()));
            names::answer_encrypted_with(message, address, |name| find(internet, has_lists, name))
        };
        let sessions = &mut self.private_names;
        serve_encrypted(
            &mut self.sockets,
            &self.tls,
            sessions,
            names::ENCRYPTED,
            answer,
        );
    }

    fn echo(&mut self) {
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(self.message_bridge);
        while let Ok((data, sender)) = socket.recv() {
            let (port, data) = data.split_first_chunk().unwrap();
            let target = IpEndpoint::new(sender.endpoint.addr, u16::from_le_bytes(*port));
            let data = data.to_vec();
            socket.send_slice(&data, target).unwrap();
        }
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(self.message_echo);
        while let Ok((data, sender)) = socket.recv() {
            let data = data.to_vec();
            // Anche con lo stesso indirizzo a cui il messaggio era diretto.
            socket.send_slice(&data, sender).unwrap();
        }
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(self.message_cable);
        while let Ok((data, sender)) = socket.recv() {
            self.is_unplug_requested |= !data.is_empty();
            let answer = [self.acknowledged as u8];
            socket.send_slice(&answer, sender.endpoint).unwrap();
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

    fn echo_encrypted(&mut self) {
        let echo = |_: &ServerConnection, text: &[u8]| text.to_vec();
        serve_encrypted(&mut self.sockets, &self.tls, &mut self.sessions, TLS, echo);
    }

    fn tell_time(&mut self, now: Instant) {
        let Some((time, keys, port)) = &mut self.time else {
            return;
        };
        let agree = |connection: &ServerConnection, text: &[u8]| time.agree(connection, text);
        serve_encrypted(&mut self.sockets, &self.tls, keys, time::KEYS, agree);
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(*port);
        while let Ok((data, sender)) = socket.recv() {
            let data = data.to_vec();
            let now = Duration::from_micros(now.total_micros().unsigned_abs());
            if let Some(answer) = time.tell(&data, now) {
                socket.send_slice(&answer, sender.endpoint).unwrap();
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
        if !self.has_v4 {
            return true;
        }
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

/// Fa avanzare le connessioni cifrate a una porta. A ogni parte di testo che arriva si risponde con `reply`.
#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
fn serve_encrypted(
    sockets: &mut SocketSet<'static>,
    tls: &tls::Server,
    sessions: &mut [EncryptedSocket],
    port: u16,
    mut reply: impl FnMut(&ServerConnection, &[u8]) -> Vec<u8>,
) {
    for (handle, session) in sessions {
        let socket = sockets.get_mut::<tcp::Socket<'_>>(*handle);
        if !socket.is_open() {
            *session = None;
            socket.listen(port).unwrap();
        }
        // Le risposte sono poco più lunghe di ciò che arriva, tranne la prima, con i certificati.
        while socket.can_recv() && socket.send_capacity() - socket.send_queue() > 4096 {
            let data = socket.recv(|data| {
                let count = data.len().min(1024);
                (count, data[..count].to_vec())
            });
            let session = session.get_or_insert_with(|| tls.accept());
            let answer = session.respond_knowing(&data.unwrap(), &mut reply);
            assert_eq!(socket.send_slice(&answer), Ok(answer.len()));
            if session.has_ended() {
                socket.close();
            }
        }
        if socket.state() == tcp::State::CloseWait && socket.recv_queue() == 0 {
            socket.close();
        }
    }
}

/// Porta UDP, con lo stesso spazio per ciò che arriva e ciò che parte.
#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
fn message_socket(port: u16, length: usize) -> udp::Socket<'static> {
    let buffer = || {
        let messages = vec![udp::PacketMetadata::EMPTY; length / 1024];
        udp::PacketBuffer::new(messages, vec![0; length])
    };
    let mut socket = udp::Socket::new(buffer(), buffer());
    socket.bind(port).unwrap();
    socket
}

/// Vero se un computer cerca i router IPv6.
fn is_search(packet: &[u8]) -> bool {
    let Ok(frame) = EthernetFrame::new_checked(packet) else {
        return false;
    };
    if frame.ethertype() != EthernetProtocol::Ipv6 {
        return false;
    }
    Ipv6Packet::new_checked(frame.payload()).is_ok_and(|packet| {
        let message = Icmpv6Packet::new_checked(packet.payload());
        packet.next_header() == IpProtocol::Icmpv6
            && message.is_ok_and(|message| message.msg_type() == Icmpv6Message::RouterSolicit)
    })
}
