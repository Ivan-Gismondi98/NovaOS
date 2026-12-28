//! Due lati dello stesso collegamento, con l'orologio comandato dalle prove.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use core::net::SocketAddr;
use core::time::Duration;

use mock_instant::thread_local::MockClock;
use nova_wireguard::{Configuration, Packet, Refused, Tick, Tunnel};

/// Chiavi di RFC 7748, capitolo 6.1: pubbliche, solo per le prove.
const ALICE: [&str; 2] = [
    "dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=",
    "hSDwCYkwp1R0i33ctD73Wg2/Og0mOBr066SpjqqbTmo=",
];
const BOB: [&str; 2] = [
    "XasIfmJKikt54X+Lg4AO5m87sSkmGLb9HC+LJ/+I4Os=",
    "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=",
];
const ALICE_ADDRESS: [u8; 4] = [10, 8, 0, 2];
const BOB_ADDRESS: [u8; 4] = [10, 8, 0, 1];

fn tunnel(private: &str, peer: &str, allowed: &str, more: &str) -> Tunnel {
    let text = format!(
        "[Interface]\nPrivateKey={private}\nAddress=10.8.0.0/24\n\
         [Peer]\nPublicKey={peer}\nAllowedIPs={allowed}\nEndpoint=192.0.2.1:51820\n{more}\n"
    );
    Tunnel::new(&Configuration::parse(text.as_bytes()).unwrap()).unwrap()
}

/// Questo computer e il server, già pronto a rispondere.
fn both() -> (Tunnel, Tunnel) {
    let alice = tunnel(ALICE[0], BOB[1], "10.8.0.1/32", "");
    let mut bob = tunnel(BOB[0], ALICE[1], "10.8.0.2/32", "");
    bob.connect().unwrap();
    (alice, bob)
}

fn address() -> SocketAddr {
    "192.0.2.7:40000".parse().unwrap()
}

fn packet(source: [u8; 4], destination: [u8; 4], data: &[u8]) -> Packet {
    let length = u16::try_from(20 + data.len()).unwrap().to_be_bytes();
    let mut bytes = vec![0x45, 0, length[0], length[1], 0, 0, 0, 0, 64, 17, 0, 0];
    bytes.extend(source);
    bytes.extend(destination);
    bytes.extend(data);
    Packet::copy_from(&bytes[..])
}

/// Consegna i messaggi finché ce ne sono. Restituisce i pacchetti arrivati ad `a` e a `b`.
fn deliver(a: &mut Tunnel, b: &mut Tunnel, first: Packet) -> [Vec<Packet>; 2] {
    let mut arrived = [Vec::new(), Vec::new()];
    let mut travelling = vec![(1, first)];
    while let Some((side, message)) = travelling.pop() {
        let target = if side == 0 { &mut *a } else { &mut *b };
        let received = target.receive(address(), message);
        arrived[side].extend(received.packet);
        travelling.extend(received.send.into_iter().map(|message| (1 - side, message)));
    }
    arrived
}

fn wait(tunnel: &mut Tunnel, seconds: u64) -> Vec<Tick> {
    let mut ticks = Vec::new();
    for _ in 0..seconds * 4 {
        MockClock::advance(Duration::from_millis(250));
        let tick = tunnel.tick();
        if !matches!(tick, Tick::Nothing) {
            ticks.push(tick);
        }
    }
    ticks
}

#[test]
fn nothing_leaves_before_connecting() {
    let mut idle = tunnel(ALICE[0], BOB[1], "0.0.0.0/0", "PersistentKeepalive=1");
    assert!(wait(&mut idle, 600).is_empty());
    let refused = idle.send(packet(ALICE_ADDRESS, BOB_ADDRESS, b"ciao"));
    assert_eq!(refused.err(), Some(Refused::NotConnected));
    // Non risponde neanche a una richiesta valida.
    let request = tunnel(BOB[0], ALICE[1], "0.0.0.0/0", "").connect().unwrap();
    let received = idle.receive(address(), request);
    assert!(received.send.is_empty() && received.packet.is_none());
    assert_eq!(
        (idle.status().sent, idle.status().last_handshake),
        (0, None)
    );
}

#[test]
fn packets_travel_in_both_directions() {
    let (mut alice, mut bob) = both();
    let request = alice.connect().unwrap();
    // Questo pacchetto attende le chiavi, poi parte da solo.
    let first = packet(ALICE_ADDRESS, BOB_ADDRESS, b"prima delle chiavi");
    assert!(alice.send(first.clone()).unwrap().is_none());
    assert!(alice.status().waiting);
    let [_, arrived] = deliver(&mut alice, &mut bob, request);
    assert_eq!(arrived.len(), 1);
    assert_eq!(arrived[0][..], first[..]);
    assert!(!alice.status().waiting && alice.status().last_handshake.is_some());

    for length in [0, 1, 15, 16, 17, 1400] {
        let sent = packet(BOB_ADDRESS, ALICE_ADDRESS, &vec![7; length]);
        let message = bob.send(sent.clone()).unwrap().unwrap();
        assert!(!message.windows(8).any(|bytes| bytes == [7; 8]));
        let [_, arrived] = deliver(&mut bob, &mut alice, message);
        assert_eq!(arrived[0][..], sent[..]);
    }
}

#[test]
fn only_allowed_addresses_pass() {
    let (mut alice, mut bob) = both();
    let request = alice.connect().unwrap();
    deliver(&mut alice, &mut bob, request);
    let mut refused = |packet| alice.send(packet).err();
    let elsewhere = packet(ALICE_ADDRESS, [10, 8, 0, 9], b"");
    assert_eq!(refused(elsewhere), Some(Refused::NotAllowed));
    let long = packet(ALICE_ADDRESS, BOB_ADDRESS, &[0; 1401]);
    assert_eq!(refused(long), Some(Refused::TooLong));
    for malformed in [&[][..], &[0x45; 10], &[0x50; 40], &[0x60; 20]] {
        let malformed = Packet::copy_from(malformed);
        assert_eq!(refused(malformed), Some(Refused::Malformed));
    }
    // Il server non può fingere un altro mittente.
    let false_source = packet([10, 8, 0, 9], ALICE_ADDRESS, b"");
    let message = bob.send(false_source).unwrap().unwrap();
    let [_, arrived] = deliver(&mut bob, &mut alice, message);
    assert!(arrived.is_empty());
}

#[test]
fn altered_and_repeated_messages_are_ignored() {
    let (mut alice, mut bob) = both();
    let request = alice.connect().unwrap();
    // Gli ultimi 16 byte contano solo quando il server è sotto carico.
    for index in 0..request.len() - 16 {
        let mut altered = request.clone();
        altered.buf_mut()[index] ^= 0x10;
        let received = bob.receive(address(), altered);
        assert!(
            received.send.is_empty() && received.packet.is_none(),
            "{index}"
        );
    }
    deliver(&mut alice, &mut bob, request.clone());
    assert!(bob.receive(address(), request).send.is_empty());

    let sent = packet(ALICE_ADDRESS, BOB_ADDRESS, b"una volta sola");
    let message = alice.send(sent).unwrap().unwrap();
    // I byte da 1 a 3 sono riservati: non hanno significato e il protocollo non li protegge.
    for index in (0..message.len()).filter(|index| !(1..4).contains(index)) {
        let mut altered = message.clone();
        altered.buf_mut()[index] ^= 1;
        let received = bob.receive(address(), altered);
        assert!(received.packet.is_none(), "{index}");
        assert!(
            bob.receive(address(), Packet::copy_from(&message[..index]))
                .packet
                .is_none()
        );
    }
    assert!(bob.receive(address(), message.clone()).packet.is_some());
    assert!(bob.receive(address(), message).packet.is_none());
}

#[test]
fn wrong_keys_never_connect() {
    let (mut alice, _) = both();
    let request = alice.connect().unwrap();
    // Un server con un'altra chiave, e uno che attende un altro computer.
    let mut other = tunnel(ALICE[0], BOB[1], "0.0.0.0/0", "");
    let mut stranger = tunnel(BOB[0], BOB[1], "0.0.0.0/0", "");
    // Un server che chiede anche la chiave aggiuntiva.
    let more = format!("PresharedKey={}", ALICE[1]);
    let mut stricter = tunnel(BOB[0], ALICE[1], "0.0.0.0/0", &more);
    for server in [&mut other, &mut stranger, &mut stricter] {
        server.connect().unwrap();
        deliver(&mut alice, server, request.clone());
        assert_eq!(alice.status().last_handshake, None);
    }
}

#[test]
fn a_silent_server_is_reported_once() {
    let (mut alice, _) = both();
    alice.connect().unwrap();
    let ticks = wait(&mut alice, 85);
    assert!((14..=17).contains(&ticks.len()), "{}", ticks.len());
    assert!(ticks.iter().all(|tick| matches!(tick, Tick::Send(_))));
    let ticks = wait(&mut alice, 600);
    let (last, retries) = ticks.split_last().unwrap();
    assert!(matches!(last, Tick::Unreachable) && retries.len() <= 1);
    assert!(alice.connect().is_some());
}

#[test]
fn a_server_that_disappears_is_noticed() {
    let (mut alice, mut bob) = both();
    let request = alice.connect().unwrap();
    deliver(&mut alice, &mut bob, request);
    let sent = packet(ALICE_ADDRESS, BOB_ADDRESS, b"nessuno risponde");
    alice.send(sent).unwrap().unwrap();
    let ticks = wait(&mut alice, 120);
    assert!(matches!(ticks[0], Tick::Send(_)));
    assert!(matches!(ticks.last(), Some(Tick::Unreachable)));
    // Il server riappare, avendo dimenticato tutto.
    let (_, mut bob) = both();
    let request = alice.connect().unwrap();
    deliver(&mut alice, &mut bob, request);
    assert!(alice.status().last_handshake.is_some());
}

#[test]
fn an_unused_connection_sleeps_and_wakes_up() {
    let (mut alice, mut bob) = both();
    let request = alice.connect().unwrap();
    deliver(&mut alice, &mut bob, request);
    assert!(wait(&mut alice, 3600).is_empty());
    assert_eq!(alice.status().last_handshake, None);
    bob.connect().unwrap();
    let sent = packet(ALICE_ADDRESS, BOB_ADDRESS, b"di nuovo");
    let request = alice.send(sent).unwrap().unwrap();
    let [_, arrived] = deliver(&mut alice, &mut bob, request);
    assert_eq!(arrived.len(), 1);
}

#[test]
fn keys_are_renewed_during_use() {
    let (mut alice, mut bob) = both();
    let request = alice.connect().unwrap();
    deliver(&mut alice, &mut bob, request);
    let mut renewed = 0;
    for _ in 0..600 {
        for tick in wait(&mut alice, 1) {
            let Tick::Send(message) = tick else {
                panic!("collegamento perso");
            };
            // Le richieste di chiavi sono lunghe 148 byte.
            renewed += usize::from(message.len() == 148);
            deliver(&mut alice, &mut bob, message);
        }
        bob.tick();
        let sent = packet(ALICE_ADDRESS, BOB_ADDRESS, b"dati");
        let message = alice.send(sent).unwrap().unwrap();
        let [_, arrived] = deliver(&mut alice, &mut bob, message);
        assert_eq!(arrived.len(), 1);
        let answer = packet(BOB_ADDRESS, ALICE_ADDRESS, b"risposta");
        let message = bob.send(answer).unwrap().unwrap();
        deliver(&mut bob, &mut alice, message);
    }
    assert!((4..=5).contains(&renewed), "{renewed}");
}

#[test]
fn periodic_messages_follow_the_configuration() {
    let (_, mut bob) = both();
    let mut alice = tunnel(ALICE[0], BOB[1], "10.8.0.1/32", "PersistentKeepalive=25");
    let request = alice.connect().unwrap();
    deliver(&mut alice, &mut bob, request);
    let ticks = wait(&mut alice, 101);
    // Vuoti: intestazione e prova di integrità.
    let empty = |tick: &&Tick| matches!(tick, Tick::Send(message) if message.len() == 32);
    assert_eq!((ticks.len(), ticks.iter().filter(empty).count()), (4, 4));
}

#[test]
fn a_clock_set_back_does_not_prevent_the_connection() {
    let (mut alice, mut bob) = both();
    alice.advance_time(alice.time() + Duration::from_secs(3600));
    let request = alice.connect().unwrap();
    deliver(&mut alice, &mut bob, request);
    assert!(!alice.status().waiting);
    // Le frazioni di secondo contano: chi conserva l'ora la arrotonda per eccesso.
    let last = alice.time() + Duration::from_secs(1);

    for (time, is_accepted) in [(None, false), (Some(last), true)] {
        let mut later = both().0;
        assert!(later.time() < last);
        if let Some(time) = time {
            later.advance_time(time);
        }
        let request = later.connect().unwrap();
        deliver(&mut later, &mut bob, request);
        assert_eq!(!later.status().waiting, is_accepted);
        // Un'ora già superata non cambia nulla.
        let time = later.time();
        later.advance_time(Duration::ZERO);
        assert_eq!(later.time(), time);
        // Il server limita anche la frequenza delle richieste.
        MockClock::advance(Duration::from_secs(1));
    }
}
