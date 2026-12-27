extern crate std;
use core::ptr::NonNull;
use std::vec;
use std::vec::Vec;

use nova_registers::Registers;

use super::*;

/// Memoria azzerata, allineata a una pagina. I bit che nei registri veri si azzerano scrivendo uno qui restano
/// come sono stati scritti.
fn memory(length: usize) -> Registers {
    #[repr(align(4096))]
    #[derive(Clone)]
    struct Page([u8; PAGE]);

    assert!(length.is_multiple_of(PAGE));
    let pages = vec![Page([0; PAGE]); length / PAGE].leak();
    assert!(pages.iter().all(|page| page.0[0] == 0));
    // SAFETY: la memoria non viene mai liberata e nessun altro la usa.
    unsafe { Registers::new(NonNull::from(pages).cast(), length) }
}

/// Come il controller simulato da QEMU: sei porte, indirizzi di 64 bit.
fn registers() -> Registers {
    let registers = memory(PAGE);
    registers.write(0x00, 1_u32 << 31 | 5);
    registers.write(0x0c, 0x3f_u32);
    registers
}

#[test]
fn incompatible_controllers_are_refused() {
    let registers = registers();
    assert!(Controller::new(registers).is_ok());
    let short = registers.part(0, 0x100).unwrap();
    assert_eq!(Controller::new(short).err(), Some(Error::Registers));
    for capabilities in [5, u32::MAX] {
        registers.write(0, capabilities);
        assert_eq!(Controller::new(registers).err(), Some(Error::Capabilities));
    }
}

#[test]
fn only_ports_with_registers_are_listed() {
    let registers = registers();
    let numbers = |registers| -> Vec<u8> {
        let controller = Controller::new(registers).unwrap();
        controller.ports().map(|(number, _)| number).collect()
    };
    assert_eq!(numbers(registers), [0, 1, 2, 3, 4, 5]);
    registers.write(0x0c, 1_u32 << 31 | 0b101);
    assert_eq!(numbers(registers), [0, 2]);
    assert_eq!(numbers(registers.part(0, 0x180).unwrap()), [0]);
}

#[test]
fn the_firmware_leaves_the_controller() {
    let registers = registers();
    let controller = Controller::new(registers).unwrap();
    // Senza questa funzione il registro non esiste.
    registers.write(0x28, 1_u32);
    controller.take();
    assert!(controller.is_released());
    assert_eq!(registers.read::<u32>(0x28), 1);
    registers.write(0x24, 1_u32);
    controller.take();
    assert_eq!(registers.read::<u32>(0x28), 0b11);
    assert!(!controller.is_released());
    registers.write(0x28, 0b10_u32);
    assert!(controller.is_released());
}

#[test]
fn a_port_reports_the_outcome_of_a_command() {
    let registers = registers();
    let controller = Controller::new(registers).unwrap();
    let (_, port) = controller.ports().nth(1).unwrap();
    let state = registers.part(0x180, 0x80).unwrap();
    // Collegamento attivo, disco pronto.
    state.write(0x28, 0x113_u32);
    state.write(0x24, 0x101_u32);
    state.write(0x20, 0x50_u32);
    assert!(port.is_linked() && !port.is_busy());
    assert_eq!(port.kind(), Kind::Disk);
    port.start();
    state.write(0x30, 0_u32);
    state.write(0x10, 0_u32);
    assert_eq!(state.read::<u32>(0x18), 1);
    // SAFETY: nessun dispositivo esegue il comando.
    unsafe { port.issue() };
    for (events, pending, status, errors, link, expected) in [
        (0, 1, 0x50, 0, 0x113, Outcome::Pending),
        (1, 0, 0x50, 0, 0x113, Outcome::Done),
        (1, 0, 0x51, 0, 0x113, Outcome::Failed),
        (0, 0, 0x80, 0, 0x113, Outcome::Failed),
        (1 << 30, 1, 0x41, 0, 0x113, Outcome::Failed),
        (1 << 27, 0, 0x50, 0, 0x113, Outcome::Failed),
        // Un altro dispositivo, o nessuno.
        (0, 1, 0x50, 1 << 26, 0x113, Outcome::Failed),
        (0, 0, 0x50, 0, 0, Outcome::Failed),
        (
            u32::MAX,
            u32::MAX,
            u32::MAX,
            u32::MAX,
            u32::MAX,
            Outcome::Failed,
        ),
    ] {
        for (register, value) in [
            (0x10, events),
            (0x38, pending),
            (0x20, status),
            (0x30, errors),
            (0x28, link),
        ] {
            state.write::<u32>(register, value);
        }
        assert_eq!(port.outcome(), expected, "{events:#x} {status:#x}");
    }
    state.write(0x28, 0x113_u32);
    for (errors, is_replaced) in [(0_u32, false), (1 << 1, false), (1 << 16, true)] {
        state.write(0x30, errors);
        assert_eq!(port.clear(), is_replaced);
    }
    state.write(0x24, 0xeb14_0101_u32);
    assert_eq!(port.kind(), Kind::Other);
}

#[test]
fn a_port_is_silent_only_when_nothing_is_in_progress() {
    let registers = registers();
    let (_, port) = Controller::new(registers).unwrap().ports().next().unwrap();
    let state = registers.part(0x100, 0x80).unwrap();
    port.receive(0x1000, 0x1400);
    port.start();
    assert_eq!(state.read::<u32>(0x18), 0x11);
    assert_eq!(state.read_u64(0x00), 0x1000);
    assert_eq!(state.read_u64(0x08), 0x1400);
    state.write(0x18, 0xc011_u32);
    port.stop();
    assert!(!port.is_stopped());
    state.write(0x18, 0x4010_u32);
    assert!(port.is_stopped() && !port.is_silent());
    port.stop_receiving();
    assert_eq!(state.read::<u32>(0x18), 0x4000);
    state.write(0x18, 0_u32);
    assert!(port.is_silent());
}

#[test]
fn commands_follow_the_format() {
    let memory = memory(PAGE);
    let slot = Slot::new(memory, 0x12_3456_7000);
    assert_eq!(slot.addresses(), [0x12_3456_7000, 0x12_3456_7400]);
    let write = Command::Transfer {
        is_write: true,
        sector: 0x0605_0403_0201,
        length: MAX_TRANSFER,
        address: 0x1_0000_2000,
    };
    slot.prepare(&write);
    assert_eq!(memory.read::<u32>(0), 1 << 16 | 1 << 6 | 5);
    assert_eq!(memory.read_u64(8), 0x12_3456_7500);
    let mut message = [0; 20];
    memory.read_bytes(0x500, &mut message);
    assert_eq!(
        message,
        [
            0x27, 0x80, 0x35, 0, 1, 2, 3, 0x40, 4, 5, 6, 0, 0x00, 0x08, 0, 0, 0, 0, 0, 0
        ]
    );
    assert_eq!(memory.read_u64(0x580), 0x1_0000_2000);
    assert_eq!(memory.read::<u32>(0x58c), 0xf_ffff);
    assert!(!slot.is_complete(&write));
    memory.write(4, MAX_TRANSFER);
    assert!(slot.is_complete(&write));

    slot.prepare(&Command::Flush);
    assert_eq!(memory.read::<u32>(0), 5);
    assert!(slot.is_complete(&Command::Flush));
    memory.read_bytes(0x500, &mut message);
    assert_eq!(message[..8], [0x27, 0x80, 0xea, 0, 0, 0, 0, 0]);

    memory.write(2048, u32::MAX);
    slot.prepare(&Command::Identify);
    assert_eq!(slot.identity(), [0; IDENTITY_BYTES]);
    assert_eq!(memory.read_u64(0x580), 0x12_3456_7800);
    assert_eq!(memory.read::<u32>(0x58c), 511);
}

#[test]
fn unsupported_disks_are_refused() {
    let read = |changes: &[(usize, u16)]| {
        let mut data = [0; IDENTITY_BYTES];
        let typical = [(0, 0x40), (10, 0x3130), (49, 0x300), (83, 0x7400), (101, 2)];
        for (word, value) in typical.iter().chain(changes) {
            data[2 * word..2 * word + 2].copy_from_slice(&value.to_le_bytes());
        }
        Identity::read(&data)
    };
    let disk = read(&[]).unwrap();
    assert_eq!(disk.sectors, 1 << 17);
    assert_eq!(read(&[]), Ok(disk));
    // Un altro numero di serie: un altro disco.
    assert_ne!(read(&[(10, 0x3131)]), Ok(disk));
    // Settori fisici più grandi di quelli logici.
    assert_eq!(read(&[(106, 0x6003)]), Ok(disk));
    assert_eq!(read(&[(106, 0x5000)]), Err(Error::Format));
    for change in [
        (0, 0x8580),
        (49, 0x200),
        (83, 0x4000),
        (83, 0xffff),
        (101, 0),
        (103, 2),
    ] {
        assert_eq!(read(&[change]), Err(Error::Disk), "{change:?}");
    }
}
