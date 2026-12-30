//! Ricerca e ritorno automatico alla rete, con punti di accesso senza cifratura: quella è provata in `router.rs`.
#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::collections::BTreeSet;
use std::time::Duration;

use nova_wifi::{
    Address, Choice, Credentials, Failure, Passphrase, Phase, Problem, Reception, Ssid, Wireless,
};

const OWN: Address = Address([0x02, 0, 0, 0, 0, 0x01]);
/// Indirizzo con cui cerca le reti.
const VISITOR: Address = Address([0x02, 0, 0, 0, 0, 0x02]);
const NEAR: u8 = 0xaa;
const FAR: u8 = 0xbb;
const STEP: Duration = Duration::from_millis(10);

/// Punto di accesso su un canale, che risponde solo a chi vi si trova.
struct Point {
    number: u8,
    channel: u8,
    signal: i8,
    name: &'static str,
    is_on: bool,
    /// Dice il proprio nome solo a chi la chiama.
    is_hidden: bool,
    /// Protezione annunciata. Vuota se la rete è aperta.
    security: &'static [u8],
    joined: u32,
}

impl Point {
    fn new(number: u8, channel: u8, signal: i8, name: &'static str) -> Self {
        Self {
            number,
            channel,
            signal,
            name,
            is_on: true,
            is_hidden: false,
            security: &[],
            joined: 0,
        }
    }

    fn address(&self) -> Address {
        Address([2, 0, 0, 0, 0, self.number])
    }

    fn management(&self, subtype: u8, to: Address, body: &[u8]) -> Vec<u8> {
        let mut bytes = vec![subtype << 4, 0, 0, 0];
        for address in [to, self.address(), self.address()] {
            bytes.extend(address.0);
        }
        bytes.extend([0; 2]);
        bytes.extend(body);
        bytes
    }

    fn announcement(&self, subtype: u8, to: Address) -> Vec<u8> {
        let name = if self.is_hidden && subtype == 8 {
            ""
        } else {
            self.name
        };
        let mut body = vec![0; 8];
        body.extend([100, 0, 1, 0]);
        body.extend([0, name.len() as u8]);
        body.extend(name.as_bytes());
        body.extend([3, 1, self.channel]);
        body.extend(self.security);
        self.management(subtype, to, &body)
    }

    fn answer(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        let is_for_us = bytes[4..10] == self.address().0;
        let from = Address(bytes[10..16].try_into().unwrap());
        match bytes[0] >> 4 {
            4 if self.is_hidden && !bytes.windows(4).any(|part| part == self.name.as_bytes()) => {
                None
            }
            4 => Some(self.announcement(5, from)),
            11 if is_for_us => Some(self.management(11, from, &[0, 0, 2, 0, 0, 0])),
            0 if is_for_us && bytes[0] == 0 => {
                self.joined += 1;
                Some(self.management(1, from, &[1, 0, 0, 0, 1, 0]))
            }
            _ => None,
        }
    }
}

fn choice(ssid: Ssid, credentials: Credentials) -> Choice {
    Choice {
        ssid,
        address: OWN,
        credentials,
        is_hidden: false,
        needs_wpa3: false,
    }
}

struct World {
    now: Duration,
    points: Vec<Point>,
    computer: Wireless,
    packets: Vec<Vec<u8>>,
    /// Indirizzi con cui il computer ha trasmesso.
    seen: BTreeSet<[u8; 6]>,
}

impl World {
    fn new(points: Vec<Point>) -> Self {
        Self {
            now: Duration::ZERO,
            points,
            computer: Wireless::new(VISITOR, &[1, 6, 11], None).unwrap(),
            packets: Vec::new(),
            seen: BTreeSet::new(),
        }
    }

    fn step(&mut self) {
        let before = self.now.as_millis() / 100;
        self.now += STEP;
        self.computer.tick(self.now, || Some([7; 32]));
        let mut arrived = Vec::new();
        while let Some(bytes) = self.computer.transmit() {
            let own = self.computer.address();
            // Un saluto alla rete appena lasciata non aspetta risposta: la scheda ha già l'altro indirizzo.
            if bytes[0] != 0xc0 {
                assert_eq!(bytes[10..16], own.0);
                self.seen.insert(own.0);
            }
            let channel = self.computer.channel();
            for point in &mut self.points {
                if point.is_on && point.channel == channel {
                    arrived.extend(point.answer(&bytes).map(|answer| (answer, point.signal)));
                }
            }
        }
        let channel = self.computer.channel();
        if self.now.as_millis() / 100 != before {
            for point in &self.points {
                if point.is_on && point.channel == channel {
                    let bytes = point.announcement(8, Address([0xff; 6]));
                    arrived.push((bytes, point.signal));
                }
            }
        }
        for (bytes, signal) in arrived {
            // La scheda sente solo i messaggi per il suo indirizzo, o per tutti.
            if bytes[4] & 1 == 0 && bytes[4..10] != self.computer.address().0 {
                continue;
            }
            let reception = Reception { channel, signal };
            let packet = self.computer.receive(&bytes, reception, self.now);
            self.packets.extend(packet);
        }
    }

    /// Fa passare il tempo finché la condizione è vera.
    #[track_caller]
    fn wait(&mut self, limit: Duration, condition: impl Fn(&Wireless) -> bool) {
        let end = self.now + limit;
        while !condition(&self.computer) {
            assert!(
                self.now < end,
                "{:?} {:?}",
                self.computer.phase(),
                self.computer.problem()
            );
            self.step();
        }
    }

    fn connect(&mut self, name: &str) {
        let name = Ssid::new(name.as_bytes()).unwrap();
        self.computer
            .connect(choice(name, Credentials::None), self.now);
    }
}

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn every_channel_is_searched() {
    let mut world = World::new(vec![
        Point::new(FAR, 1, -70, "Casa"),
        Point::new(NEAR, 11, -40, "Bar"),
    ]);
    assert_eq!(world.computer.next(world.now), None);
    world.computer.search(world.now);
    world.wait(SECOND, |computer| computer.searches() == (1, false));
    let names: Vec<_> = world
        .computer
        .networks()
        .iter()
        .map(|network| network.ssid.as_ref().unwrap().to_string())
        .collect();
    assert_eq!(names, ["Bar", "Casa"]);
    assert_eq!(world.computer.phase(), Phase::Idle);
    assert_eq!(world.computer.next(world.now), None);
}

#[test]
fn the_nearest_point_is_chosen_and_kept_while_searching() {
    let mut world = World::new(vec![
        Point::new(FAR, 1, -70, "Casa"),
        Point::new(NEAR, 6, -40, "Casa"),
    ]);
    world.connect("Casa");
    world.wait(SECOND, |computer| computer.phase() == Phase::Connected);
    assert_eq!(world.points[1].joined, 1);
    assert_eq!(world.computer.channel(), 6);
    // La ricerca torna sul canale della rete tra una visita e l'altra.
    world.computer.search(world.now);
    let mut away = 0;
    while world.computer.searches().1 {
        world.step();
        away += u32::from(world.computer.channel() != 6);
        assert_eq!(world.computer.phase(), Phase::Connected);
    }
    assert!((5..=15).contains(&away), "{away}");
    assert_eq!(world.computer.channel(), 6);
    assert_eq!(world.computer.networks().len(), 2);
    assert_eq!([0, 1].map(|index| world.points[index].joined), [0, 1]);
}

#[test]
fn a_lost_network_is_found_again() {
    let mut world = World::new(vec![Point::new(NEAR, 6, -40, "Casa")]);
    world.connect("Casa");
    world.wait(SECOND, |computer| computer.phase() == Phase::Connected);
    world.points[0].is_on = false;
    world.wait(11 * SECOND, |computer| computer.phase() == Phase::Waiting);
    let expected = Some(Problem::Link(Failure::Silence));
    assert_eq!(world.computer.problem(), expected);
    world.wait(5 * SECOND, |computer| {
        computer.problem() == Some(Problem::NotFound)
    });
    // Nel frattempo ha cambiato canale.
    world.points[0].channel = 11;
    world.points[0].is_on = true;
    world.wait(31 * SECOND, |computer| computer.phase() == Phase::Connected);
    assert_eq!(world.computer.problem(), None);
    assert_eq!(world.computer.channel(), 11);
}

#[test]
fn wrong_choices_end_with_a_reason() {
    let mut world = World::new(vec![Point::new(NEAR, 6, -40, "Casa")]);
    world.connect("Altra");
    assert_eq!(world.computer.phase(), Phase::Searching);
    world.wait(SECOND, |computer| computer.phase() == Phase::Idle);
    assert_eq!(world.computer.problem(), Some(Problem::NotFound));
    // Una rete aperta non riceve chi si aspetta quella protetta.
    let name = Ssid::new(b"Casa").unwrap();
    let passphrase = Passphrase::new("buongiorno", &name).unwrap();
    let credentials = Credentials::Passphrase(passphrase);
    world.computer.connect(choice(name, credentials), world.now);
    assert_eq!(world.computer.problem(), None);
    world.wait(SECOND, |computer| computer.phase() == Phase::Idle);
    assert_eq!(world.computer.problem(), Some(Problem::Security));
    assert_eq!(world.points[0].joined, 0);
    assert!(world.computer.target().is_none());
}

#[test]
fn a_hidden_network_is_joined_only_by_calling_it() {
    let mut point = Point::new(NEAR, 6, -40, "Casa");
    point.is_hidden = true;
    let mut world = World::new(vec![point]);
    world.connect("Casa");
    world.wait(SECOND, |computer| computer.phase() == Phase::Idle);
    assert_eq!(world.computer.problem(), Some(Problem::NotFound));
    assert_eq!(world.computer.networks()[0].ssid, None);

    let name = Ssid::new(b"Casa").unwrap();
    let hidden = Choice {
        is_hidden: true,
        ..choice(name, Credentials::None)
    };
    world.computer.connect(hidden, world.now);
    world.wait(SECOND, |computer| computer.phase() == Phase::Connected);
    world.points[0].is_on = false;
    world.wait(11 * SECOND, |computer| computer.phase() == Phase::Waiting);
    world.points[0].is_on = true;
    world.wait(31 * SECOND, |computer| computer.phase() == Phase::Connected);
}

const WPA2: &[u8] = &[
    48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 2, 0, 0,
];
const WPA3: &[u8] = &[
    48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 8, 0xc0, 0,
];

/// Con WPA2 un estraneo potrebbe poi cercare la password a tentativi.
#[test]
fn a_weaker_twin_is_never_joined() {
    for has_wpa3 in [false, true] {
        let mut twin = Point::new(NEAR, 1, -30, "Casa");
        twin.security = WPA2;
        let mut real = Point::new(FAR, 11, -70, "Casa");
        real.security = WPA3;
        real.is_on = has_wpa3;
        let mut world = World::new(vec![twin, real]);
        let name = Ssid::new(b"Casa").unwrap();
        let passphrase = Passphrase::new("buongiorno", &name).unwrap();
        let credentials = Credentials::Passphrase(passphrase);
        world.computer.connect(choice(name, credentials), world.now);
        while world.now < 20 * SECOND {
            world.step();
            // Neanche se quella vera smette di farsi sentire.
            world.points[1].is_on &= world.now < 5 * SECOND;
        }
        assert_eq!(world.points[0].joined == 0, has_wpa3);
    }
    // Lo si può sapere da un collegamento precedente.
    let mut twin = Point::new(NEAR, 1, -30, "Casa");
    twin.security = WPA2;
    let mut world = World::new(vec![twin]);
    let name = Ssid::new(b"Casa").unwrap();
    let passphrase = Passphrase::new("buongiorno", &name).unwrap();
    let known = Choice {
        needs_wpa3: true,
        ..choice(name, Credentials::Passphrase(passphrase))
    };
    world.computer.connect(known, world.now);
    world.wait(SECOND, |computer| computer.phase() == Phase::Idle);
    assert_eq!(world.computer.problem(), Some(Problem::Security));
}

#[test]
fn disconnecting_forgets_the_network() {
    let mut world = World::new(vec![Point::new(NEAR, 6, -40, "Casa")]);
    world.connect("Casa");
    world.wait(SECOND, |computer| computer.phase() == Phase::Connected);
    let packet = [&[0xff; 6][..], &OWN.0, &[8, 0], b"dati"].concat();
    world.computer.send(&packet).unwrap();
    world.computer.disconnect();
    for _ in 0..1000 {
        world.step();
        assert_eq!(world.computer.phase(), Phase::Idle);
    }
    assert!(world.computer.send(&packet).is_err());
    assert_eq!(world.points[0].joined, 1);
}

#[test]
fn a_restarted_radio_returns_to_the_network() {
    let mut world = World::new(vec![Point::new(NEAR, 6, -40, "Casa")]);
    world.connect("Casa");
    world.wait(SECOND, |computer| computer.phase() == Phase::Connected);
    assert_eq!(world.computer.signal(), Some(-40));
    world.computer.restart(world.now);
    assert_eq!(world.computer.phase(), Phase::Waiting);
    assert_eq!(world.computer.signal(), None);
    world.wait(SECOND, |computer| computer.phase() == Phase::Connected);
    assert_eq!(world.points[0].joined, 2);
}

#[test]
fn each_network_sees_another_address() {
    let mut world = World::new(vec![
        Point::new(NEAR, 6, -40, "Casa"),
        Point::new(FAR, 11, -70, "Bar"),
    ]);
    world.computer.search(world.now);
    // Durante una ricerca non cambia, altrimenti le risposte andrebbero perse.
    world.computer.set_visitor(OWN);
    world.wait(SECOND, |computer| !computer.searches().1);
    assert_eq!(world.seen, BTreeSet::from([VISITOR.0]));

    let addresses = [[2, 0, 0, 0, 0, 8], [2, 0, 0, 0, 0, 9]].map(Address);
    for (name, address) in ["Casa", "Bar"].into_iter().zip(addresses) {
        let ssid = Ssid::new(name.as_bytes()).unwrap();
        let network = Choice {
            address,
            ..choice(ssid, Credentials::None)
        };
        world.computer.connect(network, world.now);
        assert_eq!(world.computer.address(), VISITOR);
        world.wait(SECOND, |computer| computer.phase() == Phase::Connected);
        assert_eq!(world.computer.address(), address);
        // Collegato, cerca con l'indirizzo che la rete conosce già.
        world.seen.clear();
        world.computer.search(world.now);
        world.wait(5 * SECOND, |computer| !computer.searches().1);
        assert_eq!(world.seen, BTreeSet::from([address.0]));
        // Un pacchetto con l'indirizzo di un'altra rete non parte.
        for (own, is_sent) in [(address, true), (VISITOR, false)] {
            let packet = [&[0xff; 6][..], &own.0, &[8, 0], b"dati"].concat();
            assert_eq!(world.computer.send(&packet).is_ok(), is_sent);
        }
    }
    world.computer.disconnect();
    assert_eq!(world.computer.address(), VISITOR);
    world.computer.set_visitor(OWN);
    assert_eq!(world.computer.address(), OWN);
}

#[test]
fn chosen_addresses_are_local_and_of_one_card() {
    for byte in 0..=u8::MAX {
        let address = Address::local([byte, 1, 2, 3, 4, 5]);
        assert_eq!(address.0[0] & 3, 2);
        assert_eq!(address.0[0] & 0xfc, byte & 0xfc);
        assert_eq!(address.0[1..], [1, 2, 3, 4, 5]);
    }
}

#[test]
fn a_radio_without_channels_is_refused() {
    assert!(Wireless::new(OWN, &[], None).is_none());
}
