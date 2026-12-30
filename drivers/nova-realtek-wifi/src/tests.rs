use core::ptr::NonNull;
use core::time::Duration;
use std::boxed::Box;
use std::vec;
use std::vec::Vec;

use nova_registers::Registers;

use super::*;
use crate::frame::{Information, Rate, decode};
use crate::settings::Settings;
use crate::simulated::{Fault, Shared, Simulated};

const BASE: u32 = 0x1000_0000;
const OWN: [u8; 6] = [0x02, 0x11, 0x22, 0x33, 0x44, 0x55];
const ACCESS_POINT: [u8; 6] = [0x02, 0xaa, 0xbb, 0xcc, 0xdd, 0xee];
const NOW: Duration = Duration::from_secs(100);

const AUTHENTICATION: u8 = 0xb0;
const ASSOCIATION_RESPONSE: u8 = 0x10;
const BEACON: u8 = 0x80;
const DEAUTHENTICATION: u8 = 0xc0;
const PROBE: u8 = 0x40;
const DATA: u8 = 0x08;

/// Coda dei dati e della gestione, come le conta la scheda simulata.
const DATA_QUEUE: usize = 0;
const MANAGEMENT_QUEUE: usize = 1;

impl Bus for &mut Simulated {
    fn read8(&mut self, offset: u16) -> u8 {
        (**self).read8(offset)
    }
    fn read16(&mut self, offset: u16) -> u16 {
        (**self).read16(offset)
    }
    fn read32(&mut self, offset: u16) -> u32 {
        (**self).read32(offset)
    }
    fn write8(&mut self, offset: u16, value: u8) {
        (**self).write8(offset, value);
    }
    fn write16(&mut self, offset: u16, value: u16) {
        (**self).write16(offset, value);
    }
    fn write32(&mut self, offset: u16, value: u32) {
        (**self).write32(offset, value);
    }
    fn pause(&mut self, microseconds: u32) {
        (**self).pause(microseconds);
    }
}

/// Memoria azzerata, allineata a una pagina.
fn memory() -> Shared {
    #[repr(align(4096))]
    #[derive(Clone)]
    struct Page {
        _bytes: [u8; 4096],
    }
    assert!(MEMORY.is_multiple_of(4096));
    let pages = vec![Page { _bytes: [0; 4096] }; MEMORY / 4096].leak();
    Shared {
        start: pages.as_mut_ptr().cast(),
        address: BASE,
        length: MEMORY,
    }
}

/// La stessa memoria, com'è vista dal driver.
fn registers(memory: Shared) -> Registers {
    // SAFETY: la memoria non viene mai liberata e tutti la usano con letture e scritture volatili.
    unsafe { Registers::new(NonNull::new(memory.start).unwrap(), memory.length) }
}

/// Contenuto della memoria permanente di una scheda appena costruita.
fn factory(variant: u8) -> [u8; 512] {
    let mut map = [0xff; 512];
    map[0x10..0x64].fill(0x28);
    map[0xb9] = 0x25;
    map[0xc3] = 1;
    map[0xc6] = 0;
    map[0xc7] = 0;
    map[0xca] = variant;
    map[0xd0..0xd6].copy_from_slice(&OWN);
    map
}

/// Come la scheda conserva quel contenuto: solo i gruppi di otto byte modificati.
fn pack(map: &[u8; 512]) -> Vec<u8> {
    let mut packed = vec![];
    for (block, bytes) in (0_u8..).zip(map.chunks(8)) {
        let missing = (0..4)
            .filter(|word| bytes[word * 2..word * 2 + 2] == [0xff; 2])
            .fold(0, |missing, word| missing | 1 << word);
        if missing == 0xf {
            continue;
        }
        if block < 15 {
            packed.push(block << 4 | missing);
        } else {
            packed.extend([(block & 7) << 5 | 0xf, block >> 3 << 4 | missing]);
        }
        for word in (0..4).filter(|word| missing >> word & 1 == 0) {
            packed.extend(&bytes[word * 2..word * 2 + 2]);
        }
    }
    packed.resize(512, 0xff);
    packed
}

/// Programma inventato: tre parti, la prima più lunga di una consegna.
fn program() -> Vec<u8> {
    let parts: [(usize, u32); 3] = [(9000, 0x8020_0000), (5000, 0x8000_0000), (16, 0x8001_0000)];
    let mut file = vec![0; 64];
    file[..8].copy_from_slice(&[0x21, 0x88, 0, 0, 7, 0, 2, 1]);
    file[0x18] = 1 << 4;
    for ((length, address), offsets) in
        parts
            .into_iter()
            .zip([[0x24, 0x20], [0x30, 0x3c], [0x34, 0x38]])
    {
        file[offsets[0]..offsets[0] + 4].copy_from_slice(&(length as u32).to_le_bytes());
        file[offsets[1]..offsets[1] + 4].copy_from_slice(&address.to_le_bytes());
        file.extend((0..length + 8).map(|index| (index * 7 + length) as u8));
    }
    file
}

fn simulated(variant: u8) -> Simulated {
    Simulated::new(memory(), pack(&factory(variant)))
}

fn start(bus: &mut Simulated) -> Result<Card<&mut Simulated>, Failure> {
    let file = program();
    let firmware = Firmware::decode(&file).unwrap();
    let memory = registers(bus.shared);
    Card::start(bus, memory, BASE.into(), &firmware, NOW)
}

fn started(variant: u8) -> Card<&'static mut Simulated> {
    start(Box::leak(Box::new(simulated(variant)))).unwrap()
}

/// Messaggio radio tra questo computer e il punto di accesso.
fn message(kind: u8, is_ours: bool, body: &[u8]) -> Vec<u8> {
    let (to, from) = if is_ours {
        (ACCESS_POINT, OWN)
    } else {
        (OWN, ACCESS_POINT)
    };
    let mut frame = vec![kind, 0, 0, 0];
    frame.extend(to);
    frame.extend(from);
    frame.extend(ACCESS_POINT);
    frame.extend([0x50, 0x12]);
    frame.extend(body);
    frame
}

/// Come la scheda consegna un messaggio sentito con quella forza.
fn delivered(frame: &[u8], signal: i8) -> Vec<u8> {
    let mut data = vec![0; 24 + 32];
    data[..4].copy_from_slice(&((frame.len() as u32 + 4) | 4 << 16 | 1 << 26).to_le_bytes());
    data[24] = 1;
    data[25] = (i16::from(signal) + 110) as u8;
    data.extend(frame);
    data.extend([0; 4]);
    data
}

fn hear(card: &mut Card<&'static mut Simulated>, frame: &[u8], signal: i8, now: Duration) {
    let mut buffer = [0; MAX_RECEIVED];
    assert!(card.bus.deliver(&delivered(frame, signal)));
    let received = card.receive(&mut buffer, now).unwrap();
    assert_eq!(received, Some(Some((frame, signal))));
}

/// Velocità scelta per l'ultimo messaggio.
fn last_rate(card: &Card<&'static mut Simulated>) -> u8 {
    card.bus.sent.last().unwrap().description[16] & 0x7f
}

#[test]
fn a_card_starts_with_the_whole_program() {
    let mut bus = simulated(2);
    let card = start(&mut bus).unwrap();
    assert_eq!(card.address(), OWN);
    assert_eq!(card.channel(), 1);
    let file = program();
    for (start, length, address) in [
        (64, 9008, 0x20_0000),
        (9072, 5008, 0),
        (14080, 24, 0x1_0000),
    ] {
        for (index, byte) in file[start..start + length].iter().enumerate() {
            let address = address + index as u32;
            assert_eq!(bus.program.get(&address), Some(byte), "{address:#x}");
        }
    }
    assert_eq!(bus.program.len(), 9008 + 5008 + 24);
    // Riconosce solo i messaggi per il proprio indirizzo.
    let address: Vec<u8> = (0x610..0x616).map(|offset| bus.read8(offset)).collect();
    assert_eq!(address, OWN);
    assert!(bus.time < 2_000_000, "avvio in {} us", bus.time);
}

#[test]
fn a_card_answers_to_another_address() {
    let mut bus = simulated(2);
    let mut card = start(&mut bus).unwrap();
    let other = [2, 9, 8, 7, 6, 5];
    card.set_address(other);
    assert_eq!(card.address(), OWN);
    let address: Vec<u8> = (0x610..0x616).map(|offset| bus.read8(offset)).collect();
    assert_eq!(address, other);
}

#[test]
fn every_variant_reaches_every_channel() {
    for variant in [0, 2, 4, 6] {
        let mut card = started(variant);
        for channel in CHANNELS {
            assert!(card.tune(channel));
            assert_eq!(card.channel(), channel);
            // Il componente radio conosce il canale.
            assert_eq!(card.bus.read32(0x2800 + 0x18 * 4) & 0xff, channel.into());
        }
        assert!(!card.tune(14));
        assert!(!card.tune(0));
        assert_eq!(card.channel(), 140);
    }
}

#[test]
fn a_card_restarts() {
    let mut bus = simulated(0);
    let mut card = start(&mut bus).unwrap();
    card.stop().unwrap();
    // Anche se era rimasta accesa, come dopo un arresto improvviso del driver.
    start(&mut bus).unwrap();
    let mut silent = &mut bus;
    silence(&mut silent);
    start(&mut bus).unwrap();
}

#[test]
fn faults_are_explained() {
    for fault in [
        Fault::Absent,
        Fault::Power,
        Fault::Efuse,
        Fault::Checksum,
        Fault::Silent,
    ] {
        let mut bus = simulated(0);
        bus.fault = fault;
        let failure = start(&mut bus).unwrap_err();
        assert!(!failure.0.is_empty(), "{fault:?}");
        assert!(bus.time < 10_000_000, "{fault:?}: {} us", bus.time);
    }
}

#[test]
fn unreachable_memory_is_refused() {
    let memory = registers(memory());
    let file = program();
    let firmware = Firmware::decode(&file).unwrap();
    for address in [1 << 32, 0xffff_f000, 0x1000_0800] {
        let mut bus = simulated(0);
        assert!(Card::start(&mut bus, memory, address, &firmware, NOW).is_err());
        assert!(bus.log.is_empty());
    }
}

#[test]
fn altered_programs_are_refused() {
    let file = program();
    assert_eq!(Firmware::decode(&file).unwrap().version, [7, 2, 1]);
    for length in 0..file.len() {
        assert!(Firmware::decode(&file[..length]).is_none(), "{length}");
    }
    let mut longer = file.clone();
    longer.push(0);
    assert!(Firmware::decode(&longer).is_none());
    for offset in [0, 1, 0x24, 0x27, 0x30, 0x33, 0x34, 0x37, 0x18] {
        let mut altered = file.clone();
        altered[offset] ^= 0xf0;
        assert!(Firmware::decode(&altered).is_none(), "{offset:#x}");
    }
}

#[test]
fn factory_settings_are_read() {
    let mut map = factory(0x20 | 4);
    map[0x3a..0x40].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
    map[0x45] = 0x1e;
    let settings = Settings::decode(&map).unwrap();
    assert_eq!((settings.variant, settings.package), (4, 1));
    assert_eq!(settings.crystal, 0x25);
    assert!(settings.shares_antenna);
    // Questa variante usa la seconda uscita.
    assert_eq!(settings.power.old, [1, 2, 3, 4, 5, 6]);
    assert_eq!(settings.power.low_difference, -2);

    for (offset, value) in [(0xca, 1), (0xca, 0xff), (0xd0, 1)] {
        let mut altered = factory(0);
        altered[offset] = value;
        assert!(Settings::decode(&altered).is_err(), "{offset:#x}");
    }
    assert!(Settings::decode(&[0xff; 512]).is_err());
}

#[test]
fn any_permanent_memory_is_survived() {
    let mut random = Random(1);
    for _ in 0..60 {
        let mut bus = simulated(0);
        let is_random = random.next().is_multiple_of(2);
        for byte in &mut bus.efuse {
            if is_random || random.next().is_multiple_of(40) {
                *byte = random.next() as u8;
            }
        }
        // Può partire o rifiutarsi, ma non arrestarsi.
        if let Ok(mut card) = start(&mut bus) {
            for channel in CHANNELS {
                card.tune(channel);
            }
        }
    }
}

#[test]
fn messages_reach_the_air() {
    let mut card = started(0);
    card.tune(6);
    card.bus.sent.clear();
    let probe = message(PROBE, true, &[0, 0]);
    assert!(card.send(&probe, NOW).unwrap());
    let sent = card.bus.sent.last().unwrap();
    assert_eq!((sent.queue, &sent.data), (MANAGEMENT_QUEUE, &probe));
    assert_eq!(last_rate(&card), Rate::M1 as u8);

    card.tune(36);
    assert!(card.send(&probe, NOW).unwrap());
    assert_eq!(last_rate(&card), Rate::M6 as u8);

    // Ben oltre i posti di una coda.
    for index in 0..300_usize {
        let data = message(DATA, true, &vec![index as u8; index * 5]);
        assert!(card.has_room().unwrap());
        assert!(card.send(&data, NOW).unwrap());
        let sent = card.bus.sent.last().unwrap();
        assert_eq!((sent.queue, &sent.data), (DATA_QUEUE, &data));
        assert_eq!(usize::from(sent.description[0]), data.len() & 0xff);
    }
    let sent = card.bus.sent.len();
    assert!(!card.send(&[DATA; 23], NOW).unwrap());
    assert!(!card.send(&[DATA; MAX_FRAME + 1], NOW).unwrap());
    assert_eq!(card.bus.sent.len(), sent);
}

#[test]
fn a_connection_is_followed() {
    const ROLE: u16 = 0x102;
    let mut card = started(0);
    card.tune(11);
    let role = |card: &mut Card<&'static mut Simulated>| card.bus.read8(ROLE) & 3;
    let calibrations = |card: &Card<&'static mut Simulated>| {
        let sent = card.bus.sent.iter();
        sent.filter(|sent| sent.queue == 2 && sent.data[2] == 0x0e)
            .count()
    };
    let before = calibrations(&card);
    let authentication = message(AUTHENTICATION, true, &[0; 6]);
    assert!(card.send(&authentication, NOW).unwrap());
    assert!(card.send(&authentication, NOW).unwrap());
    assert_eq!(calibrations(&card), before + 1);
    let address: Vec<u8> = (0x618..0x61e)
        .map(|offset| card.bus.read8(offset))
        .collect();
    assert_eq!(address, ACCESS_POINT);
    assert_eq!(role(&mut card), 0);

    // Una risposta negativa o incompleta non basta.
    for body in [&[0, 0, 1, 0, 1, 0xc0][..], &[0, 0, 0, 0, 1]] {
        hear(
            &mut card,
            &message(ASSOCIATION_RESPONSE, false, body),
            -50,
            NOW,
        );
        assert_eq!(role(&mut card), 0);
    }
    let accepted = message(ASSOCIATION_RESPONSE, false, &[0, 0, 0, 0, 5, 0xc0]);
    hear(&mut card, &accepted, -50, NOW);
    assert_eq!(role(&mut card), 2);
    assert_eq!(card.bus.read16(0x6a8) & 0x7ff, 5);

    // La velocità segue il segnale, in entrambe le direzioni.
    for (signal, rate) in [
        (-50, Rate::M54),
        (-65, Rate::M36),
        (-90, Rate::M6),
        (-72, Rate::M24),
        (-40, Rate::M54),
    ] {
        for _ in 0..60 {
            hear(&mut card, &message(BEACON, false, &[0; 12]), signal, NOW);
        }
        assert!(card.send(&message(DATA, true, &[0; 8]), NOW).unwrap());
        assert_eq!(last_rate(&card), rate as u8, "{signal}");
    }

    // Un altro punto di accesso non può chiudere questo collegamento.
    let mut foreign = message(DEAUTHENTICATION, false, &[3, 0]);
    foreign[10] ^= 4;
    hear(&mut card, &foreign, -50, NOW);
    assert_eq!(role(&mut card), 2);
    hear(
        &mut card,
        &message(DEAUTHENTICATION, false, &[3, 0]),
        -50,
        NOW,
    );
    assert_eq!(role(&mut card), 0);
}

#[test]
fn radar_channels_wait_for_an_announcement() {
    let mut card = started(0);
    let probe = message(PROBE, true, &[0, 0]);
    card.tune(100);
    assert!(!card.send(&probe, NOW).unwrap());
    // Un messaggio qualunque non è un annuncio.
    hear(&mut card, &message(DATA, false, &[0; 8]), -60, NOW);
    assert!(!card.send(&probe, NOW).unwrap());
    hear(&mut card, &message(BEACON, false, &[0; 12]), -60, NOW);
    assert!(card.send(&probe, NOW).unwrap());
    // Vale per quel canale e per poco.
    card.tune(104);
    assert!(!card.send(&probe, NOW).unwrap());
    card.tune(100);
    let later = NOW + Duration::from_secs(29);
    assert!(card.send(&probe, later).unwrap());
    let later = NOW + Duration::from_secs(30);
    assert!(!card.send(&probe, later).unwrap());
    assert!(
        CHANNELS
            .iter()
            .filter(|channel| needs_announcement(**channel))
            .count()
            == 15
    );
}

#[test]
fn received_messages_are_never_trusted() {
    let mut random = Random(7);
    let mut card = started(0);
    let mut buffer = [0; MAX_RECEIVED];
    for round in 0..20_000 {
        let mut data = delivered(&message(BEACON, false, &[0; 40]), -60);
        for _ in 0..random.next() % 12 {
            let index = random.next() as usize % data.len();
            data[index] = random.next() as u8;
        }
        assert!(card.bus.deliver(&data));
        assert!(card.receive(&mut buffer, NOW).unwrap().is_some(), "{round}");
        assert_eq!(card.receive(&mut buffer, NOW).unwrap(), None);
    }
    // Danneggiato, o un avviso del programma della scheda.
    for (offset, bit) in [(1, 1 << 6), (11, 1 << 4)] {
        let mut data = delivered(&message(BEACON, false, &[0; 40]), -60);
        data[offset] |= bit;
        assert!(card.bus.deliver(&data));
        assert_eq!(card.receive(&mut buffer, NOW).unwrap(), Some(None));
    }
    for length in 0..24 {
        assert!(Information::decode(&[0xff; 24][..length.min(11)]).is_none());
        assert!(decode(&vec![0xff; length], 0).is_none());
    }
}

#[test]
fn impossible_positions_stop_the_card() {
    let mut buffer = [0; MAX_RECEIVED];
    let mut card = started(0);
    card.bus.disturb(0x3b4, 128 << 16);
    assert!(card.receive(&mut buffer, NOW).is_err());
    let mut card = started(0);
    card.bus.disturb(0x3a8, 64 << 16);
    assert!(card.has_room().is_err());
    // Una scheda tolta risponde sempre con tutti i bit a uno.
    let mut card = started(0);
    card.bus.fault = Fault::Absent;
    assert_eq!(card.acknowledge(), Interrupts::Lost);
    assert!(card.receive(&mut buffer, NOW).is_err());
    assert!(card.send(&message(PROBE, true, &[]), NOW).is_err());
}

#[test]
fn interrupts_are_cleared() {
    let mut card = started(0);
    assert_eq!(card.acknowledge(), Interrupts::None);
    card.bus.disturb(0xb4, 1);
    assert_eq!(card.acknowledge(), Interrupts::Some);
    assert_eq!(card.acknowledge(), Interrupts::None);
}

#[test]
fn noise_lowers_the_sensitivity() {
    let gain = |card: &mut Card<&'static mut Simulated>| card.bus.read32(0xc50) & 0x7f;
    let mut card = started(0);
    let mut now = NOW;
    let mut adapt = |card: &mut Card<&'static mut Simulated>, alarms: u32| {
        for _ in 0..30 {
            card.bus.disturb(0xa5c, 0);
            card.bus.disturb(0xf48, alarms);
            now = card.deadline();
            card.adapt(now);
        }
    };
    adapt(&mut card, 0);
    let quiet = gain(&mut card);
    adapt(&mut card, 60_000);
    assert!(gain(&mut card) > quiet);
    adapt(&mut card, 0);
    assert_eq!(gain(&mut card), quiet);
}

/// Numeri a caso, sempre gli stessi a ogni esecuzione.
struct Random(u32);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
}
