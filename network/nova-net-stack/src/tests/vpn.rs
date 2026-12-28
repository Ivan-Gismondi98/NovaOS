//! VPN: due computer sono le estremità, e il cavo mostra tutto ciò che esce dalle schede.

use super::*;
use crate::Tunnel;

const CLIENT: Ipv4Addr = Ipv4Addr::new(10, 9, 0, 2);
const SERVER: Ipv4Addr = Ipv4Addr::new(10, 9, 0, 1);
const CLIENT_V6: Ipv6Addr = Ipv6Addr::new(0xfd00, 9, 0, 0, 0, 0, 0, 2);
const SERVER_V6: Ipv6Addr = Ipv6Addr::new(0xfd00, 9, 0, 0, 0, 0, 0, 1);
const PORT: u16 = 51820;
const EVERYTHING: [&str; 2] = ["0.0.0.0/0", "::/0"];

fn tunnel(addresses: [IpAddr; 2], networks: &[&str], is_exclusive: bool) -> Tunnel {
    let network = |text: &&str| {
        let (address, prefix) = text.split_once('/').unwrap();
        (address.parse().unwrap(), prefix.parse().unwrap())
    };
    Tunnel {
        addresses: addresses.into(),
        networks: networks.iter().map(network).collect(),
        name_servers: Vec::new(),
        mtu: 1420,
        port: PORT,
        server: SocketAddr::new(Ipv4Addr::new(10, 0, 0, 11).into(), PORT),
        is_exclusive,
    }
}

/// Il secondo computer è il server: raggiunge il primo soltanto dalla VPN.
fn network(networks: &[&str], is_exclusive: bool) -> Network {
    let mut network = Network::new(2);
    let client = tunnel([CLIENT.into(), CLIENT_V6.into()], networks, is_exclusive);
    let server = [SERVER.into(), SERVER_V6.into()];
    let mut server = tunnel(server, &["10.9.0.2/32", "fd00:9::2/128"], false);
    server.server = SocketAddr::new(Ipv4Addr::new(10, 0, 0, 10).into(), PORT);
    network.computers[0]
        .stack
        .set_tunnel(Some(&client))
        .unwrap();
    network.computers[1]
        .stack
        .set_tunnel(Some(&server))
        .unwrap();
    network
}

impl Network {
    /// Trasporta i pacchetti della VPN, e li restituisce.
    fn carry(&mut self) -> Vec<Vec<u8>> {
        let mut carried = Vec::new();
        for (from, to) in [(0, 1), (1, 0)] {
            while let Some(packet) = self.computers[from].stack.next_for_tunnel() {
                self.computers[to].stack.receive_from_tunnel(&packet);
                carried.push(packet);
            }
        }
        carried
    }

    /// Come [`Self::run_until`], con la VPN. Restituisce il pacchetto più lungo che vi è passato.
    fn run_with_tunnel(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) -> usize {
        let mut longest = 0;
        self.run_until(what, |network| {
            let carried = network.carry();
            longest = longest.max(carried.iter().map(Vec::len).max().unwrap_or(0));
            done(network)
        });
        longest
    }

    /// Ascolta tutto il cavo.
    fn spy(&mut self) -> Plug {
        Plug::new(&self.cable)
    }
}

/// Indirizzi IP visibili sul cavo, tranne quelli delle reti locali di IPv6 e della loro configurazione.
fn visible(spy: &mut Plug) -> Vec<(IpAddr, IpAddr)> {
    let mut packet = [0; MAX_PACKET];
    let mut all = Vec::new();
    while let Some(length) = spy.receive(&mut packet) {
        let content = &packet[14..length];
        match packet[12..14] {
            [8, 0] => {
                let packet = Ipv4Packet::new_checked(content).unwrap();
                all.push((packet.src_addr().into(), packet.dst_addr().into()));
            }
            [0x86, 0xdd] => {
                let packet = Ipv6Packet::new_checked(content).unwrap();
                if matches!(packet.next_header(), IpProtocol::Tcp | IpProtocol::Udp) {
                    all.push((packet.src_addr().into(), packet.dst_addr().into()));
                }
            }
            _ => {}
        }
    }
    all
}

/// Trasferisce dati in entrambe le direzioni. Restituisce il pacchetto più lungo passato dalla VPN.
fn exchange(network: &mut Network, remote: IpAddr) -> usize {
    const LENGTH: usize = 100_000;
    let mut listener = network.computers[1].stack.listen(any(80)).unwrap();
    let connection = network.computers[0]
        .stack
        .connect(SocketAddr::new(remote, 80))
        .unwrap();
    let mut accepted = None;
    let (mut sent, mut waiting, mut received) = (0, Vec::new(), 0);
    let longest = network.run_with_tunnel("scambio", |network| {
        let [client, server] = &mut network.computers[..] else {
            unreachable!()
        };
        sent += client
            .stack
            .send(&connection, &vec![7; LENGTH - sent])
            .unwrap();
        accepted = accepted
            .take()
            .or_else(|| server.stack.accept(&mut listener));
        let mut data = [0; 2000];
        if let Some((connection, _)) = &accepted {
            let count = server.stack.receive(connection, &mut data).unwrap();
            waiting.extend_from_slice(&data[..count]);
            let count = server.stack.send(connection, &waiting).unwrap();
            waiting.drain(..count);
        }
        let count = client.stack.receive(&connection, &mut data).unwrap();
        assert!(data[..count].iter().all(|byte| *byte == 7));
        received += count;
        received == LENGTH
    });
    network.computers[0].stack.abort(connection);
    network.computers[1].stack.stop(listener);
    longest
}

#[test]
fn a_vpn_carries_everything_and_nothing_leaks() {
    let mut network = network(&EVERYTHING, true);
    let mut spy = network.spy();
    for remote in [SERVER.into(), SERVER_V6.into()] {
        let longest = exchange(&mut network, remote);
        assert!((1400..=1420).contains(&longest), "pacchetti da {longest}");
    }
    // Un messaggio più grande di un pacchetto della VPN si divide.
    let port = network.computers[0].stack.bind(any(0)).unwrap();
    let other = network.computers[1].stack.bind(any(5000)).unwrap();
    let data = [5; MAX_MESSAGE];
    let remote = SocketAddr::new(SERVER.into(), 5000);
    let stack = &mut network.computers[0].stack;
    assert_eq!(stack.send_to(&port, &data, remote), Ok(true));
    // Anche chi scrive alla rete locale, a Internet o a tutti passa dalla VPN, o si ferma.
    for address in ["10.0.0.1", "10.0.0.255", "192.0.2.7", "255.255.255.255"] {
        let remote = SocketAddr::new(address.parse().unwrap(), 7);
        let _ = network.computers[0].stack.send_to(&port, &[1], remote);
        let _ = network.computers[0].stack.connect(remote);
    }
    let _ = network.computers[0].stack.resolve("esempio.it");
    let longest = network.run_with_tunnel("messaggio diviso", |network| {
        let mut target = [0; MAX_MESSAGE];
        let received = network.computers[1].stack.receive_from(&other, &mut target);
        received.is_some_and(|(length, _)| target[..length] == data)
    });
    assert!(longest <= 1420, "pacchetti da {longest}");
    // Il tempo di rinnovare l'indirizzo.
    let before = network.router.inner.acknowledged;
    let mut seen = Vec::new();
    for _ in 0..LEASE {
        network.run(Duration::from_secs(1));
        network.carry();
        seen.append(&mut visible(&mut spy));
    }
    assert!(network.router.inner.acknowledged >= before + 2);
    let client: IpAddr = Ipv4Addr::new(10, 0, 0, 10).into();
    // Resta solo il rinnovo dell'indirizzo, chiesto al router.
    for (from, to) in seen {
        assert_ne!(from, IpAddr::from(CLIENT));
        assert!(
            from != client || to == IpAddr::from(ROUTER),
            "{from} → {to}"
        );
        assert!(
            !from.is_ipv6() || from == IpAddr::from(LOCAL_V6),
            "{from} → {to}"
        );
    }
}

#[test]
fn encrypted_messages_are_the_only_ones_outside() {
    let mut network = network(&EVERYTHING, true);
    let remote = SocketAddr::new(Ipv4Addr::new(10, 0, 0, 11).into(), PORT);
    let encrypted = network.computers[0].stack.bind(any(PORT)).unwrap();
    let other = network.computers[0].stack.bind(any(0)).unwrap();
    let server = network.computers[1].stack.bind(any(PORT)).unwrap();
    let stack = &mut network.computers[0].stack;
    assert_eq!(stack.send_to(&encrypted, b"cifrato", remote), Ok(true));
    assert_eq!(stack.send_to(&other, b"altro", remote), Ok(true));
    let mut target = [0; 100];
    let mut received = None;
    // Quello dell'altra porta passa dalla VPN, con l'indirizzo che il computer ha lì.
    let mut carried = Vec::new();
    network.run_until("messaggio cifrato", |network| {
        while let Some(packet) = network.computers[0].stack.next_for_tunnel() {
            carried.push(packet);
        }
        received = network.computers[1]
            .stack
            .receive_from(&server, &mut target);
        received.is_some()
    });
    let client = SocketAddr::new(Ipv4Addr::new(10, 0, 0, 10).into(), PORT);
    assert_eq!(received, Some((7, client)));
    assert_eq!(&target[..7], b"cifrato");
    let [packet] = &carried[..] else {
        panic!("{} pacchetti", carried.len());
    };
    let packet = Ipv4Packet::new_checked(&packet[..]).unwrap();
    assert_eq!(IpAddr::from(packet.src_addr()), IpAddr::from(CLIENT));

    // Arrivano le risposte del server, non i messaggi di altri alla stessa porta.
    let stranger = network.computers[1].stack.bind(any(1234)).unwrap();
    let stack = &mut network.computers[1].stack;
    assert_eq!(stack.send_to(&stranger, b"falso", client), Ok(true));
    assert_eq!(stack.send_to(&server, b"risposta", client), Ok(true));
    network.run_until("risposta", |network| {
        let stack = &mut network.computers[0].stack;
        received = stack.receive_from(&encrypted, &mut target);
        received.is_some()
    });
    assert_eq!(received, Some((8, remote)));
    network.run(Duration::from_secs(1));
    let stack = &mut network.computers[0].stack;
    assert_eq!(stack.receive_from(&encrypted, &mut target), None);
}

#[test]
fn a_partial_vpn_leaves_the_rest_alone() {
    let mut network = network(&["10.9.0.0/24"], false);
    let mut spy = network.spy();
    exchange(&mut network, SERVER.into());
    // Il tempo di concludere gli scambi.
    for _ in 0..100 {
        network.run(Duration::from_millis(10));
        network.carry();
    }
    for (from, to) in visible(&mut spy) {
        for address in [from, to] {
            assert!(!matches!(address, IpAddr::V4(address) if address.octets()[1] == 9));
        }
    }
    let connection = network.connect(ECHO);
    network.echo(&connection, 10_000);
    let connection = network.connect(ECHO_V6);
    network.echo(&connection, 10_000);

    // Dal cavo nessuno può fingersi nella VPN, né raggiungere l'indirizzo che il computer ha lì.
    let stack = &mut network.computers[1].stack;
    stack.set_tunnel(None).unwrap();
    network.computers[0].stack.listen(any(80)).unwrap();
    let port = network.computers[1].stack.bind(any(0)).unwrap();
    let remote = SocketAddr::new(CLIENT.into(), 80);
    let stack = &mut network.computers[1].stack;
    assert_eq!(stack.send_to(&port, b"prova", remote), Ok(true));
    network.run(Duration::from_secs(3));
    assert_eq!(network.computers[0].stack.next_for_tunnel(), None);
}

#[test]
fn starting_and_stopping_a_vpn_ends_misplaced_connections() {
    let mut network = Network::new(2);
    let outside = network.connect(ECHO);
    let outside_v6 = network.connect(ECHO_V6);
    let inside = SocketAddr::new(SERVER.into(), 80);
    let partial = tunnel([CLIENT.into(), CLIENT_V6.into()], &["10.9.0.0/24"], false);
    network.computers[0]
        .stack
        .set_tunnel(Some(&partial))
        .unwrap();
    network.echo(&outside, 1000);
    network.echo(&outside_v6, 1000);

    // Il tempo di concludere gli scambi.
    network.run(Duration::from_secs(1));
    // Senza nessuno che cifra il tentativo resta fermo, ma non passa altrove.
    let mut spy = network.spy();
    let waiting = network.computers[0].stack.connect(inside).unwrap();
    network.run(Duration::from_secs(3));
    assert_eq!(visible(&mut spy), []);
    assert!(network.computers[0].stack.has_for_tunnel());

    // Solo IPv4 passa dalla VPN, ma tutto il resto si ferma.
    let addresses = [CLIENT.into(), CLIENT_V6.into()];
    let everything = tunnel(addresses, &["0.0.0.0/0"], true);
    let stack = &mut network.computers[0].stack;
    stack.set_tunnel(Some(&everything)).unwrap();
    assert_eq!(stack.state(&outside), State::Closed);
    assert_eq!(stack.state(&outside_v6), State::Closed);
    assert_eq!(stack.state(&waiting), State::SynSent);
    assert_eq!(stack.reach(), [true, false]);
    assert_eq!(stack.connect(ECHO_V6).err(), Some(Refusal::NoAddress));
    network.run(Duration::from_secs(3));
    assert_eq!(visible(&mut spy), []);

    let stack = &mut network.computers[0].stack;
    stack.block();
    assert_eq!(stack.reach(), [false; 2]);
    for remote in [ECHO, ECHO_V6, inside] {
        assert_eq!(stack.connect(remote).err(), Some(Refusal::NoAddress));
    }
    assert_eq!(stack.resolve("esempio.it").err(), Some(Refusal::NoAddress));

    network.computers[0].stack.set_tunnel(None).unwrap();
    network.run_until("fine", |network| {
        network.computers[0].stack.state(&waiting) == State::Closed
    });
    let connection = network.connect(ECHO);
    network.echo(&connection, 1000);
}

#[test]
fn a_vpn_translates_names() {
    let mut network = Network::new(1);
    let mut vpn = tunnel([CLIENT.into(), CLIENT_V6.into()], &EVERYTHING, true);
    let stack = &mut network.computers[0].stack;
    let before = stack.name_servers();
    // Senza servizi propri la VPN trasporta le domande per quelli della rete.
    stack.set_tunnel(Some(&vpn)).unwrap();
    assert_eq!(stack.name_servers(), before);
    let server = IpAddr::from(Ipv4Addr::new(10, 9, 0, 53));
    vpn.name_servers = vec![server];
    stack.set_tunnel(Some(&vpn)).unwrap();
    assert_eq!(stack.name_servers(), [server]);
    let mut spy = network.spy();
    let query = network.computers[0].stack.resolve("esempio.it").unwrap();
    network.run(Duration::from_secs(1));
    assert_eq!(visible(&mut spy), []);
    let mut asked = 0;
    while let Some(packet) = network.computers[0].stack.next_for_tunnel() {
        let packet = Ipv4Packet::new_checked(&packet[..]).unwrap();
        assert_eq!(IpAddr::from(packet.dst_addr()), server);
        let packet = UdpPacket::new_checked(packet.payload()).unwrap();
        assert_eq!(packet.dst_port(), 53);
        asked += 1;
    }
    assert!(asked >= 2, "indirizzi IPv4 e IPv6");
    let stack = &mut network.computers[0].stack;
    stack.cancel(query);
    stack.set_tunnel(None).unwrap();
    assert_eq!(stack.name_servers(), before);
}

#[test]
fn a_vpn_server_cannot_configure_the_network() {
    let mut network = network(&EVERYTHING, true);
    let mut seen = Vec::new();
    // Messaggi veri della rete, tra cui quelli che assegnano gli indirizzi e annunciano i router.
    let mut spy = network.spy();
    network.computers[1].stack.restart(network.now);
    network.run(Duration::from_secs(5));
    let mut packet = [0; MAX_PACKET];
    while let Some(length) = spy.receive(&mut packet) {
        seen.push(packet[14..length].to_vec());
    }
    // Le richieste al servizio che assegna gli indirizzi non hanno effetto su chi non lo offre.
    seen.retain(|packet| packet[0] >> 4 != 4 || packet[22..24] != [0, 67]);
    assert!(seen.len() > 3);
    let stack = &mut network.computers[0].stack;
    for packet in &mut seen {
        stack.receive_from_tunnel(packet);
        // Lo stesso contenuto, come se fosse per questo computer.
        if packet[0] >> 4 == 6 {
            packet[8..24].copy_from_slice(&SERVER_V6.octets());
            packet[24..40].copy_from_slice(&CLIENT_V6.octets());
        } else if packet[0] >> 4 == 4 {
            packet[12..16].copy_from_slice(&SERVER.octets());
            packet[16..20].copy_from_slice(&CLIENT.octets());
        }
        stack.receive_from_tunnel(packet);
        assert!(!stack.buffers_are_waiting(), "{packet:x?}");
    }
    // Valori qualsiasi non hanno effetto.
    for length in 0..80 {
        for first in [0, 0x45, 0x60, 0xff] {
            let mut packet = vec![0xff; length];
            packet.iter_mut().take(1).for_each(|byte| *byte = first);
            network.computers[0].stack.receive_from_tunnel(&packet);
        }
    }
    exchange(&mut network, SERVER.into());
}

#[test]
fn unusable_vpns_are_refused() {
    let mut network = Network::new(1);
    let valid = || tunnel([CLIENT.into(), CLIENT_V6.into()], &EVERYTHING, true);
    let changes: [fn(&mut Tunnel); 9] = [
        |vpn| vpn.addresses.clear(),
        |vpn| vpn.addresses = vec![Ipv4Addr::LOCALHOST.into()],
        |vpn| vpn.addresses = vec![Ipv4Addr::new(224, 0, 0, 1).into()],
        |vpn| vpn.networks.push((Ipv4Addr::UNSPECIFIED.into(), 33)),
        |vpn| vpn.name_servers.push(Ipv4Addr::UNSPECIFIED.into()),
        |vpn| vpn.mtu = 575,
        |vpn| vpn.mtu = 1441,
        |vpn| vpn.port = 0,
        |vpn| vpn.server.set_port(0),
    ];
    let stack = &mut network.computers[0].stack;
    for change in changes {
        let mut vpn = valid();
        change(&mut vpn);
        assert_eq!(stack.set_tunnel(Some(&vpn)), Err(Refusal::Address));
    }
    assert!(!stack.uses_tunnel(SERVER.into()));
    assert_eq!(stack.set_tunnel(Some(&valid())), Ok(()));
    assert!(stack.uses_tunnel(SERVER.into()) && !stack.uses_tunnel(CLIENT.into()));
}
