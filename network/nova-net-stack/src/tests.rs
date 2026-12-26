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
use nova_net_simulator::{ADDRESSES, ALIAS, LEASE, MANY, MISSING, Router as Simulated, SILENT};
use smoltcp::wire::{IpAddress, IpProtocol, Ipv4Packet, TcpPacket, UdpPacket};

use crate::{Configuration, Connection, Link, Refusal, Stack, State};

const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);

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

/// Collega al cavo il router simulato.
struct Router {
    plug: Plug,
    inner: Simulated,
}

impl Router {
    fn poll(&mut self, now: Duration) {
        let mut packet = [0; MAX_PACKET];
        while let Some(length) = self.plug.receive(&mut packet) {
            self.inner.receive(packet[..length].to_vec());
        }
        for packet in self.inner.poll(now) {
            self.plug.send(&packet);
        }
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
        let router = Router {
            plug: Plug::new(&cable),
            inner: Simulated::new(ROUTER),
        };
        let computers = (0..count).map(|index| {
            let mut plug = Plug::new(&cable);
            let address = Address([2, 0, 0, 0, 0, 10 + index]);
            let stack = Stack::new(address, [index; 32], Duration::ZERO, &mut plug);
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
    let before = network.router.inner.acknowledged;
    network.run(Duration::from_secs(u64::from(LEASE)));
    assert!(network.router.inner.acknowledged >= before + 2);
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
        network.router.inner.forced = Some(address);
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
        network.router.inner.forced_router = Some(router);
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
        assert_eq!(network.computers[0].stack.count(), 0);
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
        assert_eq!(computer.stack.count(), 0);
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
        assert!(sent.is_ok_and(|count| count > 0) || network.computers[0].stack.count() == 0);
        network.run(Duration::from_secs(1));
    }
    assert_eq!(network.computers[0].stack.count(), 0);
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
    assert_eq!(stack.count(), 0);
}

#[test]
fn a_missing_computer_does_not_stop_the_other_messages() {
    let mut network = Network::new(1);
    let stack = &mut network.computers[0].stack;
    assert_eq!(stack.bind(68).err(), Some(Refusal::InUse));
    let port = stack.bind(0).unwrap();
    let missing = SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 99), 7);
    // Anche vuoti: un messaggio in attesa non sempre occupa posto.
    for data in [&b"perso"[..], &[], &[]] {
        assert_eq!(stack.send_to(&port, data, missing), Ok(true));
    }
    assert_eq!(stack.send_to(&port, b"arriva", ECHO), Ok(true));
    assert!(stack.has_unsent(&port));
    let start = network.now;
    let mut target = [0; 10];
    let mut received = None;
    network.run_until("messaggio", |network| {
        let stack = &mut network.computers[0].stack;
        received = stack.receive_from(&port, &mut target);
        received.is_some()
    });
    assert_eq!(received, Some((6, ECHO)));
    assert_eq!(&target[..6], b"arriva");
    let elapsed = network.now - start;
    let expected = Duration::from_millis(1900)..Duration::from_secs(3);
    assert!(expected.contains(&elapsed), "{elapsed:?}");
    let stack = &mut network.computers[0].stack;
    assert!(!stack.has_unsent(&port));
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
    let listener = stack.listen(0).unwrap();
    let number = stack.listening_number(&listener);
    assert!(number >= 49152);
    assert_eq!(stack.listen(number).err(), Some(Refusal::InUse));
    stack.stop(listener);
    let refusal = (0..1000).find_map(|_| stack.connect(ECHO).err());
    assert_eq!(refusal, Some(Refusal::Full));
}

impl Network {
    fn resolve(&mut self, name: &str) -> Result<Vec<Ipv4Addr>, Refusal> {
        let mut query = self.computers[0].stack.resolve(name).ok();
        let mut answer = None;
        self.run_until("traduzione", |network| {
            let stack = &mut network.computers[0].stack;
            match stack.answer(query.take().unwrap()) {
                Ok(value) => answer = Some(value),
                Err(pending) => query = Some(pending),
            }
            answer.is_some()
        });
        answer.unwrap()
    }
}

#[test]
fn names_become_addresses() {
    let mut network = Network::new(1);
    for name in ["qualsiasi.prova", "Finale.Prova.", ALIAS] {
        assert_eq!(network.resolve(name), Ok(vec![ROUTER]), "{name}");
    }
    assert_eq!(network.resolve(MANY), Ok(ADDRESSES.to_vec()));
    let start = network.now;
    assert_eq!(network.resolve(MISSING), Err(Refusal::NotFound));
    assert!(network.now - start < Duration::from_secs(1));
    // Nessuno risponde: si riprova per un po'.
    assert_eq!(network.resolve(SILENT), Err(Refusal::NotFound));
    assert!(network.now - start > Duration::from_secs(5));

    let stack = &mut network.computers[0].stack;
    let long = ["a"; 128].join(".");
    let label = "a".repeat(64);
    for name in ["", ".", "a..b", ".a", &long, &label] {
        assert_eq!(stack.resolve(name).err(), Some(Refusal::Length), "{name}");
    }
    let mut queries: Vec<_> = (0..16).map(|_| stack.resolve(MANY).unwrap()).collect();
    assert_eq!(stack.resolve(MANY).err(), Some(Refusal::Full));
    stack.cancel(queries.pop().unwrap());
    assert!(stack.resolve(MANY).is_ok());
}

#[test]
fn queries_end_without_a_network() {
    let mut network = Network::new(1);
    network.cable.borrow_mut().disconnected = true;
    network.run(Duration::from_secs(u64::from(LEASE) - 2));
    let start = network.now;
    let query = network.computers[0].stack.resolve(SILENT).unwrap();
    network.run_until("indirizzo scaduto", |network| {
        network.computers[0].stack.configuration().is_none()
    });
    network.run(Duration::from_millis(10));
    assert!(network.now - start < Duration::from_secs(5));
    let stack = &mut network.computers[0].stack;
    assert_eq!(stack.answer(query).ok(), Some(Err(Refusal::NotFound)));
    assert_eq!(stack.resolve(MANY).err(), Some(Refusal::NoAddress));
}

/// Vedere i numeri di alcune connessioni non deve permettere di prevederne altri: qui si controlla solo
/// che dipendano da tutto il seme e non si ripetano.
#[test]
fn secret_numbers_depend_on_the_whole_seed() {
    let numbers = |seed: [u8; 32]| {
        let cable = Rc::default();
        let mut router = Router {
            plug: Plug::new(&cable),
            inner: Simulated::new(ROUTER),
        };
        let mut plug = Plug::new(&cable);
        let mut spy = Plug::new(&cable);
        let address = Address([2, 0, 0, 0, 0, 10]);
        let mut stack = Stack::new(address, seed, Duration::ZERO, &mut plug);
        let mut connections = Vec::new();
        let mut found = Vec::new();
        for step in 1..500 {
            let now = Duration::from_millis(step);
            stack.poll(now, &mut plug);
            router.poll(now);
            if stack.configuration().is_some() && connections.len() < 4 {
                connections.push(stack.connect(ECHO).unwrap());
            }
            let mut packet = [0; MAX_PACKET];
            while let Some(length) = spy.receive(&mut packet) {
                let ip = Ipv4Packet::new_checked(&packet[14..length]).ok();
                let ip = ip.filter(|ip| ip.next_header() == IpProtocol::Tcp);
                let tcp = ip.and_then(|ip| TcpPacket::new_checked(ip.payload()).ok());
                if let Some(tcp) = tcp.filter(|tcp| tcp.syn() && !tcp.ack()) {
                    found.push(tcp.seq_number().0);
                }
            }
        }
        assert_eq!(found.len(), 4);
        found
    };
    let mut other = [0; 32];
    other[31] = 1;
    let mut all = [numbers([0; 32]), numbers(other)].concat();
    assert_eq!(numbers([0; 32]), all[..4]);
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 8);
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
    for name in [ALIAS, MANY] {
        network.resolve(name).unwrap();
    }
    // Una domanda resta aperta: le risposte alterate la raggiungono.
    network.computers[0].stack.resolve(SILENT).unwrap();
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
