extern crate std;
use std::collections::BTreeMap;
use std::vec::Vec;

use super::*;

/// Funzione simulata: per ogni registro, contenuto e bit modificabili.
#[derive(Default)]
struct Machine {
    registers: BTreeMap<(u8, u8, u8, u16), (u32, u32)>,
    writes: usize,
}

impl Machine {
    fn set(&mut self, address: Address, offset: u16, value: u32, writable: u32) {
        let key = (address.bus, address.device, address.function, offset);
        self.registers.insert(key, (value, writable));
    }

    fn add_device(&mut self, address: Address) {
        self.set(address, 0x00, 0x1044_1af4, 0);
        self.set(address, 0x04, 0x0010_0003, 0x0000_07ff);
        self.set(address, 0x08, 0x00ff_0001, 0);
        for offset in (0x0c..0x40).step_by(4) {
            self.set(address, offset, 0, 0);
        }
    }
}

impl Configuration for Machine {
    fn read(&mut self, address: Address, offset: u16) -> u32 {
        assert!(offset.is_multiple_of(4) && offset < CONFIGURATION_SIZE);
        let key = (address.bus, address.device, address.function, offset);
        self.registers.get(&key).map_or(u32::MAX, |entry| entry.0)
    }

    fn write(&mut self, address: Address, offset: u16, value: u32) {
        self.writes += 1;
        let key = (address.bus, address.device, address.function, offset);
        if let Some((current, writable)) = self.registers.get_mut(&key) {
            *current = *current & !*writable | value & *writable;
        }
    }
}

const FIRST: Address = Address {
    bus: 0,
    device: 3,
    function: 0,
};

fn found(machine: &mut Machine) -> Vec<Function> {
    let mut all = Vec::new();
    scan(machine, 0, |_, function| all.push(function));
    all
}

#[test]
fn regions_are_measured_and_restored() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    // Memoria a 32 bit, porte di I/O, memoria a 64 bit oltre i 4 GiB, regione senza indirizzo.
    machine.set(FIRST, 0x10, 0xfe00_1000, 0xffff_f000);
    machine.set(FIRST, 0x14, 0x0000_c001, 0xffff_ff80);
    machine.set(FIRST, 0x18, 0x0000_400c, 0xffff_c000);
    machine.set(FIRST, 0x1c, 0x0000_0008, 0xffff_ffff);
    machine.set(FIRST, 0x20, 0, 0xffff_f000);
    let function = Function::read(&mut machine, FIRST).unwrap();
    assert_eq!((function.vendor, function.device), (0x1af4, 0x1044));
    assert_eq!(function.class, 0);
    let region = |start, length| Some(Region { start, length });
    assert_eq!(
        function.regions,
        [
            region(0xfe00_1000, 0x1000),
            None,
            region(0x8_0000_4000, 0x4000),
            None,
            None,
            None
        ]
    );
    assert_eq!(machine.read(FIRST, 0x10), 0xfe00_1000);
    assert_eq!(machine.read(FIRST, 0x1c), 8);
    assert_eq!(machine.read(FIRST, 0x04) & 0xffff, 3);
}

#[test]
fn inconsistent_regions_are_ignored() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    // Non allineata alla propria dimensione, con dimensione non potenza di due, a 64 bit nell'ultimo
    // posto.
    machine.set(FIRST, 0x10, 0xfe00_1000, 0xffff_0000);
    machine.registers.get_mut(&(0, 3, 0, 0x10)).unwrap().0 = 0xfe00_1000;
    machine.set(FIRST, 0x14, 0xfe00_0000, 0xf0ff_0000);
    machine.set(FIRST, 0x24, 0xfe00_0004, 0xffff_f000);
    let function = Function::read(&mut machine, FIRST).unwrap();
    assert_eq!(function.regions, [None; 6]);
}

#[test]
fn bridges_are_followed_only_forward() {
    let mut machine = Machine::default();
    let bridge = |bus, device| Address {
        bus,
        device,
        function: 0,
    };
    for (address, next) in [(bridge(0, 1), 5_u32), (bridge(5, 0), 0), (bridge(5, 1), 5)] {
        machine.add_device(address);
        machine.set(address, 0x0c, 0x0001_0000, 0);
        machine.set(address, 0x18, next << 8, 0);
    }
    machine.add_device(bridge(5, 2));
    // Non raggiungibile.
    machine.add_device(bridge(9, 0));
    let buses: Vec<_> = found(&mut machine)
        .iter()
        .map(|function| (function.address.bus, function.address.device))
        .collect();
    assert_eq!(buses, [(0, 1), (5, 0), (5, 1), (5, 2)]);
}

#[test]
fn other_functions_count_only_if_declared() {
    let mut machine = Machine::default();
    let second = Address {
        function: 2,
        ..FIRST
    };
    machine.add_device(FIRST);
    machine.add_device(second);
    assert_eq!(found(&mut machine).len(), 1);
    machine.set(FIRST, 0x0c, 1 << 23, 0);
    assert_eq!(found(&mut machine).len(), 2);
}

#[test]
fn capability_loops_end() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    machine.set(FIRST, 0x34, 0x40, 0);
    machine.set(FIRST, 0x40, 0x5009, 0);
    machine.set(FIRST, 0x50, 0x4005, 0);
    assert_eq!(find_capability(&mut machine, FIRST, 5), Some(0x50));
    assert_eq!(find_capability(&mut machine, FIRST, 0x11), None);
    machine.set(FIRST, 0x50, 0x1005, 0);
    assert_eq!(find_capability(&mut machine, FIRST, 0x11), None);
}

#[test]
fn interrupt_table_must_fit_its_region() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    machine.set(FIRST, 0x34, 0x40, 0);
    machine.set(FIRST, 0x14, 0xfe00_0000, 0xffff_f000);
    machine.set(FIRST, 0x40, 0x0003_0011, 0xc000_0000);
    machine.set(FIRST, 0x44, 0x0000_0801, 0);
    let function = Function::read(&mut machine, FIRST).unwrap();
    let Some(Interrupts::Table(table)) = function.interrupts else {
        panic!("{:?}", function.interrupts);
    };
    assert_eq!((table.count, table.region), (4, 1));
    assert_eq!((table.start, table.end()), (0xfe00_0800, 0xfe00_0840));
    table.set_enabled(&mut machine, FIRST, true);
    assert_eq!(machine.read(FIRST, 0x40), 0x8003_0011);
    table.set_enabled(&mut machine, FIRST, false);
    assert_eq!(machine.read(FIRST, 0x40), 0x0003_0011);

    for position in [0x0000_0fe1, 0x0000_0800, 0x0000_0807] {
        machine.set(FIRST, 0x44, position, 0);
        let function = Function::read(&mut machine, FIRST).unwrap();
        assert_eq!(function.interrupts, None, "{position:#x}");
    }
}

#[test]
fn a_single_interrupt_is_set_in_the_configuration() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    machine.set(FIRST, 0x34, 0x40, 0);
    // Il firmware lo ha lasciato attivo, con quattro interrupt.
    machine.set(FIRST, 0x40, 0x01a5_0005, 0x0071_0000);
    for offset in (0x44..0x58).step_by(4) {
        machine.set(FIRST, offset, 0xffff_ffff, u32::MAX);
    }
    let function = Function::read(&mut machine, FIRST).unwrap();
    let interrupts = function.interrupts.unwrap();
    let Interrupts::Single(single) = interrupts else {
        panic!("{interrupts:?}");
    };
    assert_eq!(interrupts.count(), 1);
    assert_eq!(machine.read(FIRST, 0x40), 0x01a4_0005);
    assert!(single.connect(&mut machine, FIRST, 0x1_fee0_0000, 0x31));
    let registers = [0x40, 0x44, 0x48, 0x4c, 0x50, 0x54].map(|offset| machine.read(FIRST, offset));
    assert_eq!(
        registers,
        [0x0185_0005, 0xfee0_0000, 1, 0xffff_0031, 0, 0xffff_ffff]
    );
    interrupts.disable(&mut machine, FIRST);
    assert_eq!(machine.read(FIRST, 0x40), 0x0184_0005);

    // Indirizzi di 32 bit, senza sospensione.
    machine.set(FIRST, 0x40, 0x0000_0005, 0x0071_0000);
    machine.set(FIRST, 0x4c, 0xffff_ffff, u32::MAX);
    let function = Function::read(&mut machine, FIRST).unwrap();
    let Some(Interrupts::Single(single)) = function.interrupts else {
        panic!("{:?}", function.interrupts);
    };
    assert!(!single.connect(&mut machine, FIRST, 0x1_fee0_0000, 0x31));
    assert!(single.connect(&mut machine, FIRST, 0xfee0_1000, 0x32));
    let registers = [0x40, 0x44, 0x48, 0x4c].map(|offset| machine.read(FIRST, offset));
    assert_eq!(registers, [0x0001_0005, 0xfee0_1000, 0x0032, 0xffff_ffff]);
}

#[test]
fn a_single_interrupt_must_fit_the_capabilities() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    machine.set(FIRST, 0x34, 0xf4, 0);
    machine.set(FIRST, 0xf4, 0x0080_0005, 0);
    let function = Function::read(&mut machine, FIRST).unwrap();
    assert_eq!(function.interrupts, None);
}

#[test]
fn the_table_is_preferred_to_a_single_interrupt() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    machine.set(FIRST, 0x34, 0x40, 0);
    machine.set(FIRST, 0x14, 0xfe00_0000, 0xffff_f000);
    machine.set(FIRST, 0x40, 0x0001_6005, 0x0001_0000);
    machine.set(FIRST, 0x60, 0x8003_0011, 0xc000_0000);
    machine.set(FIRST, 0x64, 0x0000_0801, 0);
    let function = Function::read(&mut machine, FIRST).unwrap();
    assert!(matches!(function.interrupts, Some(Interrupts::Table(_))));
    assert_eq!(machine.read(FIRST, 0x40), 0x6005);
    assert_eq!(machine.read(FIRST, 0x60), 0x0003_0011);
}

#[test]
fn reset_restores_the_configuration() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    machine.set(FIRST, 0x10, 0xfe00_1000, 0xffff_f000);
    machine.set(FIRST, 0x34, 0x40, 0);
    machine.set(FIRST, 0x40, 0x0010, 0);
    machine.set(FIRST, 0x44, 0, 0);
    assert!(SavedConfiguration::read(&mut machine, FIRST, &[]).is_none());
    machine.set(FIRST, 0x44, 1 << 28, 0);
    machine.set(FIRST, 0x48, 0x2810, 0xffff);
    let saved = SavedConfiguration::read(&mut machine, FIRST, &[]).unwrap();
    assert!(!saved.is_busy(&mut machine, FIRST));
    saved.start_reset(&mut machine, FIRST);
    assert_eq!(machine.read(FIRST, 0x48), 0xa810);
    saved.finish_reset(&mut machine);
    assert_eq!(machine.read(FIRST, 0x48), 0xa810);

    // Il dispositivo dimentica tutto e per un po' non risponde.
    machine.set(FIRST, 0x10, 0, 0xffff_f000);
    machine.set(FIRST, 0x48, 0, 0xffff);
    machine.set(FIRST, 0x00, u32::MAX, 0);
    assert!(!saved.restore(&mut machine, FIRST));
    machine.set(FIRST, 0x00, 0x1044_1af4, 0);
    assert!(saved.restore(&mut machine, FIRST));
    assert_eq!(machine.read(FIRST, 0x10), 0xfe00_1000);
    assert_eq!(machine.read(FIRST, 0x48), 0x2810);
    assert_eq!(machine.read(FIRST, 0x04) & 0xffff, 0);
}

#[test]
fn a_device_alone_on_its_bus_is_reset_by_the_bridge() {
    let device = Address {
        bus: 5,
        device: 0,
        function: 0,
    };
    let mut machine = Machine::default();
    machine.add_device(device);
    machine.set(device, 0x34, 0x40, 0);
    machine.set(device, 0x40, 0x0010, 0);
    // Non sa ripristinarsi da solo.
    machine.set(device, 0x44, 0, 0);
    machine.set(device, 0x48, 0x2810, 0xffff);
    let function = |address, kind| Function {
        address,
        vendor: 0,
        device: 0,
        class: 0,
        subclass: 0,
        kind,
        regions: [None; 6],
        interrupts: None,
    };
    let itself = function(device, Kind::Device);
    let bridge = function(FIRST, Kind::Bridge(5));
    let mut read = |all: &[Function]| SavedConfiguration::read(&mut machine, device, all);
    // Il collegamento manca, porta altrove, oppure porta anche a un'altra funzione.
    assert!(read(&[itself]).is_none());
    assert!(read(&[itself, function(FIRST, Kind::Bridge(4))]).is_none());
    let other = Address {
        function: 1,
        ..device
    };
    assert!(read(&[bridge, itself, function(other, Kind::Device)]).is_none());
    let saved = read(&[bridge, itself]).unwrap();

    machine.set(FIRST, 0x3c, 0x0013_010b, u32::MAX);
    saved.start_reset(&mut machine, device);
    assert_eq!(machine.read(FIRST, 0x3c), 0x0053_010b);
    saved.finish_reset(&mut machine);
    assert_eq!(machine.read(FIRST, 0x3c), 0x0013_010b);
    machine.set(device, 0x48, 0, 0xffff);
    assert!(saved.restore(&mut machine, device));
    assert_eq!(machine.read(device, 0x48), 0x2810);
}
