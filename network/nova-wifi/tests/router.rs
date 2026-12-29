//! Collegamento con un router simulato, che usa le librerie di cifratura senza passare dal nostro
//! codice. `Router` conosce solo i messaggi: ogni prova decide che cosa arriva e che cosa si perde.
#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::time::Duration;

use aes::Aes128;
use aes_kw::KwAes128;
use ccm::Ccm;
use ccm::aead::{AeadInOut, KeyInit};
use ccm::consts::{U8, U13};
use cmac::Cmac;
use hmac::{Hmac, Mac};
use nova_wifi::{
    Address, Credentials, Failure, Network, Passphrase, Reception, Refused, Scan, Security, Ssid,
    State, Station, probe_request,
};
use sha1::Sha1;
use sha2::Sha256;

const OWN: Address = Address([0x02, 0, 0, 0, 0, 0x01]);
const ROUTER: Address = Address([0x02, 0, 0, 0, 0, 0xaa]);
const OTHER: Address = Address([0x02, 0, 0, 0, 0, 0xbb]);
const HERE: Reception = Reception {
    channel: 6,
    signal: -50,
};
const RSN_SHA1: [u8; 22] = [
    48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 2, 12, 0,
];
const RSN_SHA256: [u8; 22] = [
    48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 6, 0, 0,
];
const LLC: [u8; 6] = [0xaa, 0xaa, 3, 0, 0, 0];
const PING: &[u8] = b"\x45\x00ping";

fn at(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

fn name() -> Ssid {
    Ssid::new(b"Casa").unwrap()
}

fn credentials(text: &str) -> Credentials {
    Credentials::Passphrase(Passphrase::new(text, &name()).unwrap())
}

struct Router {
    rsn: Option<[u8; 22]>,
    master: [u8; 32],
    nonce: [u8; 32],
    group: (u8, [u8; 16]),
    group_number: u64,
    keys: Option<[u8; 48]>,
    counter: u64,
    number: u64,
}

impl Router {
    fn new(rsn: Option<[u8; 22]>) -> Self {
        let mut master = [0; 32];
        pbkdf2::pbkdf2::<Hmac<Sha1>>(b"buongiorno", b"Casa", 4096, &mut master).unwrap();
        Self {
            rsn,
            master,
            nonce: [9; 32],
            group: (1, [0x47; 16]),
            group_number: 5,
            keys: None,
            counter: 0,
            number: 0,
        }
    }

    fn head(control: u16, to: Address, source: Address) -> Vec<u8> {
        let mut bytes = control.to_le_bytes().to_vec();
        bytes.extend([0, 0]);
        for address in [to, ROUTER, source] {
            bytes.extend(address.0);
        }
        bytes.extend([0, 0]);
        bytes
    }

    fn beacon(&self) -> Vec<u8> {
        let mut bytes = Self::head(0x0080, Address::EVERYONE, ROUTER);
        bytes.extend([0; 8]);
        bytes.extend([100, 0, if self.rsn.is_some() { 0x11 } else { 1 }, 0]);
        bytes.extend(b"\x00\x04Casa\x01\x01\x82\x03\x01\x0b");
        bytes.extend(self.rsn.iter().flatten());
        bytes
    }

    fn network(&self) -> Network {
        let mut scan = Scan::new();
        scan.receive(&self.beacon(), HERE);
        scan.networks().remove(0)
    }

    fn uses_sha256(&self) -> bool {
        self.rsn == Some(RSN_SHA256)
    }

    fn derive(&self, other: &[u8]) -> [u8; 48] {
        let mut context = b"Pairwise key expansion".to_vec();
        if !self.uses_sha256() {
            context.push(0);
        }
        context.extend(OWN.0);
        context.extend(ROUTER.0);
        let own = &self.nonce[..];
        context.extend(own.min(other));
        context.extend(own.max(other));
        let mut output = Vec::new();
        for counter in 0..3 {
            if self.uses_sha256() {
                let mut code = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.master).unwrap();
                code.update(&[counter + 1, 0]);
                code.update(&context);
                code.update(&384u16.to_le_bytes());
                output.extend(code.finalize().into_bytes());
            } else {
                let mut code = <Hmac<Sha1> as KeyInit>::new_from_slice(&self.master).unwrap();
                code.update(&context);
                code.update(&[counter]);
                output.extend(code.finalize().into_bytes());
            }
        }
        *output.first_chunk().unwrap()
    }

    fn sign(&self, keys: &[u8; 48], message: &[u8]) -> Vec<u8> {
        if self.uses_sha256() {
            let mut code = <Cmac<Aes128> as KeyInit>::new_from_slice(&keys[..16]).unwrap();
            code.update(message);
            code.finalize().into_bytes().to_vec()
        } else {
            let mut code = <Hmac<Sha1> as KeyInit>::new_from_slice(&keys[..16]).unwrap();
            code.update(message);
            code.finalize().into_bytes()[..16].to_vec()
        }
    }

    /// Messaggio delle chiavi, ancora senza intestazione radio.
    fn key_message(&mut self, flags: u16, data: &[u8], keys: Option<&[u8; 48]>) -> Vec<u8> {
        self.counter += 1;
        let version = if self.uses_sha256() { 3 } else { 2 };
        let mut bytes = vec![2, 3];
        bytes.extend(u16::try_from(95 + data.len()).unwrap().to_be_bytes());
        bytes.push(2);
        bytes.extend((flags | version).to_be_bytes());
        bytes.extend([0, 16]);
        bytes.extend(self.counter.to_be_bytes());
        bytes.extend(self.nonce);
        bytes.extend([0; 16]);
        bytes.extend(self.group_number.to_le_bytes());
        bytes.extend([0; 24]);
        bytes.extend(u16::try_from(data.len()).unwrap().to_be_bytes());
        bytes.extend(data);
        if let Some(keys) = keys {
            let code = self.sign(keys, &bytes);
            bytes[81..97].copy_from_slice(&code);
        }
        bytes
    }

    fn first(&mut self) -> Vec<u8> {
        let message = self.key_message(0x0088, &[], None);
        plain([0x88, 0x8e], &message)
    }

    fn group_element(&self) -> Vec<u8> {
        let mut data = vec![0xdd, 22, 0, 15, 172, 1, self.group.0, 0];
        data.extend(self.group.1);
        data
    }

    fn third(&mut self, rsn: &[u8]) -> Vec<u8> {
        let keys = self.keys.unwrap();
        let mut data = rsn.to_vec();
        data.extend(self.group_element());
        let data = wrap(&keys, data);
        let message = self.key_message(0x13c8, &data, Some(&keys));
        plain([0x88, 0x8e], &message)
    }

    fn new_group(&mut self) -> Vec<u8> {
        let keys = self.keys.unwrap();
        let data = wrap(&keys, self.group_element());
        self.key_message(0x1380, &data, Some(&keys))
    }

    /// Controlla la firma di una risposta e ne restituisce numero casuale e dati.
    fn check(&self, message: &[u8], keys: &[u8; 48]) -> bool {
        let mut copy = message.to_vec();
        copy[81..97].fill(0);
        self.sign(keys, &copy) == message[81..97]
    }

    /// Legge la seconda risposta e, se la password è giusta, ricorda le chiavi.
    fn accept_second(&mut self, frame: &[u8]) -> bool {
        let message = payload(frame, [0x88, 0x8e]);
        let keys = self.derive(&message[17..49]);
        let is_right = self.check(message, &keys);
        if is_right {
            assert_eq!(message[9..17], self.counter.to_be_bytes());
            assert_eq!(message[99..101], [48, 20]);
            self.keys = Some(keys);
        }
        is_right
    }

    fn encrypted(&mut self, to: Address, source: Address, kind: [u8; 2], data: &[u8]) -> Vec<u8> {
        self.number += 1;
        let (key, index, number) = if to == Address::EVERYONE {
            (self.group.1, self.group.0, self.group_number + self.number)
        } else {
            (
                *self.keys.unwrap()[32..].first_chunk().unwrap(),
                0,
                self.number,
            )
        };
        seal(
            &key,
            index,
            number,
            Self::head(0x4208, to, source),
            kind,
            data,
        )
    }
}

fn wrap(keys: &[u8; 48], mut data: Vec<u8>) -> Vec<u8> {
    if !data.len().is_multiple_of(8) {
        data.push(0xdd);
        data.resize(data.len().next_multiple_of(8), 0);
    }
    let mut output = vec![0; data.len() + 8];
    KwAes128::new_from_slice(&keys[16..32])
        .unwrap()
        .wrap_key(&data, &mut output)
        .unwrap();
    output
}

fn plain(kind: [u8; 2], data: &[u8]) -> Vec<u8> {
    [&Router::head(0x0208, OWN, ROUTER)[..], &LLC, &kind, data].concat()
}

fn seal(
    key: &[u8; 16],
    index: u8,
    number: u64,
    mut head: Vec<u8>,
    kind: [u8; 2],
    data: &[u8],
) -> Vec<u8> {
    let [_, _, n5, n4, n3, n2, n1, n0] = number.to_be_bytes();
    let nonce = [&[0][..], &head[10..16], &[n5, n4, n3, n2, n1, n0]].concat();
    let nonce: [u8; 13] = nonce.try_into().unwrap();
    let extra = [&head[..2], &head[4..22], &[0, 0]].concat();
    let mut sealed = [&LLC[..], &kind, data].concat();
    let code = Ccm::<Aes128, U8, U13>::new_from_slice(key)
        .unwrap()
        .encrypt_inout_detached(&nonce.into(), &extra, sealed.as_mut_slice().into())
        .unwrap();
    head.extend([n0, n1, 0, 0x20 | index << 6, n2, n3, n4, n5]);
    head.extend(sealed);
    head.extend(code);
    head
}

fn payload(frame: &[u8], kind: [u8; 2]) -> &[u8] {
    assert_eq!(frame[1] & 0x40, 0, "il messaggio è cifrato");
    assert_eq!(frame[24..30], LLC);
    assert_eq!(frame[30..32], kind);
    &frame[32..]
}

/// Un collegamento che ha ricevuto le prime risposte e attende le chiavi, o è pronto se è aperto.
fn joined(router: &Router, credentials: &Credentials) -> Station {
    let mut station = Station::new(OWN);
    station
        .connect(&router.network(), &name(), credentials, [3; 32], at(0))
        .unwrap();
    let request = station.transmit().unwrap();
    assert_eq!(request[..2], [0xb0, 0]);
    assert_eq!(station.channel(), Some(11));

    let mut answer = Router::head(0x00b0, OWN, ROUTER);
    answer.extend([0, 0, 2, 0, 0, 0]);
    assert!(station.receive(&answer, at(1)).is_none());
    let request = station.transmit().unwrap();
    assert_eq!(request[..2], [0, 0]);
    assert!(request[28..].starts_with(b"\x00\x04Casa"));
    if let Some(rsn) = router.rsn {
        assert_eq!(
            request[request.len() - 22..][..20],
            [&rsn[..14], &rsn[14..20]].concat()
        );
    }

    let mut answer = Router::head(0x0010, OWN, ROUTER);
    answer.extend([1, 0, 0, 0, 1, 0xc0]);
    station.receive(&answer, at(2));
    station
}

fn connected(rsn: [u8; 22]) -> (Router, Station) {
    let mut router = Router::new(Some(rsn));
    let mut station = joined(&router, &credentials("buongiorno"));
    assert_eq!(station.state(), State::Securing);
    station.receive(&router.first(), at(3));
    assert!(router.accept_second(&station.transmit().unwrap()));
    station.receive(&router.third(&rsn), at(4));
    let fourth = station.transmit().unwrap();
    let message = payload(&fourth, [0x88, 0x8e]);
    assert!(router.check(message, &router.keys.unwrap()));
    assert_eq!(station.state(), State::Connected);
    assert!(station.transmit().is_none());
    (router, station)
}

fn packet(to: Address, from: Address, data: &[u8]) -> Vec<u8> {
    [&to.0[..], &from.0, &[8, 0], data].concat()
}

/// Un pacchetto nelle due direzioni. Il messaggio cifrato deve essere quello atteso, byte per byte.
fn exchange(router: &mut Router, station: &mut Station, number: u64) {
    let incoming = router.encrypted(OWN, OTHER, [8, 0], PING);
    assert_eq!(
        station.receive(&incoming, at(10)).unwrap(),
        packet(OWN, OTHER, PING)
    );
    station.send(&packet(OTHER, OWN, PING)).unwrap();
    let sent = station.transmit().unwrap();
    assert_eq!(sent[..2], [0x08, 0x41]);
    assert_eq!(sent[4..22], [ROUTER.0, OWN.0, OTHER.0].concat());
    let key = router.keys.unwrap()[32..].first_chunk().copied().unwrap();
    let expected = seal(&key, 0, number, sent[..24].to_vec(), [8, 0], PING);
    assert_eq!(sent, expected);
}

#[test]
fn packets_pass_after_the_keys_are_agreed() {
    for rsn in [RSN_SHA1, RSN_SHA256] {
        let (mut router, mut station) = connected(rsn);
        for number in 1..=300 {
            exchange(&mut router, &mut station, number);
        }
        let everyone = router.encrypted(Address::EVERYONE, OTHER, [8, 0], PING);
        assert_eq!(
            station.receive(&everyone, at(11)).unwrap(),
            packet(Address::EVERYONE, OTHER, PING)
        );
        // Il router ripete a tutti ciò che il computer ha inviato: non deve tornare indietro.
        let own = router.encrypted(Address::EVERYONE, OWN, [8, 0], PING);
        assert!(station.receive(&own, at(12)).is_none());
    }
}

#[test]
fn open_networks_need_an_explicit_choice() {
    let router = Router::new(None);
    let network = router.network();
    assert_eq!(network.security, Security::Open);
    let mut station = Station::new(OWN);
    let secret = credentials("buongiorno");
    assert_eq!(
        station.connect(&network, &name(), &secret, [3; 32], at(0)),
        Err(Refused::Security)
    );
    let protected = Router::new(Some(RSN_SHA1)).network();
    assert_eq!(
        station.connect(&protected, &name(), &Credentials::None, [3; 32], at(0)),
        Err(Refused::Security)
    );

    let mut station = joined(&router, &Credentials::None);
    assert_eq!(station.state(), State::Connected);
    assert!(station.receive(&plain([8, 0], PING), at(3)).is_some());
    station.send(&packet(OTHER, OWN, PING)).unwrap();
    assert_eq!(payload(&station.transmit().unwrap(), [8, 0]), PING);
}

#[test]
fn a_wrong_passphrase_is_reported() {
    for is_told in [true, false] {
        let mut router = Router::new(Some(RSN_SHA1));
        let mut station = joined(&router, &credentials("buonanotte"));
        station.receive(&router.first(), at(3));
        assert!(!router.accept_second(&station.transmit().unwrap()));
        if is_told {
            let mut goodbye = Router::head(0x00c0, OWN, ROUTER);
            goodbye.extend([15, 0]);
            station.receive(&goodbye, at(4));
        } else {
            station.tick(at(5_100));
        }
        assert_eq!(station.state(), State::Failed(Failure::WrongPassphrase));
    }
}

#[test]
fn requests_are_repeated_then_abandoned() {
    let router = Router::new(Some(RSN_SHA1));
    let mut station = Station::new(OWN);
    let secret = credentials("buongiorno");
    station
        .connect(&router.network(), &name(), &secret, [3; 32], at(0))
        .unwrap();
    for time in (0..2_000).step_by(50) {
        station.tick(at(time));
    }
    assert_eq!(station.state(), State::Failed(Failure::Silence));

    // Quando la rete sparisce il collegamento si chiude; finché si annuncia resta.
    let (router, mut station) = connected(RSN_SHA1);
    station.receive(&router.beacon(), at(9_000));
    station.tick(at(18_900));
    assert_eq!(station.state(), State::Connected);
    station.tick(at(19_100));
    assert_eq!(station.state(), State::Failed(Failure::Silence));
    assert_eq!(
        station.send(&packet(OTHER, OWN, PING)),
        Err(Refused::NotConnected)
    );
}

/// L'attacco KRACK: far ripetere la terza richiesta per riportare indietro i numeri dei messaggi.
#[test]
fn repeated_requests_do_not_reset_the_keys() {
    let (mut router, mut station) = connected(RSN_SHA1);
    exchange(&mut router, &mut station, 1);
    let old = router.encrypted(OWN, OTHER, [8, 0], PING);
    let old_group = router.encrypted(Address::EVERYONE, OTHER, [8, 0], PING);
    assert!(station.receive(&old, at(11)).is_some());
    assert!(station.receive(&old_group, at(11)).is_some());

    let third = router.third(&RSN_SHA1);
    station.receive(&third, at(12));
    // La risposta è leggibile da un router che non ha ricevuto la prima.
    let answer = station.transmit().unwrap();
    assert!(router.check(payload(&answer, [0x88, 0x8e]), &router.keys.unwrap()));
    station.receive(&third, at(13));
    assert!(station.transmit().is_none(), "stesso contatore");

    assert!(station.receive(&old, at(14)).is_none());
    assert!(station.receive(&old_group, at(14)).is_none());
    exchange(&mut router, &mut station, 2);
}

#[test]
fn group_keys_change_only_inside_the_encrypted_link() {
    let (mut router, mut station) = connected(RSN_SHA1);
    let old = router.encrypted(Address::EVERYONE, OTHER, [8, 0], PING);
    station.receive(&old, at(10)).unwrap();

    // Con la stessa chiave i numeri non ripartono.
    let message = router.new_group();
    let frame = router.encrypted(OWN, ROUTER, [0x88, 0x8e], &message);
    station.receive(&frame, at(11));
    assert_eq!(station.transmit().unwrap()[1] & 0x40, 0x40);
    assert!(station.receive(&old, at(12)).is_none());

    router.group = (2, [0x99; 16]);
    let message = router.new_group();
    station.receive(&plain([0x88, 0x8e], &message), at(13));
    assert!(station.transmit().is_none());
    let everyone = router.encrypted(Address::EVERYONE, OTHER, [8, 0], PING);
    assert!(station.receive(&everyone, at(14)).is_none());

    let frame = router.encrypted(OWN, ROUTER, [0x88, 0x8e], &message);
    station.receive(&frame, at(15));
    assert!(station.transmit().is_some());
    let everyone = router.encrypted(Address::EVERYONE, OTHER, [8, 0], PING);
    assert!(station.receive(&everyone, at(16)).is_some());
}

#[test]
fn a_changed_announcement_is_discovered() {
    let mut router = Router::new(Some(RSN_SHA1));
    let mut station = joined(&router, &credentials("buongiorno"));
    station.receive(&router.first(), at(3));
    assert!(router.accept_second(&station.transmit().unwrap()));
    station.receive(&router.third(&RSN_SHA256), at(4));
    assert_eq!(station.state(), State::Failed(Failure::Tampered));
}

#[test]
fn strangers_cannot_write_into_the_link() {
    let mut router = Router::new(Some(RSN_SHA1));
    let mut station = joined(&router, &credentials("buongiorno"));
    // Prima delle chiavi nessun dato passa.
    assert!(station.receive(&plain([8, 0], PING), at(3)).is_none());
    assert!(station.send(&packet(OTHER, OWN, PING)).is_err());
    // Un primo messaggio falso, con un altro numero casuale, non impedisce quello vero.
    let real = std::mem::replace(&mut router.nonce, [1; 32]);
    station.receive(&router.first(), at(3));
    router.nonce = real;
    station.receive(&router.first(), at(3));
    station.transmit().unwrap();
    assert!(router.accept_second(&station.transmit().unwrap()));
    let mut forged = router.third(&RSN_SHA1);
    let last = forged.len() - 1;
    forged[last] ^= 1;
    station.receive(&forged, at(4));
    assert_eq!(station.state(), State::Securing);
    station.receive(&router.third(&RSN_SHA1), at(4));
    assert_eq!(station.state(), State::Connected);
    station.transmit().unwrap();

    // In chiaro, da un altro punto di accesso, diviso in parti, in gruppo, cifrato con la chiave
    // di gruppo ma diretto solo a questo computer.
    assert!(station.receive(&plain([8, 0], PING), at(5)).is_none());
    let good = router.encrypted(OWN, OTHER, [8, 0], PING);
    let changed = |at: usize, value: u8| {
        let mut bytes = good.clone();
        bytes[at] = value;
        bytes
    };
    for bad in [
        changed(15, 0xbb),
        changed(1, 0x46),
        changed(22, 1),
        changed(1, 0x43),
    ] {
        assert!(station.receive(&bad, at(6)).is_none());
    }
    let head = Router::head(0x4208, OWN, OTHER);
    let group = router.group;
    let to_one = seal(&group.1, group.0, 900, head, [8, 0], PING);
    assert!(station.receive(&to_one, at(6)).is_none());
    assert!(station.receive(&good, at(7)).is_some());

    // Anche nell'altra direzione: niente mittenti falsi e niente messaggi delle chiavi.
    assert_eq!(
        station.send(&packet(OTHER, ROUTER, PING)),
        Err(Refused::Packet)
    );
    let keys = [&ROUTER.0[..], &OWN.0, &[0x88, 0x8e], PING].concat();
    assert_eq!(station.send(&keys), Err(Refused::Packet));
    assert_eq!(
        station.send(&packet(OTHER, OWN, &[0; 1501])),
        Err(Refused::Packet)
    );
}

#[test]
fn nearby_networks_are_listed_once() {
    let router = Router::new(Some(RSN_SHA1));
    let mut scan = Scan::new();
    let mut hidden = router.beacon();
    hidden[38..42].fill(0);
    scan.receive(&hidden, HERE);
    scan.receive(&router.beacon(), HERE);
    scan.receive(
        &hidden,
        Reception {
            signal: -40,
            ..HERE
        },
    );
    let networks = scan.networks();
    let [network] = &networks[..] else {
        panic!("una rete sola: {networks:?}");
    };
    assert_eq!(network.ssid, Some(name()));
    assert_eq!((network.signal, network.channel), (-40, 11));
    assert_eq!(network.security, Security::Wpa2);

    // Chi annuncia reti senza fine non fa sparire quelle più vicine.
    let mut scan = Scan::new();
    scan.receive(&router.beacon(), HERE);
    for index in 0..1_000u16 {
        let mut fake = router.beacon();
        for start in [10, 16] {
            fake[start + 4..start + 6].copy_from_slice(&index.to_be_bytes());
            fake[start + 1] = 7;
        }
        scan.receive(
            &fake,
            Reception {
                signal: -80,
                ..HERE
            },
        );
    }
    let networks = scan.networks();
    assert_eq!(networks.len(), nova_wifi::MAX_NETWORKS);
    assert_eq!(networks[0].access_point, ROUTER);

    let probe = probe_request(OWN, Some(&name()));
    assert_eq!(probe[..2], [0x40, 0]);
    assert!(probe[24..].starts_with(b"\x00\x04Casa"));
    assert!(probe_request(OWN, None)[24..].starts_with(&[0, 0]));
}
