extern crate std;
use core::ptr::NonNull;
use std::vec;

use super::*;

const BASE: u64 = 0x12_3456_7000;
const OWNED: u32 = 1 << 31;
const LAST: u32 = 1 << 30;
const GOOD: u32 = 1 << 29 | 1 << 28;

/// Memoria azzerata, allineata a una pagina. I bit che nei registri veri cambiano da soli qui restano come sono stati
/// scritti.
fn memory(length: usize) -> Registers {
    #[repr(align(4096))]
    #[derive(Clone)]
    struct Page {
        _bytes: [u8; 4096],
    }
    assert!(length.is_multiple_of(4096));
    let pages = vec![Page { _bytes: [0; 4096] }; length / 4096].leak();
    // SAFETY: la memoria non viene mai liberata e nessun altro la usa.
    unsafe { Registers::new(NonNull::from(pages).cast(), length) }
}

fn card(device: u16, version: u32) -> (Card, Registers) {
    let registers = memory(4096);
    registers.write(TRANSMIT, version << 20);
    (Card::new(registers, device, 0x20).unwrap(), registers)
}

#[test]
fn versions_are_recognized() {
    for (device, version, family) in [
        (0x8139, 0x748, Family::Fast),
        (0x8169, 0x040, Family::Old),
        (0x8167, 0x180, Family::Old),
        (0x8136, 0x348, Family::Express),
        (0x8168, 0x380, Family::Express),
        (0x8168, 0x3c2, Family::Express),
        (0x8168, 0x2c8, Family::Express),
        (0x8168, 0x480, Family::Express),
        (0x8168, 0x4c0, Family::New),
        (0x8168, 0x509, Family::New),
        (0x8168, 0x541, Family::New),
        (0x8168, 0x5c8, Family::New),
    ] {
        assert_eq!(card(device, version).0.family, family, "{version:#x}");
    }
    // Le prime 8139 hanno code diverse.
    assert!(Card::new(memory(4096), 0x8139, 0x10).is_none());
    assert!(Card::new(memory(4096), 0x8125, 0x05).is_none());
}

#[test]
fn each_version_gets_its_settings() {
    for (version, sending, receiving) in [
        (0x380, 0x0300_0700_u32, 0xe70e_u32),
        (0x3c0, 0x0300_0700, 0xc70e),
        (0x2c1, 0x0300_0700, 0x870e),
        (0x480, 0x0300_0780, 0xc70e),
        (0x541, 0x0300_0780, 0xcf0e),
    ] {
        let (card, registers) = card(0x8168, version);
        registers.write(0xf0, 1_u32 << 19 | 1);
        card.start(BASE, BASE + 0x10_0000);
        assert_eq!(registers.read::<u32>(TRANSMIT), sending);
        assert_eq!(registers.read::<u32>(RECEIVE), receiving);
        let is_open = registers.read::<u32>(0xf0) == 1;
        assert_eq!(is_open, card.family == Family::New);
        assert_eq!(registers.read_u64(0x20), BASE + 0x10_0000);
        assert_eq!(registers.read_u64(0xe4), BASE);
        assert_eq!(registers.read::<u8>(COMMAND), 0x0c);
    }
}

#[test]
fn received_packets_keep_their_order() {
    let queue = memory(QUEUE_LENGTH);
    let mut incoming = Incoming::new(queue, BASE);
    let mut target = [0; 1514];
    assert_eq!(incoming.take(&mut target), None);
    for number in 0..COUNT * 2 + 3 {
        let index = number % COUNT;
        let offered: u32 = queue.read(index * 16);
        assert_eq!(offered & !LAST, OWNED | SLOT as u32);
        assert_eq!(offered & LAST != 0, index == COUNT - 1);
        let address = queue.read_u64(index * 16 + 8);
        assert_eq!(address, BASE + (4096 + index * SLOT) as u64);
        queue.write_bytes(4096 + index * SLOT, &[number as u8; 65]);
        queue.write(index * 16, GOOD | 65);
        // Senza il codice di controllo.
        assert_eq!(incoming.take(&mut target), Some(61));
        assert_eq!(target[..61], [number as u8; 61]);
        assert_eq!(incoming.take(&mut target), None, "già letto");
    }
}

#[test]
fn damaged_packets_are_dropped() {
    let queue = memory(QUEUE_LENGTH);
    let mut incoming = Incoming::new(queue, BASE);
    let mut target = [7; 100];
    // Solo l'inizio, con errori, troppo lungo, più corto del codice di controllo, lunghezza impossibile.
    let states = [
        1 << 29 | 64,
        GOOD | 1 << 21 | 64,
        GOOD | 1 << 20 | 64,
        GOOD | 105,
        GOOD | 3,
        GOOD | 0x1fff,
    ];
    for (index, state) in states.into_iter().enumerate() {
        queue.write::<u32>(index * 16, state);
        assert_eq!(incoming.take(&mut target), Some(0));
        assert_eq!(target, [7; 100]);
    }
}

#[test]
fn sent_packets_free_their_place_in_order() {
    let queue = memory(QUEUE_LENGTH);
    let mut outgoing = Outgoing::new(queue, BASE);
    for index in 0..COUNT {
        assert!(outgoing.has_room());
        outgoing.push(&[index as u8; 77]);
        let state: u32 = queue.read(index * 16);
        assert_eq!(state & !LAST, OWNED | GOOD | 77);
        assert_eq!(state & LAST != 0, index == COUNT - 1);
    }
    assert!(!outgoing.has_room());
    // Il secondo è partito, ma il primo no.
    queue.write(16, 0_u32);
    assert!(!outgoing.has_room());
    queue.write(0, 0_u32);
    assert!(outgoing.has_room());
    // Un pacchetto corto si allunga, senza i resti di quello precedente.
    outgoing.push(&[9; 42]);
    assert_eq!(queue.read::<u32>(0) & 0x1fff, 60);
    let mut sent = [0; 61];
    queue.read_bytes(4096, &mut sent);
    assert_eq!((sent[41], sent[42], sent[59], sent[60]), (9, 0, 0, 0));
}

#[test]
fn the_cable_is_watched() {
    let (fast, registers) = card(0x8139, 0);
    assert!(fast.is_connected());
    registers.write(0x58, 4_u8);
    assert!(!fast.is_connected());
    let (gigabit, registers) = card(0x8168, 0x3c0);
    assert!(!gigabit.is_connected());
    registers.write(0x6c, 2_u8);
    assert!(gigabit.is_connected());
    registers.write(CAUSES, LINK_CHANGED);
    assert!(gigabit.acknowledge());
}
