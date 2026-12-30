//! Messaggi radio, durante la ricerca delle reti e in ogni punto di un collegamento.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::sync::LazyLock;
use std::time::Duration;

use nova_wifi::{
    Address, Credentials, HighRates, Passphrase, Reception, Scan, Ssid, State, Station,
    probe_request,
};

use super::Target;

pub(super) const TARGETS: &[Target] = &[
    Target {
        name: "wifi-reti",
        seeds: || [Some(WPA2), None, Some(WPA3)].map(announcement).to_vec(),
        run: scan,
        is_fixed: false,
    },
    Target {
        name: "wifi-collegamento",
        seeds: conversations,
        run: join,
        is_fixed: false,
    },
    Target {
        name: "wifi-wpa3",
        seeds: wpa3_conversations,
        run: join_wpa3,
        is_fixed: false,
    },
    Target {
        name: "wifi-gruppi",
        seeds: groups,
        run: join_groups,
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

const WPA2: &[u8] = &[
    48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 2, 0, 0,
];
const WPA3: &[u8] = &[
    48, 26, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 8, 0xc0, 0, 0, 0, 0, 15,
    172, 6, 244, 1, 0x20,
];

/// Velocità di 802.11n e priorità.
const FAST: &[u8] = &[
    45, 26, 0x0c, 0, 0x17, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    221, 24, 0, 0x50, 0xf2, 2, 1, 1, 0, 0, 3, 0xa4, 0, 0, 0x27, 0xa4, 0, 0, 0x42, 0x43, 0x5e, 0,
    0x62, 0x32, 0x2f, 0,
];
const CARD: HighRates = HighRates {
    streams: 1,
    has_short_interval: true,
    aggregation: 3,
};

fn announcement(security: Option<&[u8]>) -> Vec<u8> {
    let mut bytes = head(0x0080, Address::EVERYONE);
    bytes.extend([0, 0, 0, 0, 0, 0, 0, 0, 100, 0, 1, 0]);
    bytes.extend(b"\x00\x04Casa\x03\x01\x06");
    bytes.extend(security.unwrap_or_default());
    bytes.extend(FAST);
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
            let _ = Station::new(OWN, Some(CARD)).connect(
                &network,
                &ssid,
                &credentials,
                [1; 32],
                Duration::ZERO,
            );
        }
    }
}

fn secret() -> Credentials {
    // Calcolarla richiede migliaia di passaggi.
    static SECRET: LazyLock<Passphrase> =
        LazyLock::new(|| Passphrase::new("buongiorno", &Ssid::new(b"Casa").unwrap()).unwrap());
    Credentials::Passphrase(SECRET.clone())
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
    in_line(&[&[&accepted, &joined, &keys], &[&accepted, &joined, &data]])
}

/// Con un punto della curva valido ma una password sconosciuta, e con la richiesta di un gettone.
fn wpa3_conversations() -> Vec<Vec<u8>> {
    let mut commitment = head(0x00b0, OWN);
    commitment.extend([3, 0, 1, 0, 126, 0, 19, 0]);
    commitment.extend([1; 32]);
    commitment.extend(GENERATOR);
    let mut confirmation = head(0x00b0, OWN);
    confirmation.extend([3, 0, 2, 0, 0, 0, 1, 0]);
    confirmation.extend([2; 32]);
    let mut token = head(0x00b0, OWN);
    token.extend([3, 0, 1, 0, 76, 0, 19, 0, 255, 5, 93, 1, 2, 3, 4]);
    in_line(&[
        &[&commitment, &confirmation],
        &[&token, &commitment, &confirmation],
    ])
}

/// Punto di partenza della curva P-256.
const GENERATOR: [u8; 64] = [
    0x6b, 0x17, 0xd1, 0xf2, 0xe1, 0x2c, 0x42, 0x47, 0xf8, 0xbc, 0xe6, 0xe5, 0x63, 0xa4, 0x40, 0xf2,
    0x77, 0x03, 0x7d, 0x81, 0x2d, 0xeb, 0x33, 0xa0, 0xf4, 0xa1, 0x39, 0x45, 0xd8, 0x98, 0xc2, 0x96,
    0x4f, 0xe3, 0x42, 0xe2, 0xfe, 0x1a, 0x7f, 0x9b, 0x8e, 0xe7, 0xeb, 0x4a, 0x7c, 0x0f, 0x9e, 0x16,
    0x2b, 0xce, 0x33, 0x57, 0x6b, 0x31, 0x5e, 0xce, 0xcb, 0xb6, 0x40, 0x68, 0x37, 0xbf, 0x51, 0xf5,
];

fn in_line(conversations: &[&[&Vec<u8>]]) -> Vec<Vec<u8>> {
    conversations
        .iter()
        .map(|messages| {
            messages
                .iter()
                .flat_map(|message| {
                    let length = u8::try_from(message.len()).unwrap();
                    [&[length], &message[..]].concat()
                })
                .collect()
        })
        .collect()
}

/// Gli accordi per i gruppi, poi messaggi in disordine, ripetuti e con più pacchetti, in una rete aperta: con la cifratura
/// ogni modifica si fermerebbe lì.
fn groups() -> Vec<Vec<u8>> {
    let mut proposal = head(0x00d0, OWN);
    proposal.extend([3, 0, 1, 0x03, 0x10, 0, 0, 0x40, 0x06]);
    let mut end = head(0x00d0, OWN);
    end.extend([3, 2, 0, 0x08, 1, 0]);
    let data = |number: u16, priority: u8| {
        let mut bytes = head(0x0288, OWN);
        bytes[22..].copy_from_slice(&(number << 4).to_le_bytes());
        bytes.extend([priority, 0]);
        bytes.extend(b"\xaa\xaa\x03\x00\x00\x00\x08\x00dati");
        bytes
    };
    let [first, second, third, far, joined] = [
        data(100, 0),
        data(101, 0),
        data(102, 0),
        data(300, 0),
        data(103, 0x80),
    ];
    in_line(&[
        &[&proposal, &second, &first, &third, &third, &end],
        &[&proposal, &third, &far, &first, &joined, &proposal, &end],
    ])
}

fn join_groups(data: &[u8]) {
    let Some((&first, rest)) = data.split_first() else {
        return;
    };
    let mut scan = Scan::new();
    scan.receive(&announcement(None), HERE);
    let network = scan.networks().remove(0);
    let mut station = Station::new(OWN, Some(CARD));
    let ssid = network.ssid.clone().unwrap();
    station
        .connect(&network, &ssid, &Credentials::None, [1; 32], Duration::ZERO)
        .unwrap();
    let mut accepted = head(0x00b0, OWN);
    accepted.extend([0, 0, 2, 0, 0, 0]);
    let mut joined = head(0x0010, OWN);
    joined.extend([1, 0, 0, 0, 1, 0xc0]);
    joined.extend(FAST);
    for message in [accepted, joined] {
        station.receive(&message, Duration::ZERO);
    }
    assert_eq!(station.state(), State::Connected);
    let messages = exchange(&mut station, first, rest, Duration::from_millis(10));
    // Ogni messaggio porta un pacchetto solo, e nessuno resta fermo.
    station.tick(Duration::from_secs(5));
    let rest = std::iter::from_fn(|| station.packet()).count();
    assert!(messages.packets + rest <= messages.count);
    station.tick(Duration::from_secs(6));
    assert!(station.packet().is_none());
}

fn join(data: &[u8]) {
    let is_protected = data.first().is_some_and(|first| first & 1 == 0);
    follow(data, is_protected.then_some(WPA2));
}

fn join_wpa3(data: &[u8]) {
    follow(data, Some(WPA3));
}

fn follow(data: &[u8], security: Option<&[u8]>) {
    let Some((first, rest)) = data.split_first() else {
        return;
    };
    let is_protected = security.is_some();
    let mut scan = Scan::new();
    scan.receive(&announcement(security), HERE);
    let network = scan.networks().remove(0);
    let credentials = if is_protected {
        secret()
    } else {
        Credentials::None
    };
    let mut station = Station::new(OWN, Some(CARD));
    let ssid = network.ssid.clone().unwrap();
    station
        .connect(&network, &ssid, &credentials, [1; 32], Duration::ZERO)
        .unwrap();
    let exchanged = exchange(&mut station, *first, rest, Duration::from_millis(100));
    // Senza conoscere le chiavi nessuno fa arrivare dati da una rete protetta.
    assert!(!is_protected || exchanged.packets == 0);
}

struct Exchanged {
    count: usize,
    packets: usize,
}

/// Fa arrivare i messaggi in fila, uno ogni `step`. Il primo è lungo `first`.
fn exchange(station: &mut Station, first: u8, mut rest: &[u8], step: Duration) -> Exchanged {
    let mut length = usize::from(first);
    let mut time = Duration::ZERO;
    let mut exchanged = Exchanged {
        count: 0,
        packets: 0,
    };
    loop {
        let (message, next) = rest.split_at(length.min(rest.len()));
        time += step;
        exchanged.count += 1;
        let mut packet = station.receive(message, time);
        station.tick(time);
        while let Some(ready) = packet {
            assert!((14..=1514).contains(&ready.len()));
            exchanged.packets += 1;
            packet = station.packet();
        }
        while station.transmit().is_some() {}
        let Some((next_length, next)) = next.split_first() else {
            break;
        };
        length = usize::from(*next_length);
        rest = next;
    }
    exchanged
}
