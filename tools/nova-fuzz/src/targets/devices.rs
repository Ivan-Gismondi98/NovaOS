//! Dati forniti da dispositivi e firmware.

use nova_acpi::{
    DeviceIsolation, Nodes, PciConfiguration, PowerRegisters, PowerTimer, Processors,
    ResetRegister, Table,
};
use nova_ahci::{IDENTITY_BYTES, Identity};
use nova_boot_protocol::Rsdp;
use nova_hid::Device as Hid;
use nova_pci::{Address, Configuration, scan};
use nova_screen::Edid;
use nova_usb::{Device, Hub, PortStatus};
use nova_usb_audio::Function;
use nova_usb_storage::{Capacity, Sense, Status};

use super::Target;

pub(super) const TARGETS: &[Target] = &[
    Target {
        name: "hid",
        seeds: || {
            [KEYBOARD, MOUSE, TABLET]
                .map(|description| with_report(description, &[1; 64]))
                .into()
        },
        run: hid,
        is_fixed: false,
    },
    Target {
        name: "usb",
        seeds: || {
            vec![
                DEVICE.into(),
                CONFIGURATION.into(),
                SPEAKERS.into(),
                HUB.into(),
                STATUS.into(),
                vec![0; 32],
            ]
        },
        run: usb,
        is_fixed: false,
    },
    Target {
        name: "disco-e-schermo",
        seeds: || vec![identity(), edid()],
        run: disk_and_screen,
        is_fixed: false,
    },
    Target {
        name: "acpi",
        seeds: acpi_tables,
        run: acpi,
        is_fixed: false,
    },
    Target {
        name: "pci",
        seeds: || vec![pci_functions()],
        run: pci,
        is_fixed: true,
    },
];

const KEYBOARD: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0x00, 0x25, 0x01,
    0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x95, 0x01, 0x75, 0x08, 0x81, 0x01, 0x95, 0x05, 0x75, 0x01,
    0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x91, 0x02, 0x95, 0x01, 0x75, 0x03, 0x91, 0x01, 0x95, 0x06,
    0x75, 0x08, 0x15, 0x00, 0x25, 0x65, 0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x81, 0x00, 0xc0,
];
const MOUSE: &[u8] = &[
    0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x85, 0x02, 0x05, 0x09, 0x19, 0x01,
    0x29, 0x05, 0x15, 0x00, 0x25, 0x01, 0x95, 0x05, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75, 0x03,
    0x81, 0x01, 0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x09, 0x38, 0x15, 0x81, 0x25, 0x7f, 0x75, 0x08,
    0x95, 0x03, 0x81, 0x06, 0xc0, 0xc0,
];
const TABLET: &[u8] = &[
    0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x03,
    0x15, 0x00, 0x25, 0x01, 0x95, 0x03, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75, 0x05, 0x81, 0x01,
    0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x00, 0x26, 0xff, 0x7f, 0x75, 0x10, 0x95, 0x02, 0x81,
    0x02, 0xc0, 0xc0,
];

/// Descrizione preceduta dalla propria lunghezza, e poi rapporti.
fn with_report(description: &[u8], reports: &[u8]) -> Vec<u8> {
    let length = (description.len() as u16).to_le_bytes();
    [&length, description, reports].concat()
}

fn hid(data: &[u8]) {
    let Some((length, data)) = data.split_first_chunk() else {
        return;
    };
    let length = usize::from(u16::from_le_bytes(*length)).min(data.len());
    let (description, reports) = data.split_at(length);
    let Ok(mut device) = Hid::new(description) else {
        return;
    };
    let _ = (
        device.has_keys(),
        device.has_motion(),
        device.has_position(),
    );
    let length = usize::from(device.report_length());
    assert!(length <= nova_hid::MAX_REPORT, "rapporto troppo lungo");
    for (index, report) in reports.chunks(length.max(1)).enumerate() {
        let _ = device.add(report);
        if index % 5 == 4 {
            device.reset();
        }
    }
    let _ = device.release();
}

const DEVICE: &[u8] = &[18, 1, 0, 2, 0, 0, 0, 64, 0x27, 6, 1, 0, 0, 0, 1, 4, 11, 1];
const CONFIGURATION: &[u8] = &[
    9, 2, 41, 0, 2, 7, 0, 0xa0, 50, //
    9, 4, 0, 0, 1, 3, 1, 1, 0, //
    9, 0x21, 0x11, 1, 0, 1, 0x22, 63, 0, //
    7, 5, 0x81, 3, 8, 0, 10, //
    7, 5, 2, 2, 0, 2, 0,
];
/// Casse audio con un regolatore del volume.
const SPEAKERS: &[u8] = &[
    9, 2, 113, 0, 2, 1, 0, 0x80, 50, 9, 4, 0, 0, 0, 1, 1, 0, 4, 9, 0x24, 1, 0, 1, 43, 0, 1, 1, 12,
    0x24, 2, 1, 1, 1, 0, 2, 3, 0, 0, 5, 13, 0x24, 6, 2, 1, 2, 1, 0, 2, 0, 2, 0, 6, 9, 0x24, 3, 3,
    1, 3, 0, 2, 7, 9, 4, 1, 0, 0, 1, 2, 0, 8, 9, 4, 1, 1, 1, 1, 2, 0, 9, 7, 0x24, 1, 1, 0, 1, 0,
    11, 0x24, 2, 1, 2, 2, 16, 1, 0x80, 0xbb, 0, 9, 5, 1, 13, 192, 0, 1, 0, 0, 7, 0x25, 1, 0, 0, 0,
    0,
];
const HUB: &[u8] = &[9, 0x29, 8, 0, 0, 50, 0, 0, 0xff];
/// Risposta di una chiavetta: `USBS`, numero 1, nessun byte mancante e nessun errore.
const STATUS: &[u8] = b"USBS\x01\0\0\0\0\0\0\0\0";

fn usb(data: &[u8]) {
    let _ = (Device::read(data), nova_usb::control_size(data));
    let _ = nova_usb::first_language(data);
    let _ = nova_sound::Name::new(nova_usb::read_text(data));
    if let Some(configuration) = nova_usb::Configuration::read(data) {
        for interface in configuration.interfaces() {
            for endpoint in interface.endpoints.iter().flatten() {
                assert!((1..16).contains(&endpoint.number) && endpoint.packet > 0);
            }
        }
        if let Some(function) = Function::read(&configuration) {
            for stream in [function.playback, function.capture].into_iter().flatten() {
                assert!(stream.alternate > 0 && (2..=4).contains(&stream.format.width));
                assert!(stream.format.channels > 0);
            }
        }
    }
    for is_version_3 in [false, true] {
        let _ = Hub::read(data, is_version_3);
        if let Some(status) = PortStatus::read(data, is_version_3) {
            let _ = (
                status.is_connected(),
                status.is_enabled(),
                status.is_reset(),
            );
            let _ = (status.is_low_speed(), status.is_high_speed());
            assert!(status.changes().count() <= 32);
        }
    }
    let _ = Hub::changes(data).map(Iterator::count);
    let _ = Status::read(data, 1, 512);
    let _ = (
        Sense::read(data),
        Capacity::read(data),
        Capacity::read_large(data),
    );
}

fn identity() -> Vec<u8> {
    let mut data = vec![0; IDENTITY_BYTES];
    for (word, value) in [(49, 0x100_u16), (83, 0x4400), (100, 0x1000)] {
        data[2 * word..2 * word + 2].copy_from_slice(&value.to_le_bytes());
    }
    data
}

fn edid() -> Vec<u8> {
    let mut data = vec![0; 128];
    data[1..7].fill(0xff);
    data[54..69].copy_from_slice(&[
        2, 0x3a, 0x80, 0x18, 0x71, 0x38, 0x2d, 0x40, 0, 0, 0, 0, 9, 9, 0,
    ]);
    data
}

fn disk_and_screen(data: &[u8]) {
    if let Some(data) = data.first_chunk() {
        let _ = Identity::read(data);
    }
    let mut data = data.to_vec();
    set_sum(&mut data, 127, 128);
    let _ = Edid::decode(&data);
}

/// Cambia un byte in modo che la somma dei primi `length` valga zero.
fn set_sum(data: &mut [u8], at: usize, length: usize) {
    let Some(data) = data.get_mut(..length).filter(|_| at < length) else {
        return;
    };
    data[at] = 0;
    let sum = data.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte));
    data[at] = sum.wrapping_neg();
}

fn acpi_tables() -> Vec<Vec<u8>> {
    let table = |signature: &[u8; 4], length: usize, content: &[u8]| {
        let mut table = vec![0; length.max(36 + content.len())];
        table[..4].copy_from_slice(signature);
        let length = table.len() as u32;
        table[4..8].copy_from_slice(&length.to_le_bytes());
        table[8] = 6;
        table[36..36 + content.len()].copy_from_slice(content);
        table
    };
    let mut fixed = table(b"FACP", 276, &[]);
    fixed[76] = 8;
    fixed[91] = 4;
    fixed[116..120].copy_from_slice(&[1, 8, 0, 1]);
    let sleep = b"\x08_S5_\x12\x06\x04\x0a\x05\x0a\x05\x00\x00";
    vec![
        b"RSD PTR \0NOVA  \x02\0\0\0\0\x24\0\0\0\0\x10\0\0\0\0\0\0\0\0\0\0".into(),
        fixed,
        table(b"DSDT", 0, sleep),
        table(b"XSDT", 0, &[1; 32]),
        table(b"RSDT", 0, &[1; 32]),
        table(
            b"APIC",
            0,
            &[
                0, 0, 0xe0, 0xfe, 1, 0, 0, 0, 0, 8, 0, 0, 1, 0, 0, 0, 9, 16, 0, 0, 5, 0, 0, 0, 1,
                0, 0, 0, 5, 0, 0, 0,
            ],
        ),
        table(
            b"SRAT",
            0,
            &[
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 16, 1, 3, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                0, 2, 24, 0, 0, 1, 0, 0, 0, 5, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
        ),
        table(
            b"MCFG",
            0,
            &[
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xb0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 0,
            ],
        ),
        table(
            b"DMAR",
            0,
            &[
                38, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 24, 0, 0, 0, 0, 0, 0, 0, 0xd9, 0xfe, 0,
                0, 0, 0, 1, 8, 0, 0, 0, 0, 2, 0,
            ],
        ),
        // Un'area riservata e una seconda unità, per tutti gli altri dispositivi.
        table(
            b"DMAR",
            0,
            &[
                38, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 26, 0, 0, 0, 0, 0, 0, 0, 0xd9, 0xfe, 0,
                0, 0, 0, 2, 10, 0, 0, 0, 0, 2, 0, 1, 0, 1, 0, 32, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0,
                0, 0, 0, 0xff, 0x0f, 0, 0x80, 0, 0, 0, 0, 1, 8, 0, 0, 0, 0, 2, 0, 0, 0, 16, 0, 1,
                0, 0, 0, 0, 0x10, 0xd9, 0xfe, 0, 0, 0, 0,
            ],
        ),
        table(
            b"IVRS",
            0,
            &[
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10, 0, 44, 0, 2, 0, 0x40, 0, 0, 0, 0xd8,
                0xfe, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0x10, 0, 0, 3, 0, 1, 0, 4, 0xff, 2, 0,
                0x42, 0x28, 1, 0, 0, 0, 1, 0, 0x21, 0, 32, 0, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                0, 0, 0x50, 0, 0, 0, 0, 0, 0, 0, 0x20, 0, 0, 0, 0, 0, 0,
            ],
        ),
    ]
}

fn acpi(data: &[u8]) {
    let mut start = data.to_vec();
    set_sum(&mut start, 8, 20);
    set_sum(&mut start, 32, 36);
    let _ = Rsdp::parse(&start);

    let mut data = data.to_vec();
    if let Ok(length) = nova_acpi::table_length(&data) {
        set_sum(&mut data, 9, length);
    }
    let Ok(table) = Table::parse(&data) else {
        return;
    };
    if let Ok(addresses) = table.addresses() {
        let _ = addresses.count();
    }
    let _ = (
        PowerTimer::parse(&table),
        ResetRegister::parse(&table),
        PciConfiguration::parse(&table),
    );
    // Le definizioni stanno in un'altra tabella: qui si usa sempre la stessa descrizione del computer.
    let seeds = acpi_tables();
    for fixed in [&seeds[1], &data] {
        let mut fixed = fixed.clone();
        let length = fixed.len();
        set_sum(&mut fixed, 9, length);
        let registers = Table::parse(&fixed).and_then(|fixed| PowerRegisters::parse(&fixed));
        if let Ok(Some(registers)) = registers {
            let _ = registers.power_off(&table);
        }
    }
    if let Ok(processors) = Processors::parse(&table) {
        let _ = processors.iter().count();
    }
    if let Ok(nodes) = Nodes::parse(&table) {
        let _ = [0, 3, 5, u32::MAX].map(|processor| nodes.node_of(processor));
    }
    if let Ok(isolation) = DeviceIsolation::parse(&table) {
        let _ = format!("{isolation:?}");
        let units = isolation.registers().count();
        // Un dispositivo oltre due collegamenti, e tabelle che possono indicarne altri senza fine.
        let path = [(2, 0, 0), (1, 0, 0), (0, 2, 0)];
        let secondary = |(bus, device, _): (u8, u8, u8)| Some(bus.wrapping_add(device) % 3);
        let unit = isolation.unit_of(&path, secondary);
        assert!(unit.is_none_or(|unit| unit < units), "unità inesistente");
        for area in isolation.reserved_for(&path, secondary) {
            assert!(area.start < area.end, "area vuota");
        }
    }
}

const FUNCTION: usize = 256;

/// Un collegamento verso il bus 1, e due dispositivi.
fn pci_functions() -> Vec<u8> {
    let mut data = vec![0; 3 * FUNCTION];
    for (index, function) in data.chunks_mut(FUNCTION).enumerate() {
        function[..4].copy_from_slice(&[0xf4, 0x1a, 0x41, 0x10]);
        function[6] = 0x10;
        function[0x34] = 0x40;
        if index == 0 {
            function[14] = 1;
            function[0x18..0x1b].copy_from_slice(&[0, 1, 1]);
        } else {
            function[0x10..0x14].copy_from_slice(&[4, 0, 0, 0xfe]);
        }
        // MSI-X, poi MSI, poi PCI Express.
        function[0x40..0x4c].copy_from_slice(&[0x11, 0x50, 3, 0, 0, 0x10, 0, 0, 0, 0x20, 0, 0]);
        function[0x50..0x54].copy_from_slice(&[5, 0x60, 0x80, 0]);
        function[0x60..0x68].copy_from_slice(&[0x10, 0, 2, 0, 0, 0, 0, 0x10]);
    }
    data
}

/// Ogni funzione risponde con una parte dei dati, che le scritture modificano.
struct Registers(Vec<u8>);

impl Registers {
    fn position(&self, address: Address, offset: u16) -> Option<usize> {
        let index = match (address.bus, address.device, address.function) {
            (0, 0, 0) => 0,
            (1, 0, 0) => 1,
            (1, 3, 0) => 2,
            _ => return None,
        };
        let position = index * FUNCTION + usize::from(offset);
        (usize::from(offset) + 4 <= FUNCTION && position + 4 <= self.0.len()).then_some(position)
    }
}

impl Configuration for Registers {
    fn read(&mut self, address: Address, offset: u16) -> u32 {
        assert!(offset.is_multiple_of(4), "posizione non allineata");
        let position = self.position(address, offset);
        let value = position.and_then(|position| self.0[position..].first_chunk());
        value.map_or(u32::MAX, |value| u32::from_le_bytes(*value))
    }

    fn write(&mut self, address: Address, offset: u16, value: u32) {
        assert!(offset.is_multiple_of(4), "posizione non allineata");
        if let Some(position) = self.position(address, offset) {
            self.0[position..position + 4].copy_from_slice(&value.to_le_bytes());
        }
    }
}

fn pci(data: &[u8]) {
    scan(&mut Registers(data.to_vec()), 0, |registers, function| {
        for region in function.regions.iter().flatten() {
            assert!(region.length.is_power_of_two());
            let _ = region.end();
        }
        if let Some(interrupts) = function.interrupts {
            let _ = interrupts.count();
            interrupts.disable(registers, function.address);
        }
        for identifier in [1, 0x10, 0x11] {
            let _ = nova_pci::find_capability(registers, function.address, identifier);
        }
    });
}
