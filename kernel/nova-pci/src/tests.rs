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
    let ports = PortRange {
        start: 0xc000,
        length: 0x80,
    };
    assert_eq!(function.ports, [None, Some(ports), None, None, None, None]);
    assert_eq!(machine.read(FIRST, 0x10), 0xfe00_1000);
    assert_eq!(machine.read(FIRST, 0x14), 0xc001);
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
fn ports_of_the_board_never_belong_to_a_device() {
    let measured = PortRange::measured;
    let range = |start, length| Some(PortRange { start, length });
    assert_eq!(measured(0xc041, 0xffff_ffe1), range(0xc040, 32));
    // La parte alta della dimensione può mancare.
    assert_eq!(measured(0xc041, 0x0000_ffe1), range(0xc040, 32));
    assert_eq!(measured(0xff01, 0xffff_ff01), range(0xff00, 256));
    for (value, size) in [
        // Senza indirizzo, tra i componenti della scheda madre, sopra la configurazione PCI.
        (0x1, 0xffff_ffe1),
        (0x61, 0xffff_ffe1),
        (0x3e1, 0xffff_ffe1),
        (0xcf9, 0xffff_fff9),
        (0xc01, 0xffff_ff01),
        // Troppo lunga, non allineata, oltre le porte esistenti, senza dimensione.
        (0xc001, 0xffff_f001),
        (0xc011, 0xffff_ffe1),
        (0x1_c001, 0xffff_ffe1),
        (0xc001, 0x1),
    ] {
        assert_eq!(measured(value, size), None, "{value:#x} {size:#x}");
    }

    let ports = PortRange {
        start: 0xc040,
        length: 32,
    };
    assert_eq!(ports.port(0, 2), Some(0xc040));
    assert_eq!(ports.port(28, 4), Some(0xc05c));
    for (offset, width) in [
        (32, 1),
        (31, 2),
        (30, 4),
        (1, 2),
        (2, 4),
        (0, 3),
        (0, 0),
        (u16::MAX, 1),
    ] {
        assert_eq!(ports.port(offset, width), None, "{offset} {width}");
    }
    let other = |start| PortRange { start, length: 32 };
    assert!(ports.overlaps(&other(0xc040)) && !ports.overlaps(&other(0xc060)));
}

#[test]
fn silences_the_firmware_of_an_old_usb_controller() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    // I segnali già inviati si azzerano scrivendoli; la macchina simulata li mostra invece come sono stati scritti.
    machine.set(FIRST, 0xc0, 0x1234_00bf, 0xffff_ffff);
    exclude_old_usb_firmware(&mut machine, FIRST);
    assert_eq!(machine.read(FIRST, 0xc0), 0x1234_8f00);
}

#[test]
fn takes_a_usb_controller_from_the_firmware() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    let capabilities = |position: u32| position << 8 | 0x16;
    // Assente, fuori posto, oppure in un elenco che si richiude su sé stesso.
    machine.set(FIRST, 0x60, 0x0001_6002, 0);
    for position in [0, 0x10, 0x61, 0x60] {
        let found = FirmwareLock::find(&mut machine, FIRST, capabilities(position));
        assert_eq!(found, None);
    }
    machine.set(FIRST, 0x60, 0x0000_6802, 0);
    machine.set(FIRST, 0x68, 0x0001_0001, 0x0101_0000);
    machine.set(FIRST, 0x6c, 0xe000_201f, 0x1fff_ffff);
    let lock = FirmwareLock::find(&mut machine, FIRST, capabilities(0x60)).unwrap();
    lock.request(&mut machine, FIRST);
    assert_eq!(machine.read(FIRST, 0x68), 0x0101_0001);
    assert!(!lock.is_free(&mut machine, FIRST));
    // Il firmware non risponde.
    lock.exclude_firmware(&mut machine, FIRST);
    assert!(lock.is_free(&mut machine, FIRST));
    assert_eq!(machine.read(FIRST, 0x68), 0x0100_0001);
    assert_eq!(machine.read(FIRST, 0x6c) & 0x1fff_ffff, 0);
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
        ports: [None; 6],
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

/// Collegamento verso il bus 5, con le aree indicate nei suoi registri.
fn bridge_to_five(machine: &mut Machine, windows: [u32; 4]) {
    machine.add_device(FIRST);
    machine.set(FIRST, 0x0c, 0x0001_0000, 0);
    machine.set(FIRST, 0x18, 5 << 8, 0);
    for (offset, value) in [0x20, 0x24, 0x28, 0x2c].into_iter().zip(windows) {
        machine.set(FIRST, offset, value, 0);
    }
}

const BEYOND: Address = Address {
    bus: 5,
    device: 0,
    function: 0,
};

#[test]
fn a_new_device_receives_addresses_inside_the_bridge() {
    let mut machine = Machine::default();
    // Da 0xfe00_0000 a 0xfe1f_ffff, e da 0x8_0000_0000 a 0x8_000f_ffff.
    bridge_to_five(&mut machine, [0xfe10_fe00, 0x0001_0001, 8, 8]);
    machine.add_device(BEYOND);
    machine.set(BEYOND, 0x10, 0, 0xffff_ff00);
    machine.set(BEYOND, 0x14, 0, 0xfff0_0000);
    // A 64 bit: la prima si può leggere in anticipo, la seconda no.
    machine.set(BEYOND, 0x18, 0xc, 0xffff_c000);
    machine.set(BEYOND, 0x1c, 0, u32::MAX);
    machine.set(BEYOND, 0x20, 0x4, 0xffff_8000);
    machine.set(BEYOND, 0x24, 0, u32::MAX);
    let windows = Windows::read(&mut machine, FIRST);
    windows.place(&mut machine, [BEYOND].into_iter()).unwrap();
    let function = Function::read(&mut machine, BEYOND).unwrap();
    let region = |start, length| Some(Region { start, length });
    assert_eq!(
        function.regions,
        [
            region(0xfe10_8000, 0x100),
            region(0xfe00_0000, 0x10_0000),
            region(0x8_0000_0000, 0x4000),
            None,
            region(0xfe10_0000, 0x8000),
            None
        ]
    );

    // Una seconda funzione con una regione troppo grande.
    let second = Address {
        function: 1,
        ..BEYOND
    };
    machine.add_device(second);
    machine.set(second, 0x10, 0, 0xffe0_0000);
    let functions = [BEYOND, second].into_iter();
    assert_eq!(windows.place(&mut machine, functions), Err(NoRoom));
}

#[test]
fn closed_or_impossible_windows_have_no_room() {
    for windows in [
        // Mai impostate, chiuse, oltre la fine degli indirizzi.
        [0, 0, 0, 0],
        [0x0000_fff0, 0x0001_fff1, 0, 0],
        [0x0000_fff0, 0xfff1_0001, 1, u32::MAX],
        [u32::MAX; 4],
    ] {
        let mut machine = Machine::default();
        bridge_to_five(&mut machine, windows);
        machine.add_device(BEYOND);
        machine.set(BEYOND, 0x10, 0x8, 0xffff_f000);
        let read = Windows::read(&mut machine, FIRST);
        let result = read.place(&mut machine, [BEYOND].into_iter());
        assert_eq!(result, Err(NoRoom), "{windows:x?}");
    }
}

/// Aggiunge a un collegamento la funzionalità PCI Express di un alloggiamento.
fn add_slot(machine: &mut Machine, abilities: u32) {
    machine.set(FIRST, 0x34, 0x40, 0);
    // Porta principale con un alloggiamento, che avvisa con l'interrupt 3.
    machine.set(FIRST, 0x40, 0x0742_0010, 0);
    machine.set(FIRST, 0x44, 1, 0);
    machine.set(FIRST, 0x48, 0x2020, 0xffff);
    machine.set(FIRST, 0x4c, 1 << 20, 0);
    machine.set(FIRST, 0x50, 0, 0);
    machine.set(FIRST, 0x54, abilities, 0);
    machine.set(FIRST, 0x58, 0, 0xffff);
}

#[test]
fn slots_are_recognized_and_controlled() {
    let mut machine = Machine::default();
    bridge_to_five(&mut machine, [0; 4]);
    let bridge = Function::read(&mut machine, FIRST).unwrap();
    assert!(Slot::read(&mut machine, &bridge).is_none());
    add_slot(&mut machine, 0);
    assert!(Slot::read(&mut machine, &bridge).is_none());
    add_slot(&mut machine, 0x43);
    let slot = Slot::read(&mut machine, &bridge).unwrap();
    assert_eq!((slot.bridge, slot.bus, slot.interrupt), (FIRST, 5, 3));

    slot.listen(&mut machine);
    assert_eq!(machine.read(FIRST, 0x58), 0x0029);
    for (power, control) in [
        (Power::Off, 0x0729),
        (Power::Leaving, 0x0229),
        (Power::On, 0x0129),
    ] {
        slot.set_power(&mut machine, power);
        assert_eq!(machine.read(FIRST, 0x58), control);
    }
    // Senza interruttore cambia solo la spia.
    add_slot(&mut machine, 0x41);
    let other = Slot::read(&mut machine, &bridge).unwrap();
    other.set_power(&mut machine, Power::Off);
    assert_eq!(machine.read(FIRST, 0x58), 0x0300);

    assert!(!slot.is_ready(&mut machine));
    machine.set(FIRST, 0x58, 0x0010_0029, u32::MAX);
    assert!(slot.is_ready(&mut machine));
    // Il bit si azzera scrivendo uno, e il controllo non cambia.
    assert_eq!(machine.read(FIRST, 0x58), 0x0010_0029);
    assert!(!slot.is_linked(&mut machine));
    machine.set(FIRST, 0x50, 1 << 29, 0);
    assert!(slot.is_linked(&mut machine));
}

#[test]
fn slot_news_are_read_once() {
    let mut machine = Machine::default();
    bridge_to_five(&mut machine, [0; 4]);
    add_slot(&mut machine, 0x43);
    let bridge = Function::read(&mut machine, FIRST).unwrap();
    let slot = Slot::read(&mut machine, &bridge).unwrap();
    // Pulsante, presenza cambiata, comando concluso, dispositivo presente.
    machine.set(FIRST, 0x58, 0x0059_0029, !0x0040_0000);
    let status = Status {
        is_button_pressed: true,
        has_changed: true,
        is_present: true,
    };
    assert_eq!(slot.take_status(&mut machine), status);
    // Azzera solo ciò che ha letto: la conferma del comando resta.
    assert_eq!(machine.read(FIRST, 0x58), 0x0049_0029);
    machine.registers.clear();
    let status = Status {
        is_button_pressed: false,
        has_changed: true,
        is_present: false,
    };
    assert_eq!(slot.take_status(&mut machine), status);
}

/// Un dispositivo arriva dopo che una novità è stata letta, e prima che venga azzerata.
struct Late(Machine);

impl Configuration for Late {
    fn read(&mut self, address: Address, offset: u16) -> u32 {
        self.0.read(address, offset)
    }

    fn write(&mut self, address: Address, offset: u16, value: u32) {
        self.0.set(FIRST, 0x58, 0x0048_0029, 0x0008_0000);
        self.0.write(address, offset, 0);
        assert_eq!((address, offset, value), (FIRST, 0x58, 0x0008_0029));
    }
}

#[test]
fn devices_arriving_while_news_are_read_are_not_lost() {
    let mut machine = Machine::default();
    bridge_to_five(&mut machine, [0; 4]);
    add_slot(&mut machine, 0x43);
    let bridge = Function::read(&mut machine, FIRST).unwrap();
    let slot = Slot::read(&mut machine, &bridge).unwrap();
    machine.set(FIRST, 0x58, 0x0008_0029, 0);
    let status = slot.take_status(&mut Late(machine));
    assert!(status.has_changed && status.is_present);
}

#[test]
fn messages_have_the_length_of_the_bridge() {
    let mut machine = Machine::default();
    bridge_to_five(&mut machine, [0; 4]);
    add_slot(&mut machine, 0x43);
    let bridge = Function::read(&mut machine, FIRST).unwrap();
    let slot = Slot::read(&mut machine, &bridge).unwrap();
    machine.add_device(BEYOND);
    assert!(!slot.match_messages(&mut machine, BEYOND));
    machine.set(BEYOND, 0x34, 0x80, 0);
    machine.set(BEYOND, 0x80, 0x0010, 0);
    machine.set(BEYOND, 0x84, 0, 0);
    machine.set(BEYOND, 0x88, 0x2810, 0xffff);
    // Il collegamento usa 256 byte, il dispositivo ne accetta 128.
    assert!(!slot.match_messages(&mut machine, BEYOND));
    machine.set(BEYOND, 0x84, 2, 0);
    assert!(slot.match_messages(&mut machine, BEYOND));
    assert_eq!(machine.read(BEYOND, 0x88), 0x2830);
}

#[test]
fn slots_contain_one_device_with_its_functions() {
    let mut machine = Machine::default();
    bridge_to_five(&mut machine, [0; 4]);
    add_slot(&mut machine, 0x43);
    let bridge = Function::read(&mut machine, FIRST).unwrap();
    let slot = Slot::read(&mut machine, &bridge).unwrap();
    assert_eq!(slot.functions(&mut machine), [None; 8]);

    let second = Address {
        function: 2,
        ..BEYOND
    };
    machine.add_device(BEYOND);
    machine.add_device(second);
    // Senza il bit che le dichiara, le altre funzioni sono copie della prima.
    let mut expected = [None; 8];
    expected[0] = Some(BEYOND);
    assert_eq!(slot.functions(&mut machine), expected);
    machine.set(BEYOND, 0x0c, 1 << 23, 0);
    expected[2] = Some(second);
    assert_eq!(slot.functions(&mut machine), expected);
    // Il primo non è ancora pronto: gli altri si cercano dopo.
    machine.set(BEYOND, 0, 0xffff_0001, 0);
    assert_eq!(slot.functions(&mut machine), [None; 8]);
}

#[test]
fn a_function_finds_its_registers_after_the_suspension() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    machine.set(FIRST, 0x04, 0x0010_0406, 0x0000_07ff);
    machine.set(FIRST, 0x10, 0xfe00_1000, 0xffff_f000);
    machine.set(FIRST, 0x3c, 0x0000_010b, 0xff);
    machine.set(FIRST, 0x34, 0x40, 0);
    machine.set(FIRST, 0x40, 0x0010, 0);
    machine.set(FIRST, 0x48, 0x2810, 0xffff);
    machine.set(FIRST, 0x50, 0x0040, 0xffff);
    let function = Function::read(&mut machine, FIRST).unwrap();
    let saved = SuspendedConfiguration::read(&mut machine, &function).unwrap();

    // Tutto azzerato, e per un po' la funzione non risponde.
    for (offset, writable) in [
        (0x10, 0xffff_f000),
        (0x3c, 0xff),
        (0x48, 0xffff),
        (0x50, 0xffff),
    ] {
        machine.set(FIRST, offset, 0, writable);
    }
    machine.set(FIRST, 0x04, 0x0010_0000, 0x0000_07ff);
    machine.set(FIRST, 0x00, u32::MAX, 0);
    machine.writes = 0;
    assert!(!saved.restore(&mut machine));
    assert_eq!(machine.writes, 0);
    // Al suo posto ce n'è un'altra.
    machine.set(FIRST, 0x00, 0x1045_1af4, 0);
    assert!(!saved.restore(&mut machine));
    assert_eq!(machine.writes, 0);

    machine.set(FIRST, 0x00, 0x1044_1af4, 0);
    assert!(saved.restore(&mut machine));
    assert_eq!(machine.read(FIRST, 0x10), 0xfe00_1000);
    assert_eq!(machine.read(FIRST, 0x3c) & 0xff, 0x0b);
    assert_eq!(machine.read(FIRST, 0x48), 0x2810);
    assert_eq!(machine.read(FIRST, 0x50), 0x0040);
    assert_eq!(machine.read(FIRST, 0x04) & 0xffff, 0x0406);
}

#[test]
fn the_host_bridge_is_left_to_the_firmware() {
    let mut machine = Machine::default();
    machine.add_device(FIRST);
    machine.set(FIRST, 0x08, 0x0600_0000, 0);
    let function = Function::read(&mut machine, FIRST).unwrap();
    assert!(SuspendedConfiguration::read(&mut machine, &function).is_none());
}
