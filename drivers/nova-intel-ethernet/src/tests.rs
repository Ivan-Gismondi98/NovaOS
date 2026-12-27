extern crate std;
use core::ptr::NonNull;
use std::vec;

use super::*;

const BASE: u64 = 0x12_3456_7000;

/// Memoria azzerata, allineata a una pagina. I bit che nei registri veri cambiano da soli qui restano come
/// sono stati scritti.
fn memory(length: usize) -> Registers {
    #[repr(align(4096))]
    #[derive(Clone)]
    struct Page([u8; 4096]);

    assert!(length.is_multiple_of(4096));
    let pages = vec![Page([0; 4096]); length / 4096].leak();
    assert!(pages.iter().all(|page| page.0[0] == 0));
    // SAFETY: la memoria non viene mai liberata e nessun altro la usa.
    unsafe { Registers::new(NonNull::from(pages).cast(), length) }
}

fn card(model: Model) -> (Card, Registers) {
    let registers = memory(REGISTERS);
    (Card::new(registers, model).unwrap(), registers)
}

/// Ciò che la scheda scrive quando riceve un pacchetto.
fn deliver(queue: Registers, index: usize, data: &[u8], state: u32) {
    let entry = index * 16;
    let address = queue.read_u64(entry);
    assert_eq!(address, BASE + 4096 + (index * SLOT) as u64);
    queue.write_bytes((address - BASE) as usize, data);
    queue.write(entry + 12, data.len() as u32);
    queue.write(entry + 8, state);
}

#[test]
fn models_are_recognized() {
    assert_eq!(Model::of(0x10d3), Some(Model::I82574));
    assert_eq!(Model::of(0x10c9), Some(Model::I82576));
    assert_eq!(Model::of(0x100e), None);
    let short = memory(REGISTERS - 4096);
    assert!(Card::new(short, Model::I82574).is_none());
}

#[test]
fn the_address_must_be_valid() {
    let (card, registers) = card(Model::I82574);
    registers.write(0x5400, 0x0300_5452_u32);
    registers.write(0x5404, 0x0605_u32);
    assert_eq!(card.address(), None);
    registers.write(0x5404, 0x8000_0605_u32);
    assert_eq!(card.address(), Some([0x52, 0x54, 0, 3, 5, 6]));
}

#[test]
fn queues_are_where_each_model_expects_them() {
    for (model, [receive, transmit]) in [
        (Model::I82574, [0x2800, 0x3800]),
        (Model::I82576, [0xc000, 0xe000]),
    ] {
        let (card, registers) = card(model);
        card.start(BASE, BASE + 0x10_0000);
        assert!(card.is_started());
        for (queue, address) in [(receive, BASE), (transmit, BASE + 0x10_0000)] {
            assert_eq!(registers.read_u64(queue), address);
            assert_eq!(registers.read::<u32>(queue + 8), 1024);
        }
        card.offer(63);
        card.send(5);
        assert_eq!(registers.read::<u32>(receive + 0x18), 63);
        assert_eq!(registers.read::<u32>(transmit + 0x18), 5);
    }
}

#[test]
fn received_packets_keep_their_order() {
    const GOOD: u32 = 3;
    let queue = memory(QUEUE_LENGTH);
    let mut incoming = Incoming::new(queue, BASE);
    let mut target = [0; 1514];
    assert_eq!(
        (incoming.tail(), incoming.take(&mut target)),
        (COUNT - 1, None)
    );
    for number in 0..COUNT * 2 + 3 {
        let index = number % COUNT;
        let data = [number as u8; 61];
        deliver(queue, index, &data, GOOD);
        assert_eq!(incoming.take(&mut target), Some(61));
        assert_eq!(target[..61], data);
        assert_eq!(incoming.tail(), index);
        assert_eq!(incoming.take(&mut target), None, "già letto");
    }
}

#[test]
fn damaged_packets_are_dropped() {
    let queue = memory(QUEUE_LENGTH);
    let mut incoming = Incoming::new(queue, BASE);
    let mut target = [7; 100];
    // Incompleto, con errori, troppo lungo per chi lo riceve.
    for (index, (state, length)) in [(1, 60), (3 | 1 << 24, 60), (3 | 1 << 31, 60), (3, 101)]
        .into_iter()
        .enumerate()
    {
        deliver(queue, index, &vec![1; length], state);
        assert_eq!(incoming.take(&mut target), Some(0));
        assert_eq!(target, [7; 100]);
    }
    // Una lunghezza impossibile non esce dal posto del pacchetto.
    deliver(queue, 4, &[1; 60], 3);
    queue.write(4 * 16 + 12, u16::MAX);
    assert_eq!(incoming.take(&mut [0; 70_000]), Some(0));
}

#[test]
fn sent_packets_free_their_place_in_order() {
    for model in [Model::I82574, Model::I82576] {
        let (card, _) = card(model);
        let queue = memory(QUEUE_LENGTH);
        let mut outgoing = card.outgoing(queue, BASE);
        for index in 0..COUNT - 1 {
            assert!(outgoing.has_room());
            assert_eq!(outgoing.push(&[index as u8; 77]), index + 1);
        }
        assert!(!outgoing.has_room());
        let command: u32 = queue.read(8);
        assert_eq!(command & 0xffff, 77);
        assert_eq!(command >> 29 & 1 != 0, model == Model::I82576);
        assert_eq!(queue.read::<u8>(4096 + SLOT), 1);

        // Il secondo è partito, ma il primo no.
        queue.write(16 + 12, 1_u32);
        assert!(!outgoing.has_room());
        queue.write(12, 1_u32);
        assert!(outgoing.has_room());
        assert_eq!(outgoing.push(&[1; 60]), 0);
        assert_eq!(outgoing.push(&[1; 60]), 1);
        assert!(!outgoing.has_room());
    }
}
