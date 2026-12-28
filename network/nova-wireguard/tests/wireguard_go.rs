//! Collegamento con `wireguard-go`, un'implementazione indipendente. Servono `wireguard-go`,
//! `wireguard-tools`, `iproute2` e `iputils-ping`, che non fanno parte degli strumenti del progetto:
//!
//! ```text
//! cargo test --package nova-wireguard --test wireguard_go -- --ignored
//! ```
//!
//! Tutto avviene in una rete isolata del computer, senza accesso a Internet e senza `sudo`.

#![cfg(target_os = "linux")]
#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::io::Write;
use std::net::UdpSocket;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use std::{env, fs};

use nova_wireguard::{Configuration, Packet, Tunnel};

/// Chiavi di RFC 7748, capitolo 6.1: pubbliche, solo per le prove.
const PRIVATE: &str = "dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=";
const PUBLIC: &str = "hSDwCYkwp1R0i33ctD73Wg2/Og0mOBr066SpjqqbTmo=";
const PEER_PRIVATE: &str = "XasIfmJKikt54X+Lg4AO5m87sSkmGLb9HC+LJ/+I4Os=";
const PEER_PUBLIC: &str = "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=";
const PRESHARED: &str = PEER_PRIVATE;
const INSIDE: &str = "NOVA_PROVA_WIREGUARD";
const HERE: &str = "10.9.0.2";
const THERE: &str = "10.9.0.1";
const ECHO_REQUEST: u8 = 8;
const ECHO_REPLY: u8 = 0;

/// Un programma che si ferma alla fine della prova, anche se non riesce.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "servono wireguard-go e wireguard-tools"]
fn connects_to_wireguard_go() {
    if env::var_os(INSIDE).is_some() {
        return inside();
    }
    // Rete, cartelle e utente isolati: i comandi della prova non toccano quelli del computer.
    let status = Command::new("unshare")
        .args(["--map-root-user", "--net", "--mount"])
        .arg(env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "connects_to_wireguard_go",
            "--nocapture",
        ])
        .env(INSIDE, "1")
        .status()
        .unwrap();
    assert!(status.success());
}

fn inside() {
    run("mount -t tmpfs tmpfs /run");
    run("ip link set lo up");
    let server = Command::new("wireguard-go")
        .args(["--foreground", "wg0"])
        .spawn();
    let _server = Running(server.unwrap());
    while !fs::exists("/run/wireguard/wg0.sock").unwrap() {
        std::thread::sleep(Duration::from_millis(20));
    }
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    socket.connect("127.0.0.1:51820").unwrap();
    let port = socket.local_addr().unwrap().port();
    let mut set = Command::new("wg")
        .args(["setconf", "wg0", "/dev/stdin"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let text = format!(
        "[Interface]\nPrivateKey={PEER_PRIVATE}\nListenPort=51820\n[Peer]\nPublicKey={PUBLIC}\n\
         PresharedKey={PRESHARED}\nAllowedIPs={HERE}/32\nEndpoint=127.0.0.1:{port}\n"
    );
    set.stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    assert!(set.wait().unwrap().success());
    run("ip address add 10.9.0.1/24 dev wg0");
    run("ip link set wg0 up");

    let text = format!(
        "[Interface]\nPrivateKey={PRIVATE}\nAddress={HERE}/32\n[Peer]\nPublicKey={PEER_PUBLIC}\n\
         PresharedKey={PRESHARED}\nAllowedIPs={THERE}/32\nEndpoint=127.0.0.1:51820\n"
    );
    let mut tunnel = Tunnel::new(&Configuration::parse(text.as_bytes()).unwrap()).unwrap();

    // Prima inizia NOVA OS: Linux risponde agli echi, di ogni lunghezza.
    socket.send(&tunnel.connect().unwrap()).unwrap();
    for length in [0, 1, 7, 8, 9, 500, 1392] {
        let request = echo(ECHO_REQUEST, &vec![0x5a; length]);
        if let Some(message) = tunnel.send(request).unwrap() {
            socket.send(&message).unwrap();
        }
        let answer = next_packet(&socket, &mut tunnel);
        assert_eq!((answer[20], answer.len()), (ECHO_REPLY, 28 + length));
        assert!(answer[28..].iter().all(|&byte| byte == 0x5a));
    }
    assert!(tunnel.status().last_handshake.is_some());

    // Poi inizia l'altro, che ha dimenticato le chiavi: NOVA OS risponde.
    run("ip link set wg0 down");
    run("ip link set wg0 up");
    let ping = Command::new("ping")
        .args(["-c", "1", "-W", "5", HERE])
        .spawn();
    let mut ping = Running(ping.unwrap());
    let request = next_packet(&socket, &mut tunnel);
    assert_eq!(request[20], ECHO_REQUEST);
    let mut answer = echo(ECHO_REPLY, &request[28..]);
    // Identificativo e numero della richiesta.
    answer.buf_mut()[24..28].copy_from_slice(&request[24..28]);
    checksum(&mut answer.buf_mut()[20..], 2);
    let message = tunnel.send(answer).unwrap().unwrap();
    socket.send(&message).unwrap();
    assert!(ping.0.wait().unwrap().success());
}

/// Il prossimo pacchetto della VPN. Nel frattempo risponde ai messaggi di servizio.
fn next_packet(socket: &UdpSocket, tunnel: &mut Tunnel) -> Packet {
    let mut bytes = [0; 2048];
    loop {
        let length = socket.recv(&mut bytes).unwrap();
        let source = socket.peer_addr().unwrap();
        let received = tunnel.receive(source, Packet::copy_from(&bytes[..length]));
        for message in received.send {
            socket.send(&message).unwrap();
        }
        // Linux manda anche pacchetti propri sulla rete appena attivata.
        if let Some(packet) = received
            .packet
            .filter(|packet| packet[0] == 0x45 && packet[9] == 1)
        {
            return packet;
        }
    }
}

/// Un messaggio ICMP da questo lato all'altro.
fn echo(kind: u8, data: &[u8]) -> Packet {
    let length = u16::try_from(28 + data.len()).unwrap().to_be_bytes();
    let mut bytes = vec![0x45, 0, length[0], length[1], 0, 0, 0, 0, 64, 1, 0, 0];
    bytes.extend([10, 9, 0, 2, 10, 9, 0, 1]);
    checksum(&mut bytes, 10);
    bytes.extend([kind, 0, 0, 0, 0, 1, 0, 1]);
    bytes.extend(data);
    checksum(&mut bytes[20..], 2);
    Packet::copy_from(&bytes[..])
}

/// Scrive in `at` la somma di controllo di RFC 1071.
fn checksum(bytes: &mut [u8], at: usize) {
    bytes[at..at + 2].fill(0);
    let words = bytes.chunks(2);
    let sum: u32 = words
        .map(|word| u32::from(word[0]) << 8 | u32::from(*word.get(1).unwrap_or(&0)))
        .sum();
    let sum = (sum & 0xffff) + (sum >> 16);
    let sum = !((sum & 0xffff) + (sum >> 16)) as u16;
    bytes[at..at + 2].copy_from_slice(&sum.to_be_bytes());
}

fn run(command: &str) {
    let mut words = command.split(' ');
    let status = Command::new(words.next().unwrap())
        .args(words)
        .status()
        .unwrap();
    assert!(status.success(), "{command}");
}
