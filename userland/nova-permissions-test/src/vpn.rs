//! Protocollo VPN sul sistema vero: numeri casuali, orologio e cifratura. I due lati sono in questo
//! programma e si scambiano i messaggi in memoria: il servizio di rete non usa ancora la VPN.

use std::net::SocketAddr;
use std::time::Instant;

use nova_wireguard::{Configuration, Packet, Tunnel};

/// Chiavi di RFC 7748, capitolo 6.1: pubbliche, solo per le prove.
const KEYS: [[&str; 2]; 2] = [
    [
        "dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=",
        "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=",
    ],
    [
        "XasIfmJKikt54X+Lg4AO5m87sSkmGLb9HC+LJ/+I4Os=",
        "hSDwCYkwp1R0i33ctD73Wg2/Og0mOBr066SpjqqbTmo=",
    ],
];
const LENGTH: usize = 1420;
const PACKETS: usize = 2000;

fn tunnel([private, peer]: [&str; 2]) -> Tunnel {
    let text = format!(
        "[Interface]\nPrivateKey={private}\nAddress=10.8.0.2/32\n\
         [Peer]\nPublicKey={peer}\nAllowedIPs=10.8.0.0/24\nEndpoint=192.0.2.1:51820\n"
    );
    Tunnel::new(&Configuration::parse(text.as_bytes()).unwrap()).unwrap()
}

/// Un pacchetto IPv4 da 10.8.0.2 a 10.8.0.1.
fn packet() -> Packet {
    let length = (LENGTH as u16).to_be_bytes();
    let mut bytes = vec![0x45, 0, length[0], length[1], 0, 0, 0, 0, 64, 17, 0, 0];
    bytes.extend([10, 8, 0, 2, 10, 8, 0, 1]);
    bytes.resize(LENGTH, 0x5a);
    Packet::copy_from(&bytes[..])
}

pub(crate) fn check() {
    let address = SocketAddr::from(([192, 0, 2, 1], 51820));
    let [mut here, mut server] = KEYS.map(tunnel);
    server.connect().unwrap();

    let start = Instant::now();
    let request = here.connect().unwrap();
    // Due richieste uguali indicherebbero numeri casuali ripetuti.
    let again = here.connect().unwrap();
    assert!(request[..] != again[..], "richieste uguali");
    let answer = server.receive(address, again).send.remove(0);
    let confirmation = here.receive(address, answer).send.remove(0);
    server.receive(address, confirmation);
    assert!(server.status().last_handshake.is_some());
    println!(
        "VPN: chiavi scambiate in {} ms",
        start.elapsed().as_millis()
    );

    let sent = packet();
    let start = Instant::now();
    for _ in 0..PACKETS {
        let message = here.send(sent.clone()).unwrap().unwrap();
        let mut altered = message.clone();
        let arrived = server.receive(address, message).packet.unwrap();
        assert!(arrived[..] == sent[..], "pacchetto errato");
        altered.buf_mut()[40] ^= 1;
        assert!(server.receive(address, altered).packet.is_none());
    }
    let millis = start.elapsed().as_millis().max(1);
    let megabits = (LENGTH * PACKETS * 8) as u128 / 1000 / millis;
    println!("VPN: {megabits} Mbit/s cifrati, decifrati e verificati due volte");
}
