//! Pacchetti in arrivo dalla rete. Una prova è una sequenza di pacchetti, ciascuno preceduto dalla propria
//! lunghezza; quella di partenza è una conversazione vera con la rete simulata.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use nova_ethernet::{Address, MAX_PACKET};
use nova_net_simulator::{ECHO, MANY, Router};
use nova_net_stack::{Connection, Link, Listener, Port, Query, Stack, Tunnel};

use super::Target;

pub(super) const TARGETS: &[Target] = &[
    Target {
        name: "rete",
        seeds: conversation,
        run: |data| receive(data, false),
        is_fixed: false,
    },
    Target {
        name: "vpn-pacchetti",
        seeds: conversation,
        run: |data| receive(data, true),
        is_fixed: false,
    },
];

const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);
/// Tempo tra un pacchetto e il successivo.
const STEP: Duration = Duration::from_millis(20);
const MAX_PACKETS: usize = 200;
/// Porta della VPN, su entrambi i computer.
const VPN: u16 = 51820;

#[derive(Default)]
struct Wire {
    incoming: VecDeque<Vec<u8>>,
    sent: Vec<Vec<u8>>,
}

impl Link for Wire {
    fn has_room(&self) -> bool {
        self.sent.len() < 64
    }

    fn send(&mut self, packet: &[u8]) {
        assert!(packet.len() <= MAX_PACKET, "pacchetto troppo lungo");
        self.sent.push(packet.to_vec());
    }

    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Option<usize> {
        let packet = self.incoming.pop_front()?;
        target[..packet.len()].copy_from_slice(&packet);
        Some(packet.len())
    }
}

/// Un computer che usa la rete in ogni modo previsto. Senza numeri casuali fa sempre le stesse richieste, quindi le
/// risposte registrate restano valide.
struct Computer {
    stack: Stack,
    wire: Wire,
    now: Duration,
    port: Option<Port>,
    listener: Option<Listener>,
    query: Option<Query>,
    connection: Option<Connection>,
    accepted: Vec<Connection>,
}

impl Computer {
    fn new() -> Self {
        let mut wire = Wire::default();
        let address = Address([2, 0, 0, 0, 0, 10]);
        let stack = Stack::new(address, [1; 32], [2; 8], Duration::ZERO, &mut wire);
        Self {
            stack,
            wire,
            now: Duration::ZERO,
            port: None,
            listener: None,
            query: None,
            connection: None,
            accepted: Vec::new(),
        }
    }

    fn step(&mut self) {
        self.now += STEP;
        self.stack.poll(self.now, &mut self.wire);
        if self.stack.configuration().is_some() {
            self.start();
        }
        let mut buffer = [0; 2048];
        if let Some(query) = self.query.take() {
            self.query = self.stack.answer(query).err();
        }
        if let Some(port) = &self.port
            && let Some((count, from)) = self.stack.receive_from(port, &mut buffer)
        {
            let _ = self.stack.send_to(port, &buffer[..count], from);
        }
        if let Some(listener) = &mut self.listener
            && let Some((connection, _)) = self.stack.accept(listener)
        {
            self.accepted.push(connection);
        }
        for connection in self.accepted.iter().chain(&self.connection) {
            let _ = self.stack.receive(connection, &mut buffer);
            let _ = self.stack.send(connection, b"NOVA");
        }
        let _ = self.stack.next_poll(self.now, &self.wire);
        let _ = self.stack.addresses_v6().count();
    }

    /// Appena c'è un indirizzo.
    fn start(&mut self) {
        if self.port.is_some() {
            return;
        }
        let any = |port| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port);
        self.port = self.stack.bind(any(5000)).ok();
        self.listener = self.stack.listen(any(80)).ok();
        self.query = self.stack.resolve(MANY).ok();
        let router = SocketAddr::new(ROUTER.into(), ECHO);
        self.connection = self.stack.connect(router).ok();
        if let Some(port) = &self.port {
            let _ = self.stack.send_to(port, b"prova", router);
        }
    }
}

fn conversation() -> Vec<Vec<u8>> {
    let mut computer = Computer::new();
    let mut router = Router::new(ROUTER);
    let mut data = Vec::new();
    for _ in 0..100 {
        computer.step();
        for packet in computer.wire.sent.drain(..) {
            router.receive(packet);
        }
        for packet in router.poll(computer.now) {
            data.extend((packet.len() as u16).to_le_bytes());
            data.extend(&packet);
            computer.wire.incoming.push_back(packet);
        }
    }
    vec![data]
}

/// Con `is_vpn` i pacchetti pari arrivano dal server di una VPN, che trasporta tutto il traffico.
fn receive(data: &[u8], is_vpn: bool) {
    let mut computer = Computer::new();
    if is_vpn {
        let result = computer.stack.set_tunnel(Some(&Tunnel {
            addresses: vec![Ipv4Addr::new(10, 0, 0, 10).into()],
            networks: vec![(Ipv4Addr::UNSPECIFIED.into(), 0)],
            name_servers: vec![ROUTER.into()],
            mtu: 1420,
            port: VPN,
            server: SocketAddr::new(ROUTER.into(), VPN),
            is_exclusive: true,
        }));
        assert_eq!(result, Ok(()));
    }
    let mut left = data;
    for index in 0..MAX_PACKETS {
        let Some((length, rest)) = left.split_first_chunk() else {
            break;
        };
        let length = usize::from(u16::from_le_bytes(*length))
            .min(MAX_PACKET)
            .min(rest.len());
        let (packet, rest) = rest.split_at(length);
        left = rest;
        let mut packet = packet.to_vec();
        repair(&mut packet);
        if is_vpn && index % 2 == 0 {
            computer
                .stack
                .receive_from_tunnel(packet.get(14..).unwrap_or_default());
        } else {
            computer.wire.incoming.push_back(packet);
        }
        computer.step();
        while computer.stack.next_for_tunnel().is_some() {}
        for packet in computer.wire.sent.drain(..) {
            assert!(!is_vpn || is_service(&packet), "uscito dalla VPN");
        }
    }
    // Il tempo passa anche per ciò che è rimasto a metà.
    for _ in 0..5 {
        computer.now += Duration::from_secs(30);
        computer.step();
        computer.wire.sent.clear();
    }
}

/// Vero se un pacchetto serve alla rete stessa, e può quindi passare fuori dalla VPN: ARP, DHCP e ICMPv6 o gruppi.
fn is_service(packet: &[u8]) -> bool {
    match (packet.get(12..14), packet.get(14..)) {
        (Some([8, 6]), _) => true,
        (Some([8, 0]), Some(packet)) => packet[9] == 17 && packet[22..24] == [0, 67],
        (Some([0x86, 0xdd]), Some(packet)) => matches!(packet[6], 0 | 58),
        _ => false,
    }
}

fn add(sum: u32, data: &[u8]) -> u32 {
    let words = data.chunks(2).map(|pair| {
        u32::from(u16::from_be_bytes([
            pair[0],
            pair.get(1).copied().unwrap_or(0),
        ]))
    });
    words.fold(sum, u32::wrapping_add)
}

fn finish(mut sum: u32) -> [u8; 2] {
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    (!(sum as u16)).to_be_bytes()
}

/// Ricalcola le somme di controllo di un pacchetto, come farebbe chiunque lo invii di proposito.
fn repair(packet: &mut [u8]) {
    const START: usize = 14;
    let Some(&[high, low]) = packet.get(12..14).and_then(<[u8]>::first_chunk) else {
        return;
    };
    let packet = &mut packet[START..];
    let (protocol, header, addresses) = match [high, low] {
        [8, 0] if packet.len() >= 20 => {
            let header = usize::from(packet[0] & 0xf) * 4;
            if header < 20 || header > packet.len() {
                return;
            }
            packet[10..12].fill(0);
            let sum = finish(add(0, &packet[..header]));
            packet[10..12].copy_from_slice(&sum);
            (packet[9], header, 12..20)
        }
        [0x86, 0xdd] if packet.len() >= 40 => (packet[6], 40, 8..40),
        _ => return,
    };
    let pseudo = add(0, &packet[addresses]);
    let content = &mut packet[header..];
    let at = match protocol {
        1 | 58 => 2,
        6 => 16,
        17 => 6,
        _ => return,
    };
    let Some(target) = content.get_mut(at..at + 2) else {
        return;
    };
    target.fill(0);
    let sum = if protocol == 1 {
        add(0, content)
    } else {
        add(pseudo + u32::from(protocol) + content.len() as u32, content)
    };
    content[at..at + 2].copy_from_slice(&finish(sum));
}
