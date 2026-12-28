//! Configurazioni di una VPN e messaggi che arrivano dalla rete, prima e dopo lo scambio delle chiavi.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::net::SocketAddr;
use std::sync::LazyLock;

use nova_wireguard::{Configuration, Packet, Tunnel};

use super::Target;

pub(super) const TARGETS: &[Target] = &[
    Target {
        name: "vpn-configurazione",
        seeds: || vec![text(KEYS[0]).into_bytes()],
        run: configuration,
        is_fixed: false,
    },
    Target {
        name: "vpn-messaggi",
        seeds: messages,
        run: receive,
        is_fixed: false,
    },
];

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

fn text([private, peer]: [&str; 2]) -> String {
    format!(
        "[Interface]\nPrivateKey = {private}\nAddress = 10.8.0.2/32, fd00::2/128\nDNS = 10.8.0.1, casa\n\
         MTU = 1420\nListenPort = 1\nPostUp = comando # nota\n[Peer]\nPublicKey = {peer}\n\
         AllowedIPs = 0.0.0.0/1, 128.0.0.0/1, ::/0\nEndpoint = vpn.example.com:51820\n\
         PersistentKeepalive = 25\n"
    )
}

fn configuration(data: &[u8]) {
    let Ok(configuration) = Configuration::parse(data) else {
        return;
    };
    let _ = configuration.carries_everything();
    // Ciò che si mostra si deve poter rileggere.
    let peer = &configuration.peer;
    assert_eq!(peer.public_key.to_string().len(), 44);
    for network in peer.allowed.as_slice() {
        assert!(network.contains(network.address()));
    }
    let endpoint = peer.endpoint.to_string();
    let source = String::from_utf8_lossy(data).to_lowercase();
    if endpoint.is_ascii() && matches!(peer.endpoint.host, nova_wireguard::Host::Name(_)) {
        let (name, _) = endpoint.rsplit_once(':').unwrap();
        assert!(source.contains(&name.to_lowercase()));
    }
    Tunnel::new(&configuration).unwrap();
}

fn address() -> SocketAddr {
    SocketAddr::from(([192, 0, 2, 1], 51820))
}

fn tunnels() -> [Tunnel; 2] {
    KEYS.map(|keys| {
        let configuration = Configuration::parse(text(keys).as_bytes()).unwrap();
        Tunnel::new(&configuration).unwrap()
    })
}

/// Un messaggio di ogni tipo, da un vero scambio.
fn messages() -> Vec<Vec<u8>> {
    let [mut here, mut server] = tunnels();
    server.connect().unwrap();
    let request = here.connect().unwrap();
    let answer = server.receive(address(), request.clone()).send.remove(0);
    let data = here.receive(address(), answer.clone()).send.remove(0);
    // Richiesta di una prova, che il server manda quando è sotto carico.
    let cookie = [vec![3, 0, 0, 0], vec![0; 60]].concat();
    let messages = [request, answer, data].map(|message| message.to_vec());
    messages.into_iter().chain([cookie]).collect()
}

/// Nessun messaggio inventato deve consegnare un pacchetto o ottenere una risposta.
fn receive(data: &[u8]) {
    // Chi altera i dati non conosce le chiavi temporanee di questa prova.
    static TEXT: LazyLock<String> = LazyLock::new(|| text(KEYS[0]));
    let configuration = Configuration::parse(TEXT.as_bytes()).unwrap();
    let mut here = Tunnel::new(&configuration).unwrap();
    here.connect().unwrap();
    let received = here.receive(address(), Packet::copy_from(data));
    assert!(received.packet.is_none(), "pacchetto falso accettato");
    assert!(received.send.is_empty(), "risposta a un messaggio falso");
    assert_eq!(here.status().last_handshake, None);
}
