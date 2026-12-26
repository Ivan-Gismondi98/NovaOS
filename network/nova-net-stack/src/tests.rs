//! Prove su una rete simulata: un router, che assegna gli indirizzi e risponde, e più computer. Il
//! tempo è simulato, quindi anche le attese lunghe durano poco.

extern crate std;

use alloc::collections::VecDeque;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::net::{Ipv4Addr, SocketAddrV4};
use core::time::Duration;

use nova_ethernet::{Address, MAX_PACKET};
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::socket::{tcp, udp};
use smoltcp::time::Instant;
use smoltcp::wire::{
    DhcpMessageType, DhcpPacket, DhcpRepr, EthernetAddress, IpAddress, IpCidr, IpEndpoint,
    IpProtocol, Ipv4Packet, TcpPacket, UdpPacket,
};

use crate::link::{Adapter, Buffers};
use crate::{Configuration, Connection, Link, Refusal, Stack, State};

const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);
const MASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);
const LEASE: u32 = 600;

/// Cavo comune: ogni pacchetto raggiunge tutti gli altri.
#[derive(Default)]
struct Cable {
    queues: Vec<VecDeque<Vec<u8>>>,
    sent: usize,
    /// Perde un pacchetto ogni tanti; zero per nessuno.
    loss: usize,
    disconnected: bool,
}

struct Plug {
    cable: Rc<RefCell<Cable>>,
    index: usize,
}

impl Plug {
    fn new(cable: &Rc<RefCell<Cable>>) -> Self {
        let mut inner = cable.borrow_mut();
        inner.queues.push(VecDeque::new());
        Self {
            cable: cable.clone(),
            index: inner.queues.len() - 1,
        }
    }
}

impl Link for Plug {
    fn has_room(&self) -> bool {
        let cable = self.cable.borrow();
        cable.queues.iter().all(|queue| queue.len() < 64)
    }

    fn send(&mut self, packet: &[u8]) {
        let mut cable = self.cable.borrow_mut();
        cable.sent += 1;
        if cable.disconnected || cable.loss > 0 && cable.sent.is_multiple_of(cable.loss) {
            return;
        }
        for (index, queue) in cable.queues.iter_mut().enumerate() {
            if index != self.index {
                queue.push_back(packet.to_vec());
            }
        }
    }

    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Option<usize> {
        let packet = self.cable.borrow_mut().queues[self.index].pop_front()?;
        target[..packet.len()].copy_from_slice(&packet);
        Some(packet.len())
    }
}

/// Assegna indirizzi, da .10 in poi, e rimanda indietro ciò che riceve alla porta 7.
struct Router {
    plug: Plug,
    interface: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    echo: SocketHandle,
    message_echo: SocketHandle,
    buffers: Buffers,
    /// Indirizzo da assegnare, per prove con valori errati.
    forced: Option<Ipv4Addr>,
    forced_router: Option<Ipv4Addr>,
    acknowledged: usize,
}

impl Router {
    fn new(cable: &Rc<RefCell<Cable>>) -> Self {
        let mut plug = Plug::new(cable);
        let mut buffers = Buffers::EMPTY;
        let config = Config::new(EthernetAddress([2, 0, 0, 0, 0, 1]).into());
        let mut adapter = Adapter {
            link: &mut plug,
            buffers: &mut buffers,
        };
        let mut interface = Interface::new(config, &mut adapter, Instant::ZERO);
        interface.update_ip_addrs(|list| {
            list.push(IpCidr::new(IpAddress::Ipv4(ROUTER), 24)).unwrap();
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
        let message_echo = message_port(7);
        let buffer = || tcp::SocketBuffer::new(vec![0; 8192]);
        let echo = sockets.add(tcp::Socket::new(buffer(), buffer()));
        Self {
            plug,
            interface,
            sockets,
            dhcp,
            echo,
            message_echo,
            buffers,
            forced: None,
            forced_router: None,
            acknowledged: 0,
        }
    }

    fn poll(&mut self, now: Duration) {
        let now = Instant::from_micros(now.as_micros() as i64);
        let mut adapter = Adapter {
            link: &mut self.plug,
            buffers: &mut self.buffers,
        };
        self.interface.poll(now, &mut adapter, &mut self.sockets);
        self.assign();
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(self.message_echo);
        while let Ok((data, sender)) = socket.recv() {
            let data = data.to_vec();
            socket.send_slice(&data, sender.endpoint).unwrap();
        }
        let socket = self.sockets.get_mut::<tcp::Socket<'_>>(self.echo);
        if !socket.is_open() {
            socket.listen(7).unwrap();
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
        } else if socket.state() == State::CloseWait && socket.recv_queue() == 0 {
            socket.close();
        }
        let mut adapter = Adapter {
            link: &mut self.plug,
            buffers: &mut self.buffers,
        };
        self.interface.poll(now, &mut adapter, &mut self.sockets);
    }

    fn assign(&mut self) {
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(self.dhcp);
        let Ok((data, _)) = socket.recv() else {
            return;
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
            _ => return,
        };
        let last = request.client_hardware_address.0[5];
        let answer = DhcpRepr {
            message_type,
            your_ip: self.forced.unwrap_or(Ipv4Addr::new(10, 0, 0, last)),
            server_ip: ROUTER,
            router: Some(self.forced_router.unwrap_or(ROUTER)),
            subnet_mask: Some(MASK),
            server_identifier: Some(ROUTER),
            dns_servers: Some(core::iter::once(ROUTER).collect()),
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
    }
}

struct Computer {
    plug: Plug,
    stack: Stack,
}

struct Network {
    cable: Rc<RefCell<Cable>>,
    router: Router,
    computers: Vec<Computer>,
    now: Duration,
}

impl Network {
    /// Rete con i computer indicati, che hanno già un indirizzo.
    fn new(count: u8) -> Self {
        let mut network = Self::without_addresses(count);
        network.run_until("indirizzi", |network| {
            let mut computers = network.computers.iter();
            computers.all(|computer| computer.stack.configuration().is_some())
        });
        network
    }

    fn without_addresses(count: u8) -> Self {
        let cable = Rc::default();
        let router = Router::new(&cable);
        let computers = (0..count).map(|index| {
            let mut plug = Plug::new(&cable);
            let address = Address([2, 0, 0, 0, 0, 10 + index]);
            let stack = Stack::new(address, u64::from(index) << 40, Duration::ZERO, &mut plug);
            Computer { plug, stack }
        });
        let computers = computers.collect();
        Self {
            cable,
            router,
            computers,
            now: Duration::ZERO,
        }
    }

    fn step(&mut self) {
        self.now += Duration::from_millis(1);
        for computer in &mut self.computers {
            computer.stack.poll(self.now, &mut computer.plug);
        }
        self.router.poll(self.now);
    }

    fn run(&mut self, time: Duration) {
        let end = self.now + time;
        while self.now < end {
            self.step();
        }
    }

    #[track_caller]
    fn run_until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let end = self.now + Duration::from_secs(200);
        while !done(self) {
            assert!(self.now < end, "{what}: tempo scaduto");
            self.step();
        }
    }

    /// Invia dati all'eco del router e controlla che tornino uguali.
    fn echo(&mut self, connection: &Connection, length: usize) {
        let data: Vec<u8> = (0..length).map(|index| ((index * 31) >> 3) as u8).collect();
        let (mut sent, mut received) = (0, Vec::new());
        self.run_until("eco", |network| {
            let stack = &mut network.computers[0].stack;
            sent += stack.send(connection, &data[sent..]).unwrap();
            let mut target = [0; 700];
            loop {
                let count = stack.receive(connection, &mut target).unwrap();
                received.extend_from_slice(&target[..count]);
                if count == 0 {
                    break received.len() == length;
                }
            }
        });
        assert!(received == data, "eco diversa");
    }

    fn connect(&mut self, remote: SocketAddrV4) -> Connection {
        let connection = self.computers[0].stack.connect(remote).unwrap();
        self.run_until("connessione", |network| {
            network.computers[0].stack.state(&connection) == State::Established
        });
        connection
    }
}

const ECHO: SocketAddrV4 = SocketAddrV4::new(ROUTER, 7);

#[test]
fn addresses_come_from_the_network_and_are_renewed() {
    let mut network = Network::new(2);
    for (index, computer) in network.computers.iter().enumerate() {
        let expected = Configuration {
            address: Ipv4Addr::new(10, 0, 0, 10 + index as u8),
            prefix: 24,
            router: Some(ROUTER),
            name_servers: [Some(ROUTER), None, None],
        };
        assert_eq!(computer.stack.configuration(), Some(&expected));
    }
    let before = network.router.acknowledged;
    network.run(Duration::from_secs(u64::from(LEASE)));
    assert!(network.router.acknowledged >= before + 2);
    assert!(network.computers[0].stack.configuration().is_some());

    // Senza risposte l'indirizzo scade, e torna quando torna il cavo.
    network.cable.borrow_mut().disconnected = true;
    network.run(Duration::from_secs(u64::from(LEASE) + 10));
    assert_eq!(network.computers[0].stack.configuration(), None);
    assert!(matches!(
        network.computers[0].stack.connect(ECHO),
        Err(Refusal::NoAddress)
    ));
    network.cable.borrow_mut().disconnected = false;
    network.run_until("nuovo indirizzo", |network| {
        network.computers[0].stack.configuration().is_some()
    });
}

#[test]
fn unusable_addresses_are_refused() {
    for address in [
        Ipv4Addr::UNSPECIFIED,
        Ipv4Addr::BROADCAST,
        Ipv4Addr::LOCALHOST,
        Ipv4Addr::new(224, 0, 0, 5),
        Ipv4Addr::new(10, 0, 0, 0),
        Ipv4Addr::new(10, 0, 0, 255),
    ] {
        let mut network = Network::without_addresses(1);
        network.router.forced = Some(address);
        network.run(Duration::from_secs(30));
        assert_eq!(
            network.computers[0].stack.configuration(),
            None,
            "{address}"
        );
    }
}

/// Il computer usa l'indirizzo ricevuto, ma resta nella rete locale.
#[test]
fn unusable_routers_are_ignored() {
    for router in [
        Ipv4Addr::UNSPECIFIED,
        Ipv4Addr::BROADCAST,
        Ipv4Addr::new(10, 0, 0, 10),
        Ipv4Addr::new(10, 0, 0, 255),
        Ipv4Addr::new(10, 0, 1, 1),
        Ipv4Addr::new(224, 0, 0, 5),
    ] {
        let mut network = Network::without_addresses(1);
        network.router.forced_router = Some(router);
        network.run_until("indirizzo", |network| {
            network.computers[0].stack.configuration().is_some()
        });
        let stack = &mut network.computers[0].stack;
        assert_eq!(stack.configuration().unwrap().router, None, "{router}");
        let far = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 1), 80);
        let connection = stack.connect(far).unwrap();
        network.run_until("irraggiungibile", |network| {
            network.computers[0].stack.state(&connection) == State::Closed
        });
        let connection = network.connect(ECHO);
        network.echo(&connection, 1000);
    }
}

#[test]
fn connections_carry_data_even_when_packets_are_lost() {
    for loss in [0, 13] {
        let mut network = Network::new(1);
        let connection = network.connect(ECHO);
        network.cable.borrow_mut().loss = loss;
        network.echo(&connection, 200_000);
        let stack = &mut network.computers[0].stack;
        let [local, remote] = stack.addresses(&connection).unwrap();
        assert_eq!((*local.ip(), remote), (Ipv4Addr::new(10, 0, 0, 10), ECHO));
        // L'altra parte vede la fine e chiude a sua volta.
        stack.finish(&connection);
        assert_eq!(stack.send(&connection, b"altro"), Err(Refusal::Closed));
        network.run_until("fine", |network| {
            let stack = &mut network.computers[0].stack;
            stack.receive(&connection, &mut [0; 8]) == Err(Refusal::Ended)
        });
        network.computers[0].stack.close(connection);
        network.run(Duration::from_secs(20));
        assert_eq!(network.computers[0].stack.count(), 1, "solo DHCP");
    }
}

#[test]
fn computers_accept_connections() {
    let mut network = Network::new(2);
    let mut listener = network.computers[1].stack.listen(80).unwrap();
    let again = network.computers[1].stack.listen(80);
    assert!(matches!(again, Err(Refusal::InUse)));
    let server = SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 11), 80);
    // Più connessioni di quante possano attendere insieme.
    for number in 0..10_u8 {
        let client = network.connect(server);
        let mut accepted = None;
        network.run_until("accettazione", |network| {
            accepted = network.computers[1].stack.accept(&mut listener);
            accepted.is_some()
        });
        let (connection, sender) = accepted.unwrap();
        assert_eq!(*sender.ip(), Ipv4Addr::new(10, 0, 0, 10));
        let sent = network.computers[1].stack.send(&connection, &[number; 9]);
        assert_eq!(sent, Ok(9));
        network.computers[1].stack.close(connection);
        let mut data = [0; 20];
        network.run_until("dati", |network| {
            network.computers[0].stack.receive(&client, &mut data) == Ok(9)
        });
        assert_eq!(data[..9], [number; 9]);
        network.computers[0].stack.close(client);
    }
    network.computers[1].stack.stop(listener);
    // Nessuno ascolta più: la connessione è rifiutata subito.
    let client = network.computers[0].stack.connect(server).unwrap();
    let start = network.now;
    network.run_until("rifiuto", |network| {
        network.computers[0].stack.state(&client) == State::Closed
    });
    assert!(network.now - start < Duration::from_secs(5));
    let listener = network.computers[1].stack.listen(80).unwrap();
    network.computers[1].stack.stop(listener);
    network.computers[0].stack.close(client);
    network.run(Duration::from_secs(20));
    for computer in &network.computers {
        assert_eq!(computer.stack.count(), 1);
    }
}

#[test]
fn abandoned_connections_end() {
    let mut network = Network::new(2);
    let mut listener = network.computers[1].stack.listen(80).unwrap();
    let server = SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 11), 80);
    let client = network.connect(server);
    let mut accepted = None;
    network.run_until("accettazione", |network| {
        accepted = network.computers[1].stack.accept(&mut listener);
        accepted.is_some()
    });
    let (server, _) = accepted.unwrap();
    // L'altra parte continua a inviare e non conclude mai.
    network.computers[0].stack.close(client);
    for _ in 0..70 {
        let sent = network.computers[1].stack.send(&server, &[1; 20_000]);
        assert!(sent.is_ok_and(|count| count > 0) || network.computers[0].stack.count() == 1);
        network.run(Duration::from_secs(1));
    }
    assert_eq!(network.computers[0].stack.count(), 1);
    assert_eq!(network.computers[1].stack.state(&server), State::Closed);
}

#[test]
fn silent_connections_end() {
    let mut network = Network::new(1);
    let connection = network.connect(ECHO);
    network.cable.borrow_mut().disconnected = true;
    let stack = &mut network.computers[0].stack;
    assert_eq!(stack.send(&connection, b"dati"), Ok(4));
    network.run_until("silenzio", |network| {
        network.computers[0].stack.state(&connection) == State::Closed
    });
    // Un indirizzo che non esiste.
    network.cable.borrow_mut().disconnected = false;
    let nobody = SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 200), 80);
    let other = network.computers[0].stack.connect(nobody).unwrap();
    network.run_until("nessuno", |network| {
        network.computers[0].stack.state(&other) == State::Closed
    });
}

#[test]
fn messages_keep_their_boundaries() {
    let mut network = Network::new(1);
    let stack = &mut network.computers[0].stack;
    let port = stack.bind(0).unwrap();
    assert!(stack.number(&port) >= 49152);
    let used = stack.number(&port);
    assert_eq!(stack.bind(used).err(), Some(Refusal::InUse));
    let long = [7; Stack::MAX_MESSAGE + 1];
    assert_eq!(stack.send_to(&port, &long, ECHO), Err(Refusal::Length));
    for length in [0, 1, 500, Stack::MAX_MESSAGE] {
        let data = vec![length as u8; length];
        let stack = &mut network.computers[0].stack;
        assert_eq!(stack.send_to(&port, &data, ECHO), Ok(true));
        let mut target = [0; 2000];
        let mut received = None;
        network.run_until("messaggio", |network| {
            let stack = &mut network.computers[0].stack;
            received = stack.receive_from(&port, &mut target);
            received.is_some()
        });
        assert_eq!(received, Some((length, ECHO)));
        assert_eq!(target[..length], data);
    }
    let stack = &mut network.computers[0].stack;
    let sent = (0..100).filter(|_| stack.send_to(&port, &[1; 100], ECHO) == Ok(true));
    assert!((1..100).contains(&sent.count()));
    stack.unbind(port);
    assert_eq!(stack.count(), 1);
}

#[test]
fn wrong_destinations_and_too_many_connections_are_refused() {
    let mut network = Network::new(1);
    let stack = &mut network.computers[0].stack;
    let port = stack.bind(0).unwrap();
    for (address, number) in [
        (Ipv4Addr::UNSPECIFIED, 80),
        (Ipv4Addr::new(224, 0, 0, 1), 80),
        (Ipv4Addr::LOCALHOST, 80),
        (ROUTER, 0),
    ] {
        let remote = SocketAddrV4::new(address, number);
        assert_eq!(stack.connect(remote).err(), Some(Refusal::Address));
        assert_eq!(stack.send_to(&port, &[], remote), Err(Refusal::Address));
    }
    let broadcast = SocketAddrV4::new(Ipv4Addr::BROADCAST, 80);
    assert_eq!(stack.connect(broadcast).err(), Some(Refusal::Address));
    assert_eq!(stack.listen(0).err(), Some(Refusal::Address));
    let refusal = (0..1000).find_map(|_| stack.connect(ECHO).err());
    assert_eq!(refusal, Some(Refusal::Full));
}

fn fix_checksums(packet: &mut [u8]) {
    let Ok(mut packet) = Ipv4Packet::new_checked(packet) else {
        return;
    };
    packet.fill_checksum();
    let addresses = [packet.src_addr(), packet.dst_addr()].map(IpAddress::Ipv4);
    let protocol = packet.next_header();
    let content = packet.payload_mut();
    match protocol {
        IpProtocol::Tcp => {
            if let Ok(mut content) = TcpPacket::new_checked(content) {
                content.fill_checksum(&addresses[0], &addresses[1]);
            }
        }
        IpProtocol::Udp => {
            if let Ok(mut content) = UdpPacket::new_checked(content) {
                content.fill_checksum(&addresses[0], &addresses[1]);
            }
        }
        _ => {}
    }
}

/// Computer con una connessione attiva, una porta in ascolto e una copia di ciò che è passato sul cavo.
/// È sempre uguale, compresi i numeri che dovrebbero essere casuali.
fn sample_traffic() -> (Network, Vec<Vec<u8>>) {
    let mut network = Network::new(1);
    let mut spy = Plug::new(&network.cable);
    network.computers[0].stack.restart();
    network.run(Duration::from_millis(100));
    network.run_until("indirizzo", |network| {
        network.computers[0].stack.configuration().is_some()
    });
    let connection = network.connect(ECHO);
    network.computers[0].stack.listen(80).unwrap();
    network.echo(&connection, 20_000);
    let mut samples = Vec::new();
    let mut packet = [0; MAX_PACKET];
    while let Some(length) = spy.receive(&mut packet) {
        samples.push(packet[..length].to_vec());
    }
    assert!(samples.len() > 20);
    (network, samples)
}

/// Pacchetti alterati, troncati e ripetuti non fermano nulla.
#[test]
fn malformed_packets_are_harmless() {
    const ROUNDS: usize = 40;
    let mut state = 0x2545_f491_4f6c_dd13_u64;
    let mut random = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 16) as usize % limit
    };
    let mut answers = 0;
    for _ in 0..ROUNDS {
        let (mut network, samples) = sample_traffic();
        let before = network.cable.borrow().sent;
        for _ in 0..1000 {
            let mut packet = samples[random(samples.len())].clone();
            for _ in 0..random(4) {
                // Quasi sempre nelle intestazioni, dove conta.
                let limit = if random(4) == 0 { packet.len() } else { 60 };
                let index = random(limit.min(packet.len()));
                packet[index] = random(256) as u8;
            }
            if random(4) == 0 {
                packet.truncate(random(packet.len()).max(14));
            }
            // Il destinatario è sempre il computer in prova.
            packet[..6].copy_from_slice(&[2, 0, 0, 0, 0, 10]);
            // Con i controlli giusti l'errore raggiunge anche i protocolli superiori.
            if random(8) != 0 {
                fix_checksums(&mut packet[14..]);
            }
            network.cable.borrow_mut().queues[1].push_back(packet);
            let computer = &mut network.computers[0];
            network.now += Duration::from_micros(100);
            computer.stack.poll(network.now, &mut computer.plug);
            for queue in &mut network.cable.borrow_mut().queues {
                queue.clear();
            }
        }
        answers += network.cable.borrow().sent - before;
    }
    // I pacchetti arrivano davvero ai protocolli.
    assert!(answers > ROUNDS * 20, "{answers} risposte");
}
