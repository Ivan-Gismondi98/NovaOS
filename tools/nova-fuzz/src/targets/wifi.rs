//! Messaggi radio, durante la ricerca delle reti e in ogni punto di un collegamento.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::time::Duration;

use nova_wifi::{Address, Credentials, Passphrase, Reception, Scan, Ssid, Station, probe_request};

use super::Target;

pub(super) const TARGETS: &[Target] = &[
    Target {
        name: "wifi-reti",
        seeds: || vec![announcement(true), announcement(false)],
        run: scan,
        is_fixed: false,
    },
    Target {
        name: "wifi-collegamento",
        seeds: conversations,
        run: join,
        is_fixed: false,
    },
];

const OWN: Address = Address([2, 0, 0, 0, 0, 1]);
const ROUTER: Address = Address([2, 0, 0, 0, 0, 2]);
const HERE: Reception = Reception {
    channel: 1,
    signal: -50,
};

fn head(control: u16, to: Address) -> Vec<u8> {
    let mut bytes = control.to_le_bytes().to_vec();
    bytes.extend([0, 0]);
    for address in [to, ROUTER, ROUTER] {
        bytes.extend(address.0);
    }
    bytes.extend([0, 0]);
    bytes
}

fn announcement(is_protected: bool) -> Vec<u8> {
    let mut bytes = head(0x0080, Address::EVERYONE);
    bytes.extend([0, 0, 0, 0, 0, 0, 0, 0, 100, 0, 1, 0]);
    bytes.extend(b"\x00\x04Casa\x03\x01\x06");
    if is_protected {
        bytes.extend([48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4]);
        bytes.extend([1, 0, 0, 15, 172, 2, 0, 0]);
    }
    bytes
}

fn scan(data: &[u8]) {
    let mut scan = Scan::new();
    scan.receive(data, HERE);
    for network in scan.networks() {
        // Il nome si mostra e si cerca.
        if let Some(ssid) = &network.ssid {
            assert!(!ssid.to_string().contains(char::is_control));
            let _ = probe_request(OWN, Some(ssid));
        }
        let ssid = network.ssid.clone().unwrap_or(Ssid::new(b"Casa").unwrap());
        for credentials in [Credentials::None, secret()] {
            let _ =
                Station::new(OWN).connect(&network, &ssid, &credentials, [1; 32], Duration::ZERO);
        }
    }
}

fn secret() -> Credentials {
    Credentials::Passphrase(Passphrase::from_bytes(&[5; 32]))
}

/// Messaggi in fila, ciascuno preceduto dalla lunghezza.
fn conversations() -> Vec<Vec<u8>> {
    let mut accepted = head(0x00b0, OWN);
    accepted.extend([0, 0, 2, 0, 0, 0]);
    let mut joined = head(0x0010, OWN);
    joined.extend([1, 0, 0, 0, 1, 0xc0]);
    let mut keys = head(0x0208, OWN);
    keys.extend([0xaa, 0xaa, 3, 0, 0, 0, 0x88, 0x8e, 2, 3, 0, 95, 2, 0, 0x8a]);
    keys.resize(keys.len() + 92, 0);
    let mut data = head(0x0208, OWN);
    data.extend(b"\xaa\xaa\x03\x00\x00\x00\x08\x00dati");
    [[&accepted, &joined, &keys], [&accepted, &joined, &data]]
        .into_iter()
        .map(|messages| {
            messages
                .into_iter()
                .flat_map(|message| {
                    let length = u8::try_from(message.len()).unwrap();
                    [&[length], &message[..]].concat()
                })
                .collect()
        })
        .collect()
}

fn join(data: &[u8]) {
    let Some((first, mut rest)) = data.split_first() else {
        return;
    };
    let is_protected = first & 1 == 0;
    let mut scan = Scan::new();
    scan.receive(&announcement(is_protected), HERE);
    let network = scan.networks().remove(0);
    let credentials = if is_protected {
        secret()
    } else {
        Credentials::None
    };
    let mut station = Station::new(OWN);
    let ssid = network.ssid.clone().unwrap();
    station
        .connect(&network, &ssid, &credentials, [1; 32], Duration::ZERO)
        .unwrap();
    let mut length = usize::from(*first);
    let mut time = Duration::ZERO;
    loop {
        let (message, next) = rest.split_at(length.min(rest.len()));
        time += Duration::from_millis(100);
        if let Some(packet) = station.receive(message, time) {
            // Senza conoscere le chiavi nessuno fa arrivare dati da una rete protetta.
            assert!(!is_protected);
            assert!((14..=1514).contains(&packet.len()));
        }
        station.tick(time);
        while station.transmit().is_some() {}
        let Some((next_length, next)) = next.split_first() else {
            break;
        };
        length = usize::from(*next_length);
        rest = next;
    }
}
