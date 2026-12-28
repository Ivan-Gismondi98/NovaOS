//! Server `WireGuard` del router, che controlla anche che cosa gli arriva senza passare dalla VPN.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

use nova_wireguard::{Configuration, Packet, Tick, Tunnel};
use smoltcp::iface;
use smoltcp::wire::{
    EthernetFrame, EthernetProtocol, IpAddress, IpCidr, IpEndpoint, IpProtocol, Ipv4Packet,
    Ipv6Packet,
};

use crate::CARD;

/// Porta UDP del server.
pub const PORT: u16 = 51820;
/// Porta UDP dei comandi: vedere [`Command`].
pub const CONTROL: u16 = 11;
/// Indirizzi del router e di chi si collega, dentro la VPN.
pub const SERVER: Ipv4Addr = Ipv4Addr::new(10, 9, 0, 1);
pub const SERVER_V6: Ipv6Addr = Ipv6Addr::new(0xfd00, 9, 0, 0, 0, 0, 0, 1);
pub const CLIENT: Ipv4Addr = Ipv4Addr::new(10, 9, 0, 2);
pub const CLIENT_V6: Ipv6Addr = Ipv6Addr::new(0xfd00, 9, 0, 0, 0, 0, 0, 2);
/// Come `userland/nova-vpn-test`, che ha l'altra coppia: le chiavi sono quelle pubblicate nella RFC 7748, capitolo 6.1.
const CONFIGURATION: &str = "[Interface]\n\
    PrivateKey = XasIfmJKikt54X+Lg4AO5m87sSkmGLb9HC+LJ/+I4Os=\n\
    Address = 10.9.0.1/32, fd00:9::1/128\n\
    [Peer]\n\
    PublicKey = hSDwCYkwp1R0i33ctD73Wg2/Og0mOBr066SpjqqbTmo=\n\
    PresharedKey = AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA=\n\
    AllowedIPs = 10.9.0.2/32, fd00:9::2/128\n\
    Endpoint = 192.0.2.1:51820\n";
const MTU: usize = 1420;
const TICK: Duration = Duration::from_millis(250);

/// Un comando è lungo due byte.
enum Command {
    /// Dal prossimo collegamento conta i pacchetti che dovevano passare dalla VPN, e invece si leggono sul cavo.
    /// Con zero riguarda solo le reti raggiunte dalla VPN parziale, altrimenti tutto.
    Watch(bool),
    /// Ignora i messaggi della VPN per questi secondi.
    Silence(u8),
    /// Smette di contare. Risponde con pacchetti visibili e messaggi della VPN, su quattro byte ciascuno.
    Report,
}

impl Command {
    fn decode(data: &[u8]) -> Option<Self> {
        match *data {
            [1, what] => Some(Self::Watch(what != 0)),
            [2, seconds] => Some(Self::Silence(seconds)),
            [3, _] => Some(Self::Report),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Watch {
    No,
    /// Attende il primo messaggio della VPN.
    Ready(bool),
    Active(bool),
}

/// Che cosa si è visto sul cavo, dall'inizio.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// Pacchetti che dovevano passare dalla VPN.
    pub visible: u32,
    /// Messaggi della VPN.
    pub encrypted: u32,
    /// Descrizione dei primi pacchetti visibili.
    pub what: Vec<String>,
}

pub(crate) struct Vpn {
    tunnel: Tunnel,
    /// Da dove è arrivato l'ultimo messaggio valido.
    client: Option<SocketAddr>,
    watch: Watch,
    silent_until: Option<Instant>,
    next_tick: Instant,
    pub(crate) seen: Seen,
}

#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
impl Vpn {
    pub(crate) fn new(interface: &mut iface::Interface) -> Self {
        let configuration = Configuration::parse(CONFIGURATION.as_bytes()).unwrap();
        let mut tunnel = Tunnel::new(&configuration).unwrap();
        // La richiesta non parte: è l'altro a collegarsi.
        let _ = tunnel.connect();
        interface.set_tunnel(Some(iface::Tunnel {
            networks: vec![
                IpCidr::new(CLIENT.into(), 32),
                IpCidr::new(CLIENT_V6.into(), 128),
            ],
            addresses: vec![SERVER.into(), SERVER_V6.into()],
            mtu: MTU,
            port: PORT,
            server: IpEndpoint::new(IpAddress::Ipv4(Ipv4Addr::UNSPECIFIED), PORT),
        }));
        Self {
            tunnel,
            client: None,
            watch: Watch::No,
            silent_until: None,
            next_tick: Instant::now(),
            seen: Seen::default(),
        }
    }

    /// Esegue un comando e restituisce la risposta.
    pub(crate) fn command(&mut self, data: &[u8]) -> Vec<u8> {
        match Command::decode(data).unwrap() {
            Command::Watch(everything) => self.watch = Watch::Ready(everything),
            Command::Silence(seconds) => {
                self.silent_until = Some(Instant::now() + Duration::from_secs(seconds.into()));
            }
            Command::Report => self.watch = Watch::No,
        }
        [self.seen.visible, self.seen.encrypted]
            .map(u32::to_le_bytes)
            .concat()
    }

    /// Osserva ciò che arriva dal cavo.
    pub(crate) fn observe(&mut self, frame: &[u8]) {
        let Some(packet) = Visible::read(frame) else {
            return;
        };
        if refuses_message(frame) {
            return;
        }
        if packet.protocol == IpProtocol::Udp && packet.port == PORT {
            self.seen.encrypted += 1;
            if let Watch::Ready(everything) = self.watch {
                self.watch = Watch::Active(everything);
            }
            return;
        }
        let Watch::Active(everything) = self.watch else {
            return;
        };
        let is_command = packet.protocol == IpProtocol::Udp && packet.port == CONTROL;
        let is_for_vpn = match packet.target {
            _ if everything => true,
            IpAddr::V4(address) => address.octets()[..3] == SERVER.octets()[..3],
            IpAddr::V6(address) => address.segments()[..4] == SERVER_V6.segments()[..4],
        };
        if is_for_vpn && !is_command {
            self.seen.visible += 1;
            if self.seen.what.len() < 20 {
                self.seen.what.push(format!("{packet:?}"));
            }
        }
    }

    /// Messaggio arrivato alla porta del server. Restituisce ciò che va inviato e il pacchetto contenuto, come se
    /// arrivasse dal cavo.
    pub(crate) fn receive(
        &mut self,
        message: &[u8],
        source: SocketAddr,
    ) -> (Vec<Packet>, Option<Vec<u8>>) {
        if self.is_silent() {
            return (Vec::new(), None);
        }
        let received = self.tunnel.receive(source, Packet::copy_from(message));
        self.client = Some(source);
        (received.send, received.packet.map(|packet| frame(&packet)))
    }

    /// Cifra un pacchetto diretto alla VPN, che contiene anche l'intestazione Ethernet.
    pub(crate) fn send(&mut self, frame: &[u8]) -> Option<Packet> {
        let message = self.tunnel.send(Packet::copy_from(&frame[14..])).unwrap();
        message.filter(|_| !self.is_silent())
    }

    pub(crate) fn tick(&mut self) -> Option<Packet> {
        if Instant::now() < self.next_tick {
            return None;
        }
        self.next_tick = Instant::now() + TICK;
        let message = match self.tunnel.tick() {
            Tick::Nothing => None,
            Tick::Send(message) => Some(message),
            Tick::Unreachable => {
                let _ = self.tunnel.connect();
                None
            }
        };
        message.filter(|_| !self.is_silent())
    }

    pub(crate) fn client(&self) -> Option<SocketAddr> {
        self.client
    }

    pub(crate) fn next_poll(&self) -> Duration {
        self.next_tick.saturating_duration_since(Instant::now())
    }

    fn is_silent(&self) -> bool {
        self.silent_until.is_some_and(|end| Instant::now() < end)
    }
}

fn frame(packet: &[u8]) -> Vec<u8> {
    let mut frame = EthernetFrame::new_unchecked(vec![0; 14 + packet.len()]);
    frame.set_src_addr(iface::TUNNEL_HARDWARE_ADDRESS);
    frame.set_dst_addr(CARD);
    frame.set_ethertype(if packet[0] >> 4 == 4 {
        EthernetProtocol::Ipv4
    } else {
        EthernetProtocol::Ipv6
    });
    frame.payload_mut().copy_from_slice(packet);
    frame.into_inner()
}

/// Vero per la risposta a un messaggio cifrato arrivato dopo la fine della VPN, quando la sua porta è chiusa. Ne ripete
/// l'inizio, che resta cifrato.
fn refuses_message(frame: &[u8]) -> bool {
    const PORT_UNREACHABLE: [u8; 2] = [3, 3];
    const ICMP_HEADER: usize = 8;
    let refused = || {
        let frame = EthernetFrame::new_checked(frame).ok()?;
        let packet = Ipv4Packet::new_checked(frame.payload()).ok()?;
        let content = packet.payload();
        if packet.next_header() != IpProtocol::Icmp || !content.starts_with(&PORT_UNREACHABLE) {
            return None;
        }
        // Il messaggio ripetuto può essere incompleto: basta la porta da cui era partito.
        let repeated = content.get(ICMP_HEADER..)?;
        let header = usize::from(repeated.first()? & 0xf) * 4;
        let is_udp = *repeated.get(9)? == u8::from(IpProtocol::Udp);
        let port = repeated.get(header..header + 2)?;
        Some(is_udp && port == PORT.to_be_bytes())
    };
    refused().unwrap_or(false)
}

/// Pacchetto IP che chiunque sul cavo può leggere, tranne quelli che servono alla rete stessa.
#[derive(Debug)]
struct Visible {
    #[expect(dead_code, reason = "compare nella descrizione")]
    source: IpAddr,
    target: IpAddr,
    protocol: IpProtocol,
    /// Porta di destinazione, con UDP e TCP.
    port: u16,
}

impl Visible {
    fn read(frame: &[u8]) -> Option<Self> {
        let frame = EthernetFrame::new_checked(frame).ok()?;
        let (source, target, protocol, content): (IpAddr, IpAddr, _, &[u8]) =
            match frame.ethertype() {
                EthernetProtocol::Ipv4 => {
                    let packet = Ipv4Packet::new_checked(frame.payload()).ok()?;
                    let addresses = (packet.src_addr(), packet.dst_addr());
                    let protocol = packet.next_header();
                    (
                        addresses.0.into(),
                        addresses.1.into(),
                        protocol,
                        packet.payload(),
                    )
                }
                EthernetProtocol::Ipv6 => {
                    let packet = Ipv6Packet::new_checked(frame.payload()).ok()?;
                    let addresses = (packet.src_addr(), packet.dst_addr());
                    let protocol = packet.next_header();
                    (
                        addresses.0.into(),
                        addresses.1.into(),
                        protocol,
                        packet.payload(),
                    )
                }
                _ => return None,
            };
        let port = match protocol {
            // La posizione è la stessa per TCP.
            IpProtocol::Udp | IpProtocol::Tcp => {
                u16::from_be_bytes([*content.get(2)?, *content.get(3)?])
            }
            _ => 0,
        };
        // Indirizzi della rete locale: DHCP, ricerca dei vicini e gruppi.
        let is_service = match protocol {
            IpProtocol::Udp => port == 67,
            IpProtocol::Icmpv6 => content.first().is_some_and(|kind| *kind >= 130),
            IpProtocol::Igmp | IpProtocol::HopByHop => true,
            _ => false,
        };
        (!is_service).then_some(Self {
            source,
            target,
            protocol,
            port,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::Router;

    /// Pacchetto UDP del client verso una porta del router.
    fn message(target: Ipv4Addr, port: u16, content: &[u8]) -> Vec<u8> {
        let length = 28 + content.len();
        let mut packet = Ipv4Packet::new_unchecked(vec![0; length]);
        packet.set_version(4);
        packet.set_header_len(20);
        packet.set_total_len(length as u16);
        packet.set_hop_limit(64);
        packet.set_next_header(IpProtocol::Udp);
        packet.set_src_addr(Ipv4Addr::new(10, 0, 2, 15));
        packet.set_dst_addr(target);
        packet.fill_checksum();
        let data = packet.payload_mut();
        data[..2].copy_from_slice(&5000_u16.to_be_bytes());
        data[2..4].copy_from_slice(&port.to_be_bytes());
        data[4..6].copy_from_slice(&(8 + content.len() as u16).to_be_bytes());
        data[8..].copy_from_slice(content);
        frame(&packet.into_inner())
    }

    #[test]
    fn packets_outside_the_vpn_are_counted() {
        let router = Ipv4Addr::new(10, 0, 2, 2);
        for (everything, expected) in [(1, [0, 2, 3, 3]), (0, [0, 0, 1, 1])] {
            let mut simulator = Router::with_vpn(router);
            // La richiesta DHCP qui sotto non è valida.
            simulator.has_v4 = false;
            let mut time = Duration::ZERO;
            let mut send = |packet| {
                simulator.receive(packet);
                time += Duration::from_millis(1);
                simulator.poll(time);
                simulator.seen().unwrap().clone()
            };
            send(message(router, CONTROL, &[1, everything]));
            // La VPN non è ancora in uso.
            assert_eq!(send(message(router, 7, b"prima")).visible, expected[0]);
            let seen = send(message(router, PORT, b"cifrato"));
            assert_eq!((seen.visible, seen.encrypted), (expected[0], 1));
            send(message(router, 7, b"durante"));
            assert_eq!(send(message(router, 80, b"")).visible, expected[1]);
            // DHCP serve alla rete stessa.
            assert_eq!(send(message(router, 67, &[0; 300])).visible, expected[1]);
            let seen = send(message(SERVER, 7, b"dentro"));
            assert_eq!(seen.visible, expected[2]);
            assert_eq!(seen.what.len(), expected[2] as usize);
            send(message(router, CONTROL, &[3, 0]));
            assert_eq!(send(message(router, 7, b"dopo")).visible, expected[3]);
        }
    }
}
