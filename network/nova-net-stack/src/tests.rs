//! Prove su una rete simulata: un router, che assegna gli indirizzi e risponde, e più computer. Il
//! tempo è simulato, quindi anche le attese lunghe durano poco.

extern crate std;

mod vpn;

use alloc::collections::VecDeque;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use core::time::Duration;

use nova_ethernet::{Address, MAX_PACKET};
use nova_net_simulator::{
    ADDRESSES, ADDRESSES_V6, ALIAS, LEASE, LOCAL_V6, MANY, MISSING, ONLY_V6, ROUTER_V6,
    Router as Simulated, SILENT, SILENT_V6,
};
use smoltcp::wire::{
    Icmpv6Packet, IpAddress, IpProtocol, Ipv4Packet, Ipv6Packet, TcpPacket, UdpPacket,
};

use crate::{Configuration, Connection, Link, Refusal, Stack, State, max_message};

const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);
const MAX_MESSAGE: usize = 1472;

/// Cavo comune: ogni pacchetto raggiunge tutti gli altri.
#[derive(Default)]
struct Cable {
    /// Pacchetti in viaggio verso ogni computer, e quando arrivano.
    queues: Vec<VecDeque<(Duration, Vec<u8>)>>,
    now: Duration,
    /// Tempo di viaggio.
    delay: Duration,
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
        let most = if cable.delay.is_zero() { 64 } else { 4096 };
        cable.queues.iter().all(|queue| queue.len() < most)
    }

    fn send(&mut self, packet: &[u8]) {
        let mut cable = self.cable.borrow_mut();
        cable.sent += 1;
        if cable.disconnected || cable.loss > 0 && cable.sent.is_multiple_of(cable.loss) {
            return;
        }
        let due = cable.now + cable.delay;
        for (index, queue) in cable.queues.iter_mut().enumerate() {
            if index != self.index {
                queue.push_back((due, packet.to_vec()));
            }
        }
    }

    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Option<usize> {
        let mut cable = self.cable.borrow_mut();
        let now = cable.now;
        let (_, packet) = cable.queues[self.index].pop_front_if(|(due, _)| *due <= now)?;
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
    /// Rete con i computer indicati, che hanno già un indirizzo di ogni tipo.
    fn new(count: u8) -> Self {
        let mut network = Self::without_addresses(count);
        network.run_until("indirizzi", |network| {
            let mut computers = network.computers.iter();
            computers.all(|computer| {
                let stack = &computer.stack;
                stack.configuration().is_some() && stack.addresses_v6().count() == 1
            })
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
            let stack = Stack::new(
                address,
                [index; 32],
                identifier(index),
                Duration::ZERO,
                &mut plug,
            );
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
        self.cable.borrow_mut().now = self.now;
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

    fn connect(&mut self, remote: SocketAddr) -> Connection {
        let connection = self.computers[0].stack.connect(remote).unwrap();
        self.run_until("connessione", |network| {
            network.computers[0].stack.state(&connection) == State::Established
        });
        connection
    }
}

const ECHO: SocketAddr = SocketAddr::new(IpAddr::V4(ROUTER), 7);
const ECHO_V6: SocketAddr = SocketAddr::new(IpAddr::V6(ROUTER_V6), 7);

/// Porta aperta a tutti.
const fn any(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port)
}

/// Parte dell'indirizzo IPv6 scelta dal computer indicato.
const fn identifier(index: u8) -> [u8; 8] {
    [0xa0, 1, 2, 3, 4, 5, 6, index]
}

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
        let far = SocketAddr::new(Ipv4Addr::new(203, 0, 113, 1).into(), 80);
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
        assert_eq!(
            (local.ip(), remote),
            (Ipv4Addr::new(10, 0, 0, 10).into(), ECHO)
        );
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
    let mut listener = network.computers[1].stack.listen(any(80)).unwrap();
    let again = network.computers[1].stack.listen(any(80));
    assert!(matches!(again, Err(Refusal::InUse)));
    let server = SocketAddr::new(Ipv4Addr::new(10, 0, 0, 11).into(), 80);
    // Più connessioni di quante possano attendere insieme.
    for number in 0..10_u8 {
        let client = network.connect(server);
        let mut accepted = None;
        network.run_until("accettazione", |network| {
            accepted = network.computers[1].stack.accept(&mut listener);
            accepted.is_some()
        });
        let (connection, sender) = accepted.unwrap();
        assert_eq!(sender.ip(), Ipv4Addr::new(10, 0, 0, 10));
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
    let listener = network.computers[1].stack.listen(any(80)).unwrap();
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
    let mut listener = network.computers[1].stack.listen(any(80)).unwrap();
    let server = SocketAddr::new(Ipv4Addr::new(10, 0, 0, 11).into(), 80);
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
    let nobody = SocketAddr::new(Ipv4Addr::new(10, 0, 0, 200).into(), 80);
    let other = network.computers[0].stack.connect(nobody).unwrap();
    network.run_until("nessuno", |network| {
        network.computers[0].stack.state(&other) == State::Closed
    });
}

#[test]
fn messages_keep_their_boundaries() {
    let mut network = Network::new(1);
    let stack = &mut network.computers[0].stack;
    let port = stack.bind(any(0)).unwrap();
    assert!(stack.number(&port) >= 49152);
    let used = stack.number(&port);
    assert_eq!(stack.bind(any(used)).err(), Some(Refusal::InUse));
    let long = [7; MAX_MESSAGE + 1];
    assert_eq!(stack.send_to(&port, &long, ECHO), Err(Refusal::Length));
    for length in [0, 1, 500, MAX_MESSAGE] {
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
    assert_eq!(stack.bind(any(68)).err(), Some(Refusal::InUse));
    let port = stack.bind(any(0)).unwrap();
    let missing = SocketAddr::new(Ipv4Addr::new(10, 0, 0, 99).into(), 7);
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
    let port = stack.bind(any(0)).unwrap();
    for (address, number) in [
        (Ipv4Addr::UNSPECIFIED, 80),
        (Ipv4Addr::new(224, 0, 0, 1), 80),
        (Ipv4Addr::new(127, 0, 0, 2), 80),
        (Ipv4Addr::new(127, 255, 255, 255), 80),
        (ROUTER, 0),
    ] {
        let remote = SocketAddr::new(address.into(), number);
        assert_eq!(stack.connect(remote).err(), Some(Refusal::Address));
        assert_eq!(stack.send_to(&port, &[], remote), Err(Refusal::Address));
    }
    let broadcast = SocketAddr::new(Ipv4Addr::BROADCAST.into(), 80);
    assert_eq!(stack.connect(broadcast).err(), Some(Refusal::Address));
    let listener = stack.listen(any(0)).unwrap();
    let number = stack.listening_number(&listener);
    assert!(number >= 49152);
    assert_eq!(stack.listen(any(number)).err(), Some(Refusal::InUse));
    stack.stop(listener);
    let refusal = (0..1000).find_map(|_| stack.connect(ECHO).err());
    assert_eq!(refusal, Some(Refusal::Full));
}

/// Ogni sito ha il proprio indirizzo, e risponde un server vero.
#[test]
fn simulated_sites_are_reachable() {
    use nova_net_simulator::sites::{BANK, HOME, SHOP, Sites};

    let sites = Sites::start().unwrap();
    let mut network = Network::without_addresses(1);
    let dial = sites.clone();
    let dial = std::sync::Arc::new(move |_: &str, port| dial.dial(port));
    network.router.inner = Simulated::with_internet(ROUTER, dial);
    network.router.inner.has_v6 = false;
    network.run_until("indirizzo", |network| {
        network.computers[0].stack.configuration().is_some()
    });
    let shop = network.resolve(SHOP).unwrap();
    assert_eq!(network.resolve(SHOP).unwrap(), shop);
    assert_ne!(network.resolve(BANK).unwrap(), shop);
    assert_eq!(network.resolve(HOME).unwrap(), [IpAddr::V4(ROUTER)]);
    assert_eq!(network.resolve("inventato.prova"), Err(Refusal::NotFound));
    for _ in 0..30 {
        let connection = network.connect(SocketAddr::new(shop[0], 80));
        let request = std::format!("GET /qui HTTP/1.1\r\nHost: {SHOP}\r\n\r\n");
        let stack = &mut network.computers[0].stack;
        assert_eq!(
            stack.send(&connection, request.as_bytes()).unwrap(),
            request.len()
        );
        let mut answer = Vec::new();
        network.run_until("risposta", |network| {
            // Il server è vero, e ha i propri tempi.
            std::thread::sleep(Duration::from_micros(100));
            let mut target = [0; 700];
            let stack = &mut network.computers[0].stack;
            let count = stack.receive(&connection, &mut target).unwrap();
            answer.extend_from_slice(&target[..count]);
            answer.ends_with(b"</html>") || answer.ends_with(b"</p>") || answer.ends_with(b"\n")
        });
        assert!(answer.starts_with(b"HTTP/1.1 200"));
        network.computers[0].stack.close(connection);
    }
}

impl Network {
    fn resolve(&mut self, name: &str) -> Result<Vec<IpAddr>, Refusal> {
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
fn computers_talk_with_ipv6() {
    let mut network = Network::new(2);
    let address = |index| {
        let mut octets = ROUTER_V6.octets();
        octets[8..].copy_from_slice(&identifier(index));
        IpAddr::from(octets)
    };
    for (index, computer) in network.computers.iter().enumerate() {
        let found: Vec<_> = computer.stack.addresses_v6().map(IpAddr::V6).collect();
        assert_eq!(found, [address(index as u8)]);
    }
    let connection = network.connect(ECHO_V6);
    network.echo(&connection, 50_000);
    let addresses = network.computers[0].stack.addresses(&connection).unwrap();
    assert_eq!((addresses[0].ip(), addresses[1]), (address(0), ECHO_V6));

    // Tra due computer. Chi chiede solo IPv4 non riceve altro.
    let v4 = SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 80);
    let stack = &mut network.computers[1].stack;
    let mut open = stack.listen(any(81)).unwrap();
    let mut closed = stack.listen(v4).unwrap();
    let mut target = [0; 2000];
    let client = network.connect(SocketAddr::new(address(1), 81));
    let mut sender = None;
    network.run_until("accettazione", |network| {
        sender = network.computers[1].stack.accept(&mut open);
        sender.is_some()
    });
    assert_eq!(sender.unwrap().1.ip(), address(0));
    network.computers[0].stack.close(client);
    let remote = SocketAddr::new(address(1), 80);
    let client = network.computers[0].stack.connect(remote).unwrap();
    network.run_until("rifiuto", |network| {
        assert!(network.computers[1].stack.accept(&mut closed).is_none());
        network.computers[0].stack.state(&client) == State::Closed
    });

    let open = network.computers[1].stack.bind(any(90)).unwrap();
    let v4 = SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 91);
    let closed = network.computers[1].stack.bind(v4).unwrap();
    let stack = &mut network.computers[0].stack;
    let port = stack.bind(any(0)).unwrap();
    let length = max_message(address(1));
    assert_eq!(length, 1452);
    for number in [91, 90] {
        let remote = SocketAddr::new(address(1), number);
        let sent = stack.send_to(&port, &[7; 1453], remote);
        assert_eq!(sent, Err(Refusal::Length));
        assert_eq!(stack.send_to(&port, &[7; 1452], remote), Ok(true));
    }
    let mut received = None;
    network.run_until("messaggio", |network| {
        let stack = &mut network.computers[1].stack;
        assert!(stack.receive_from(&closed, &mut target).is_none());
        received = stack.receive_from(&open, &mut target);
        received.is_some()
    });
    let (count, sender) = received.unwrap();
    assert_eq!((count, sender.ip()), (length, address(0)));
}

#[test]
fn ipv6_addresses_follow_the_routers() {
    let count = |network: &Network| network.computers[0].stack.addresses_v6().count();
    // Senza router IPv6 si smette presto di cercarli, e nel frattempo non si resta svegli.
    let mut network = Network::without_addresses(1);
    network.router.inner.has_v6 = false;
    network.run(Duration::from_secs(15));
    let start = network.cable.borrow().sent;
    network.run(Duration::from_secs(60));
    assert_eq!(network.cable.borrow().sent, start);
    let computer = &mut network.computers[0];
    let next = computer.stack.next_poll(network.now, &computer.plug);
    assert!(next.unwrap() > Duration::from_secs(1), "{next:?}");
    assert_eq!(count(&network), 0);
    let stack = &mut network.computers[0].stack;
    assert_eq!(stack.connect(ECHO_V6).err(), Some(Refusal::NoAddress));
    let port = stack.bind(any(0)).unwrap();
    let sent = stack.send_to(&port, &[], ECHO_V6);
    assert_eq!(sent, Err(Refusal::NoAddress));
    assert_eq!(network.resolve(ONLY_V6), Err(Refusal::NotFound));

    // Un router arrivato dopo si presenta da solo. L'indirizzo dura quanto dice, se non si ripete.
    let time = Duration::from_secs(100);
    network.router.inner.advertise(ROUTER_V6, time);
    network.run(Duration::from_secs(99));
    assert_eq!(count(&network), 1);
    network.router.inner.advertise(ROUTER_V6, time);
    network.run(Duration::from_secs(99));
    assert_eq!(count(&network), 1);
    network.run(Duration::from_secs(2));
    assert_eq!(count(&network), 0);

    // Più reti di quante se ne conservino, e reti impossibili.
    for number in 0..10 {
        let prefix = Ipv6Addr::new(0x2001, 0xdb8, 1, number, 0, 0, 0, 0);
        network.router.inner.advertise(prefix, time);
        network.run(Duration::from_millis(2));
    }
    assert_eq!(count(&network), 2);
    network.run(Duration::from_secs(101));
    for prefix in [0, 0xfe80, 0xff02, 0xff0e] {
        let prefix = Ipv6Addr::new(prefix, 0, 0, 0, 0, 0, 0, 0);
        network.router.inner.advertise(prefix, time);
        network.run(Duration::from_millis(2));
        assert_eq!(count(&network), 0, "{prefix}");
    }
    for length in [0, 63, 65, 128, 129, 255] {
        network.router.inner.prefix_length = length;
        network.router.inner.advertise(ROUTER_V6, time);
        network.run(Duration::from_millis(2));
        assert_eq!(count(&network), 0, "{length} bit");
    }
    // IPv4 non ne ha risentito.
    let connection = network.connect(ECHO);
    network.echo(&connection, 1000);
}

#[test]
fn a_reconnected_cable_keeps_connections_only_on_the_same_network() {
    let mut network = Network::new(1);
    let first = network.connect(ECHO);
    let second = network.connect(ECHO_V6);
    let unplug = |network: &mut Network| {
        network.cable.borrow_mut().disconnected = true;
        network.run(Duration::from_secs(5));
        network.cable.borrow_mut().disconnected = false;
        network.computers[0].stack.restart(network.now);
    };
    // La rete si riconosce anche senza inviare nulla ad altri, e non più appena si scollega il cavo.
    let card = Some(Address([2, 0, 0, 0, 0, 1]));
    network.run(Duration::from_secs(1));
    assert_eq!(network.computers[0].stack.router_address(), card);
    let assigned = network.router.inner.acknowledged;
    unplug(&mut network);
    assert_eq!(network.computers[0].stack.router_address(), None);
    network.run_until("conferma", |network| {
        network.router.inner.acknowledged > assigned
    });
    network.run(Duration::from_secs(30));
    assert_eq!(network.computers[0].stack.router_address(), card);
    for connection in [&first, &second] {
        network.echo(connection, 5000);
    }

    // La stessa rete e lo stesso indirizzo, con un'altra scheda: il router deve sapere a chi rispondere.
    let new_card = Address([2, 0, 0, 0, 0, 99]);
    network.router.inner.forced = Some(Ipv4Addr::new(10, 0, 0, 10));
    network.computers[0].stack.set_card(new_card);
    unplug(&mut network);
    network.run(Duration::from_secs(30));
    for connection in [&first, &second] {
        network.echo(connection, 5000);
    }
    assert_eq!(network.computers[0].stack.addresses_v6().count(), 1);

    // Il computer si presenta come un altro: quell'indirizzo non si usa più, neanche se la rete lo darebbe di nuovo.
    let third = network.connect(ECHO);
    let fourth = network.connect(ECHO_V6);
    let stack = &mut network.computers[0].stack;
    stack.set_card(Address([2, 0, 0, 0, 0, 98]));
    stack.forget_network(network.now);
    stack.restart(network.now);
    assert!(stack.configuration().is_none());
    network.run(Duration::from_millis(1));
    assert_eq!(network.computers[0].stack.addresses_v6().count(), 0);
    network.run(Duration::from_secs(30));
    let stack = &network.computers[0].stack;
    assert!(stack.configuration().is_some());
    assert_eq!(stack.addresses_v6().count(), 1);
    for connection in [&first, &second, &third, &fourth] {
        assert_eq!(stack.state(connection), State::Closed);
    }

    // Un'altra rete, che assegna un altro indirizzo e non ha IPv6.
    let fifth = network.connect(ECHO);
    let sixth = network.connect(ECHO_V6);
    let new = Ipv4Addr::new(10, 0, 0, 77);
    network.router.inner.forced = Some(new);
    network.router.inner.has_v6 = false;
    unplug(&mut network);
    network.run(Duration::from_secs(21));
    let stack = &network.computers[0].stack;
    assert_eq!(stack.configuration().unwrap().address, new);
    assert_eq!(stack.addresses_v6().count(), 0);
    for connection in [&fifth, &sixth] {
        assert_eq!(stack.state(connection), State::Closed);
    }

    // Una rete che non risponde. L'indirizzo vale ancora per poco.
    network.computers[0].stack.restart(network.now);
    network.cable.borrow_mut().disconnected = true;
    network.run(Duration::from_secs(19));
    assert!(network.computers[0].stack.configuration().is_some());
    network.run(Duration::from_secs(2));
    assert!(network.computers[0].stack.configuration().is_none());
}

#[test]
fn a_computer_talks_to_itself() {
    // Non serve una rete, e nulla deve uscire.
    let mut network = Network::without_addresses(2);
    network.cable.borrow_mut().disconnected = true;
    let locals = [
        IpAddr::from(Ipv4Addr::LOCALHOST),
        Ipv6Addr::LOCALHOST.into(),
    ];
    for ip in locals {
        talk_to_itself(&mut network, ip, ip);
    }
    let mut network = Network::new(2);
    let own = Ipv4Addr::new(10, 0, 0, 10);
    let own_v6 = network.computers[0].stack.addresses_v6().next().unwrap();
    for ip in [own.into(), own_v6.into()] {
        talk_to_itself(&mut network, ip, Ipv6Addr::UNSPECIFIED.into());
    }
    // Chi ascolta solo questo computer non è raggiungibile dagli altri, nemmeno per errore.
    let stack = &mut network.computers[0].stack;
    let mut listener = stack.listen((Ipv4Addr::LOCALHOST, 80).into()).unwrap();
    let port = stack.bind((Ipv4Addr::LOCALHOST, 80).into()).unwrap();
    assert_eq!(stack.send_to(&port, &[1], ECHO), Err(Refusal::Address));
    let other = &mut network.computers[1].stack;
    let client = other.connect((own, 80).into()).unwrap();
    let sender = other.bind(any(0)).unwrap();
    assert_eq!(other.send_to(&sender, &[1], (own, 80).into()), Ok(true));
    network.run_until("rifiuto", |network| {
        network.computers[1].stack.state(&client) == State::Closed
    });
    network.run(Duration::from_secs(1));
    let stack = &mut network.computers[0].stack;
    assert!(stack.accept(&mut listener).is_none());
    assert!(stack.receive_from(&port, &mut [0; 8]).is_none());
}

/// Il primo computer comunica con sé stesso all'indirizzo `ip`, in attesa su `local`.
fn talk_to_itself(network: &mut Network, ip: IpAddr, local: IpAddr) {
    let sent = network.cable.borrow().sent;
    let stack = &mut network.computers[0].stack;
    let mut listener = stack.listen((local, 0).into()).unwrap();
    let server = SocketAddr::new(ip, stack.listening_number(&listener));
    let client = stack.connect(server).unwrap();
    let mut accepted = None;
    network.run_until("accettazione", |network| {
        accepted = network.computers[0].stack.accept(&mut listener);
        accepted.is_some()
    });
    let (connection, sender) = accepted.unwrap();
    assert_eq!(sender.ip(), ip);
    let data: Vec<u8> = (0..200_000_u32).map(|index| index as u8).collect();
    let (mut count, mut received) = (0, Vec::new());
    network.run_until("dati", |network| {
        let stack = &mut network.computers[0].stack;
        count += stack.send(&client, &data[count..]).unwrap();
        let mut target = [0; 5000];
        while let Ok(length @ 1..) = stack.receive(&connection, &mut target) {
            received.extend_from_slice(&target[..length]);
        }
        received.len() == data.len()
    });
    assert_eq!(received, data);

    let stack = &mut network.computers[0].stack;
    let port = stack.bind((local, 0).into()).unwrap();
    let to = SocketAddr::new(ip, stack.number(&port));
    assert_eq!(stack.send_to(&port, &data[..1000], to), Ok(true));
    let mut target = [0; 2000];
    network.run_until("messaggio", |network| {
        let stack = &mut network.computers[0].stack;
        stack.receive_from(&port, &mut target) == Some((1000, to))
    });
    assert_eq!(target[..1000], data[..1000]);

    let stack = &mut network.computers[0].stack;
    stack.unbind(port);
    stack.close(client);
    stack.close(connection);
    stack.stop(listener);
    network.run_until("fine", |network| network.computers[0].stack.count() == 0);
    if network.cable.borrow().disconnected {
        return;
    }
    // Solo il traffico di servizio: rinnovi, annunci e ricerche.
    assert!(network.cable.borrow().sent - sent < 20);
}

#[test]
fn a_repeated_request_does_not_disturb_an_open_connection() {
    let mut network = Network::new(2);
    let server = SocketAddr::new(Ipv4Addr::new(10, 0, 0, 11).into(), 80);
    let mut listener = network.computers[1].stack.listen(any(80)).unwrap();
    let mut connections = Vec::new();
    for _ in 0..2 {
        let client = network.computers[0].stack.connect(server).unwrap();
        let mut accepted = None;
        network.run_until("accettazione", |network| {
            accepted = network.computers[1].stack.accept(&mut listener);
            accepted.is_some()
        });
        connections.push((client, accepted.unwrap().0));
    }
    let (client, connection) = connections.pop().unwrap();
    // La prima lascia il suo posto a chi ricomincia ad attendere, che così viene prima della seconda.
    let (first, first_accepted) = connections.pop().unwrap();
    network.computers[0].stack.abort(first);
    network.computers[1].stack.abort(first_accepted);
    network.computers[1].stack.stop(listener);
    network.run(Duration::from_secs(1));
    let listener = network.computers[1].stack.listen(any(80)).unwrap();

    let [local, _] = network.computers[0].stack.addresses(&client).unwrap();
    network.computers[0]
        .plug
        .send(&request_packet(local.port()));
    network.run(Duration::from_secs(1));
    let sent = network.computers[0].stack.send(&client, b"ancora qui");
    assert_eq!(sent, Ok(10));
    let mut data = [0; 20];
    network.run_until("dati", |network| {
        network.computers[1].stack.receive(&connection, &mut data) == Ok(10)
    });
    network.computers[1].stack.stop(listener);
}

/// Richiesta di collegarsi alla porta 80 del secondo computer, dalla porta indicata del primo.
fn request_packet(port: u16) -> Vec<u8> {
    let mut packet = vec![2, 0, 0, 0, 0, 11, 2, 0, 0, 0, 0, 10];
    packet.extend([8, 0, 0x45, 0, 0, 40, 0, 0, 0, 0, 64, 6, 0, 0]);
    packet.extend([10, 0, 0, 10, 10, 0, 0, 11]);
    packet.extend(port.to_be_bytes());
    packet.extend([0, 80, 0, 0, 0, 1, 0, 0, 0, 0, 0x50, 2, 4, 0, 0, 0, 0, 0]);
    fix_checksums(&mut packet[14..]);
    packet
}

#[test]
fn others_cannot_pretend_to_be_this_computer() {
    let mut network = Network::new(2);
    let own = network.computers[0].stack.addresses_v6().next().unwrap();
    let other = network.computers[1].stack.addresses_v6().next().unwrap();
    let v4 = [[10, 0, 0, 11], [10, 0, 0, 10], [127, 0, 0, 1]].map(|ip| IpAddr::V4(ip.into()));
    let v6 = [other, own, Ipv6Addr::LOCALHOST].map(IpAddr::V6);
    for [other, own, local] in [v4, v6] {
        for (source, destination, is_received) in [
            (other, own, true),
            (other, local, false),
            (local, own, false),
            (local, local, false),
        ] {
            let stack = &mut network.computers[0].stack;
            let port = stack.bind(any(80)).unwrap();
            network.computers[1]
                .plug
                .send(&message_packet(source, destination));
            network.run(Duration::from_millis(10));
            let stack = &mut network.computers[0].stack;
            let received = stack.receive_from(&port, &mut [0; 8]);
            let expected = is_received.then_some((4, SocketAddr::new(source, 80)));
            assert_eq!(received, expected, "da {source} a {destination}");
            stack.unbind(port);
        }
    }
}

/// Pacchetto per la scheda del primo computer con un messaggio UDP di quattro byte, dalla porta 80 alla 80.
fn message_packet(source: IpAddr, destination: IpAddr) -> Vec<u8> {
    let mut packet = vec![2, 0, 0, 0, 0, 10, 2, 0, 0, 0, 0, 11];
    match (source, destination) {
        (IpAddr::V4(source), IpAddr::V4(destination)) => {
            packet.extend([8, 0, 0x45, 0, 0, 32, 0, 0, 0, 0, 64, 17, 0, 0]);
            packet.extend(source.octets());
            packet.extend(destination.octets());
        }
        (IpAddr::V6(source), IpAddr::V6(destination)) => {
            packet.extend([0x86, 0xdd, 0x60, 0, 0, 0, 0, 12, 17, 64]);
            packet.extend(source.octets());
            packet.extend(destination.octets());
        }
        _ => unreachable!(),
    }
    packet.extend([0, 80, 0, 80, 0, 12, 0, 0, 1, 2, 3, 4]);
    fix_checksums(&mut packet[14..]);
    packet
}

#[test]
fn unusable_ipv6_destinations_are_refused() {
    let mut network = Network::new(1);
    let stack = &mut network.computers[0].stack;
    let port = stack.bind(any(0)).unwrap();
    for address in ["::", "ff02::1", "fe80::1", "::ffff:10.0.0.1"] {
        let remote = SocketAddr::new(address.parse().unwrap(), 7);
        assert_eq!(stack.connect(remote).err(), Some(Refusal::Address));
        assert_eq!(stack.send_to(&port, &[], remote), Err(Refusal::Address));
    }
}

#[test]
fn names_become_addresses() {
    let mut network = Network::new(1);
    for name in ["qualsiasi.prova", "Finale.Prova.", ALIAS] {
        assert_eq!(
            network.resolve(name),
            Ok(vec![ROUTER.into(), ROUTER_V6.into()]),
            "{name}"
        );
    }
    let many = ADDRESSES.map(IpAddr::from);
    let many_v6 = ADDRESSES_V6.map(IpAddr::from);
    assert_eq!(network.resolve(MANY), Ok([&many[..], &many_v6].concat()));
    assert_eq!(network.resolve(ONLY_V6), Ok(vec![ROUTER_V6.into()]));
    // Una delle due domande resta senza risposta, e non si attende a lungo.
    let start = network.now;
    assert_eq!(network.resolve(SILENT_V6), Ok(vec![ROUTER.into()]));
    let elapsed = network.now - start;
    let expected = Duration::from_millis(900)..Duration::from_secs(2);
    assert!(expected.contains(&elapsed), "{elapsed:?}");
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
        let mut stack = Stack::new(address, seed, identifier(0), Duration::ZERO, &mut plug);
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
    let (protocol, addresses, content) = if packet.first().is_some_and(|first| first >> 4 == 6) {
        let Ok(packet) = Ipv6Packet::new_checked(&mut *packet) else {
            return;
        };
        let addresses = [packet.src_addr(), packet.dst_addr()].map(IpAddress::Ipv6);
        let length = usize::from(packet.payload_len());
        let protocol = packet.next_header();
        (
            protocol,
            addresses,
            &mut packet.into_inner()[40..][..length],
        )
    } else {
        let Ok(mut packet) = Ipv4Packet::new_checked(&mut *packet) else {
            return;
        };
        packet.fill_checksum();
        let addresses = [packet.src_addr(), packet.dst_addr()].map(IpAddress::Ipv4);
        let content = usize::from(packet.header_len())..usize::from(packet.total_len());
        let protocol = packet.next_header();
        (protocol, addresses, &mut packet.into_inner()[content])
    };
    let [source, destination] = addresses;
    match (protocol, source, destination) {
        (IpProtocol::Tcp, ..) => {
            if let Ok(mut content) = TcpPacket::new_checked(content) {
                content.fill_checksum(&source, &destination);
            }
        }
        (IpProtocol::Udp, ..) => {
            if let Ok(mut content) = UdpPacket::new_checked(content) {
                content.fill_checksum(&source, &destination);
            }
        }
        (IpProtocol::Icmpv6, IpAddress::Ipv6(source), IpAddress::Ipv6(destination)) => {
            if let Ok(mut content) = Icmpv6Packet::new_checked(content) {
                content.fill_checksum(&source, &destination);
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
    network.computers[0].stack.restart(network.now);
    network
        .router
        .inner
        .advertise(ROUTER_V6, Duration::from_secs(1000));
    network.run(Duration::from_millis(100));
    network.run_until("indirizzo", |network| {
        network.computers[0].stack.configuration().is_some()
    });
    let connection = network.connect(ECHO);
    network.computers[0].stack.listen(any(80)).unwrap();
    // La coda della copia, che nessuno svuota, ha posto per 64 pacchetti.
    network.echo(&connection, 5_000);
    let connection = network.connect(ECHO_V6);
    network.echo(&connection, 5_000);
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
            network.cable.borrow_mut().queues[1].push_back((Duration::ZERO, packet));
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

#[test]
fn local_devices_are_recognized() {
    let is_local = |network: &Network, address: &str| {
        let stack = &network.computers[0].stack;
        stack.is_local(address.parse().unwrap())
    };
    // Queste risposte non dipendono dalla rete.
    let check_fixed = |network: &Network| {
        for address in [
            "10.200.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.0.1",
            "100.64.0.1",
            "100.127.255.255",
            "255.255.255.255",
            "224.0.0.251",
            "fd00::1",
            "fe80::1",
            "ff02::fb",
            "::ffff:192.168.1.1",
            "64:ff9b::192.168.1.1",
            "64:ff9b:1::1",
        ] {
            assert!(is_local(network, address), "{address}");
        }
        for address in [
            "127.0.0.1",
            "::1",
            "8.8.8.8",
            "172.32.0.1",
            "100.63.255.255",
            "100.128.0.1",
            "2001:4860::1",
            "::ffff:8.8.8.8",
            "64:ff9b::8.8.8.8",
        ] {
            assert!(!is_local(network, address), "{address}");
        }
    };
    let mut network = Network::without_addresses(1);
    check_fixed(&network);
    // Una rete locale può avere anche indirizzi di Internet.
    let neighbors = ["203.0.113.9", "203.0.113.255", "2001:db8:0:1::99"];
    for address in neighbors {
        assert!(!is_local(&network, address), "{address}");
    }
    let own = Ipv4Addr::new(203, 0, 113, 5);
    network.router.inner.forced = Some(own);
    network.router.inner.forced_router = Some(Ipv4Addr::new(203, 0, 113, 1));
    network.run_until("indirizzi", |network| {
        let stack = &network.computers[0].stack;
        stack.configuration().is_some() && stack.addresses_v6().next().is_some()
    });
    check_fixed(&network);
    for address in neighbors {
        assert!(is_local(&network, address), "{address}");
    }
    let stack = &network.computers[0].stack;
    let own_v6 = stack.addresses_v6().next().unwrap();
    assert!(!stack.is_local(own.into()) && !stack.is_local(own_v6.into()));
    assert!(!is_local(&network, "203.0.114.1"));
}

#[test]
fn names_work_with_ipv6_alone() {
    let mut network = Network::without_addresses(1);
    network.router.inner.has_v4 = false;
    network.run_until("indirizzo IPv6", |network| {
        let stack = &network.computers[0].stack;
        stack.addresses_v6().next().is_some()
    });
    assert_eq!(network.computers[0].stack.configuration(), None);
    assert_eq!(network.resolve(ONLY_V6), Ok(vec![ROUTER_V6.into()]));
    let connection = network.connect(ECHO_V6);
    network.echo(&connection, 1000);

    // Un servizio può essere raggiungibile solo sul cavo. Quelli impossibili non prendono il suo posto.
    let time = Duration::from_secs(100);
    let own = network.computers[0].stack.addresses_v6().next().unwrap();
    let mut own_local = LOCAL_V6.octets();
    own_local[8..].copy_from_slice(&identifier(0));
    let everyone = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 1);
    network.router.inner.name_servers = vec![ROUTER_V6];
    network.router.inner.advertise(ROUTER_V6, Duration::ZERO);
    network.run(Duration::from_millis(5));
    network.router.inner.name_servers = vec![
        Ipv6Addr::UNSPECIFIED,
        Ipv6Addr::LOCALHOST,
        everyone,
        LOCAL_V6,
        own,
        own_local.into(),
    ];
    network.router.inner.advertise(ROUTER_V6, time);
    network.run(Duration::from_millis(5));
    let stack = &network.computers[0].stack;
    assert_eq!(stack.name_servers(), [IpAddr::V6(LOCAL_V6)]);
    assert_eq!(network.resolve(ONLY_V6), Ok(vec![ROUTER_V6.into()]));

    // Vale per il tempo indicato, anche se l'indirizzo dura di più.
    network.router.inner.name_servers.clear();
    network.router.inner.advertise(ROUTER_V6, 3 * time);
    network.run(time + Duration::from_secs(1));
    assert!(network.computers[0].stack.name_servers().is_empty());
    assert_eq!(network.resolve(ONLY_V6), Err(Refusal::NotFound));
    let stack = &network.computers[0].stack;
    assert!(stack.addresses_v6().next().is_some());
}

#[test]
fn ipv4_name_servers_come_first() {
    let mut network = Network::new(1);
    network.run(Duration::from_millis(10));
    let stack = &network.computers[0].stack;
    assert_eq!(
        stack.name_servers(),
        [IpAddr::V4(ROUTER), IpAddr::V6(ROUTER_V6)]
    );
    // Se IPv4 scade resta l'altro.
    network.router.inner.has_v4 = false;
    for _ in 0..=LEASE / 60 {
        // Quello IPv6 si ripete.
        network
            .router
            .inner
            .advertise(ROUTER_V6, Duration::from_secs(100));
        network.run(Duration::from_secs(60));
    }
    let stack = &network.computers[0].stack;
    assert_eq!(stack.configuration(), None);
    assert_eq!(stack.name_servers(), [IpAddr::V6(ROUTER_V6)]);
    assert_eq!(network.resolve(ONLY_V6), Ok(vec![ROUTER_V6.into()]));
}

const SHARED: usize = 8 << 20;

/// Tempo per mandare `length` byte dal secondo computer al primo, lontani `delay`.
fn time_to_send(length: usize, delay: Duration, loss: usize, shared: usize) -> Duration {
    let mut network = Network::new(2);
    for computer in &mut network.computers {
        computer.stack.share(shared);
    }
    let server = SocketAddr::new(Ipv4Addr::new(10, 0, 0, 11).into(), 80);
    let mut listener = network.computers[1].stack.listen(any(80)).unwrap();
    let client = network.computers[0].stack.connect(server).unwrap();
    let mut accepted = None;
    network.cable.borrow_mut().delay = delay;
    network.run_until("accettazione", |network| {
        accepted = network.computers[1].stack.accept(&mut listener);
        accepted.is_some()
    });
    let (sender, _) = accepted.unwrap();
    network.cable.borrow_mut().loss = loss;
    let data: Vec<u8> = (0..length).map(|index| ((index * 31) >> 3) as u8).collect();
    let (mut count, mut received) = (0, Vec::new());
    let start = network.now;
    network.run_until("dati lontani", |network| {
        count += network.computers[1]
            .stack
            .send(&sender, &data[count..])
            .unwrap();
        let mut target = [0; 5000];
        let stack = &mut network.computers[0].stack;
        while let Ok(length @ 1..) = stack.receive(&client, &mut target) {
            received.extend_from_slice(&target[..length]);
        }
        received.len() == data.len()
    });
    assert!(received == data, "dati diversi");
    network.now - start
}

/// Con 32 KiB per viaggio, cinque milioni di byte vogliono almeno 153 viaggi: più di 15 secondi.
#[test]
fn distant_computers_are_not_slow() {
    let delay = Duration::from_millis(50);
    let time = time_to_send(5_000_000, delay, 0, SHARED);
    let before = time_to_send(5_000_000, delay, 0, 0);
    std::println!("5 MB da un computer lontano 100 ms: {time:?}, senza altra memoria {before:?}");
    assert!(time * 8 < before);
}

/// Con pacchetti persi e fuori ordine la memoria cresce mentre ci sono vuoti: i dati devono restare giusti.
#[test]
fn growing_keeps_lost_and_misplaced_data() {
    for loss in [40, 97, 311] {
        time_to_send(1_000_000, Duration::from_millis(5), loss, SHARED);
    }
}
