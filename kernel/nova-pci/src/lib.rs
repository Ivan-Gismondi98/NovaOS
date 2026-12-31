//! Riconoscimento e configurazione dei dispositivi PCI.
//!
//! I valori letti vengono dal dispositivo, che può essere guasto o ostile: ogni ciclo ha un limite e
//! ogni intervallo si controlla prima di usarlo. L'accesso alla configurazione è un'interfaccia
//! realizzata dal kernel, così il resto si prova anche fuori da una macchina.

#![no_std]
#![forbid(unsafe_code)]

mod interrupts;
mod legacy;
mod placement;
mod ports;
mod reset;
mod slot;
mod suspend;

pub use interrupts::{ENTRY_MASKED, ENTRY_SIZE, InterruptTable, Interrupts, SingleInterrupt};
pub use legacy::FirmwareLock;
pub use placement::{NoRoom, Windows};
pub use ports::{PortRange, exclude_old_usb_firmware};
pub use reset::SavedConfiguration;
pub use slot::{Power, Slot, Status};
pub use suspend::SuspendedConfiguration;

use core::fmt;

/// Byte di configurazione che appartengono a ogni funzione.
pub const CONFIGURATION_SIZE: u16 = 4096;
/// Byte raggiungibili dall'elenco delle funzionalità.
const CAPABILITIES_END: u16 = 256;
/// Funzionalità PCI Express, assente nei dispositivi più vecchi.
const EXPRESS: u8 = 0x10;

/// Posizione di una funzione PCI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address {
    pub bus: u8,
    /// Da 0 a 31.
    pub device: u8,
    /// Da 0 a 7.
    pub function: u8,
}

impl fmt::Display for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            bus,
            device,
            function,
        } = self;
        write!(formatter, "{bus:02x}:{device:02x}.{function}")
    }
}

/// Accesso ai registri di configurazione. `offset` è un multiplo di 4 sotto
/// [`CONFIGURATION_SIZE`]. Una funzione assente si legge come tutti uno.
pub trait Configuration {
    fn read(&mut self, address: Address, offset: u16) -> u32;
    fn write(&mut self, address: Address, offset: u16, value: u32);
}

mod register {
    pub(crate) const IDENTITY: u16 = 0x00;
    pub(crate) const COMMAND: u16 = 0x04;
    pub(crate) const CLASS: u16 = 0x08;
    pub(crate) const HEADER: u16 = 0x0c;
    pub(crate) const REGIONS: u16 = 0x10;
    pub(crate) const BUSES: u16 = 0x18;
    pub(crate) const CAPABILITIES: u16 = 0x34;
}

/// Interruttori del registro di comando.
pub mod command {
    /// Risponde agli accessi alle porte.
    pub const PORTS: u16 = 1;
    /// Risponde agli accessi in memoria.
    pub const MEMORY: u16 = 1 << 1;
    /// Può leggere e scrivere la memoria da solo (DMA) e inviare interrupt come messaggi.
    pub const BUS_MASTER: u16 = 1 << 2;
    /// Non usa la linea di interrupt tradizionale.
    pub const NO_LEGACY_INTERRUPT: u16 = 1 << 10;
}

/// Regione di memoria con i registri di un dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub start: u64,
    /// Potenza di due.
    pub length: u64,
}

impl Region {
    #[must_use]
    pub fn end(&self) -> u64 {
        // `size_regions` ha già escluso il superamento dei 64 bit.
        self.start + self.length
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Device,
    /// Collega un altro bus, indicato dal numero.
    Bridge(u8),
}

/// Funzione PCI riconosciuta.
#[derive(Clone, Copy, Debug)]
pub struct Function {
    pub address: Address,
    pub vendor: u16,
    pub device: u16,
    pub class: u8,
    pub subclass: u8,
    pub kind: Kind,
    /// Solo regioni in memoria a cui il firmware ha dato un indirizzo. Quelle a 64 bit occupano due
    /// posti, di cui il secondo resta vuoto.
    pub regions: [Option<Region>; 6],
    /// Regioni che si raggiungono con le porte del processore, agli stessi posti.
    pub ports: [Option<PortRange>; 6],
    pub interrupts: Option<Interrupts>,
}

impl Function {
    /// Legge una funzione, o `None` se manca. Mentre misura le regioni il dispositivo non risponde:
    /// nessuno deve usarlo.
    pub fn read(configuration: &mut impl Configuration, address: Address) -> Option<Self> {
        let [device, vendor] = halves(configuration.read(address, register::IDENTITY));
        if vendor == 0xffff {
            return None;
        }
        let [class, _] = halves(configuration.read(address, register::CLASS));
        let layout = configuration.read(address, register::HEADER) >> 16 & 0x7f;
        let kind = match layout {
            0 => Kind::Device,
            1 => Kind::Bridge((configuration.read(address, register::BUSES) >> 8) as u8),
            _ => return None,
        };
        let (measured, ports) = measure(configuration, address, kind);
        let regions = measured.map(|region| region?.placed());
        Some(Self {
            address,
            vendor,
            device,
            class: (class >> 8) as u8,
            subclass: class as u8,
            kind,
            regions,
            ports,
            interrupts: Interrupts::read(configuration, address, &regions),
        })
    }
}

/// Vero se la funzione collega un altro bus, o se non è di un tipo noto.
pub fn is_bridge(configuration: &mut impl Configuration, address: Address) -> bool {
    configuration.read(address, register::HEADER) >> 16 & 0x7f != 0
}

/// Parte alta e parte bassa.
fn halves(value: u32) -> [u16; 2] {
    [(value >> 16) as u16, value as u16]
}

/// Cambia il registro di comando.
pub fn change_command(
    configuration: &mut impl Configuration,
    address: Address,
    clear: u16,
    set: u16,
) {
    let [_, command] = halves(configuration.read(address, register::COMMAND));
    // La parte alta contiene segnalazioni che si azzerano scrivendo uno: restano intatte.
    let value = command & !clear | set;
    configuration.write(address, register::COMMAND, value.into());
    // La lettura garantisce che la scrittura sia arrivata, e con essa gli accessi già partiti.
    configuration.read(address, register::COMMAND);
}

/// Regione come la descrive il dispositivo, anche senza un indirizzo.
#[derive(Clone, Copy, Debug)]
struct Measured {
    start: u64,
    length: u64,
    /// L'indirizzo occupa due registri.
    is_wide: bool,
    /// Leggerla non ha effetti: può stare tra le aree che i collegamenti leggono in anticipo.
    is_prefetchable: bool,
}

impl Measured {
    /// La regione, se il suo indirizzo è utilizzabile.
    fn placed(self) -> Option<Region> {
        let Self { start, length, .. } = self;
        let is_valid = start != 0
            && length.is_power_of_two()
            && start.is_multiple_of(length)
            && start.checked_add(length).is_some();
        is_valid.then_some(Region { start, length })
    }
}

/// Misura le regioni: dopo aver scritto tutti uno, il dispositivo azzera i bit che ignora. Prima quelle in memoria, poi
/// quelle con le porte.
fn measure(
    configuration: &mut impl Configuration,
    address: Address,
    kind: Kind,
) -> ([Option<Measured>; 6], [Option<PortRange>; 6]) {
    const IO_SPACE: u32 = 1;
    const WIDTH: u32 = 0b110;
    const WIDE: u32 = 0b100;
    const PREFETCHABLE: u32 = 0b1000;
    const FLAGS: u64 = 0xf;

    let count = match kind {
        Kind::Device => 6,
        // Gli altri registri descrivono ciò che c'è oltre.
        Kind::Bridge(_) => 2,
    };
    let [_, command] = halves(configuration.read(address, register::COMMAND));
    // Mentre gli indirizzi sono provvisori non deve rispondere a nessun accesso.
    change_command(configuration, address, 0b11, 0);
    let (mut regions, mut ports) = ([None; 6], [None; 6]);
    let mut index = 0;
    while index < count {
        let offset = register::REGIONS + 4 * index as u16;
        let mut measure = |offset| {
            let value = configuration.read(address, offset);
            configuration.write(address, offset, u32::MAX);
            let size = configuration.read(address, offset);
            configuration.write(address, offset, value);
            (value, size)
        };
        let (low, low_size) = measure(offset);
        let slot = index;
        index += 1;
        if low & IO_SPACE != 0 {
            ports[slot] = PortRange::measured(low, low_size);
            continue;
        }
        let is_wide = low & WIDTH == WIDE;
        let (mut start, mut size) = (u64::from(low), u64::from(low_size));
        if is_wide {
            if index == count {
                break;
            }
            let (high, high_size) = measure(offset + 4);
            start |= u64::from(high) << 32;
            size |= u64::from(high_size) << 32;
            index += 1;
        } else if low_size != 0 {
            size |= 0xffff_ffff_0000_0000;
        }
        regions[slot] = Some(Measured {
            start: start & !FLAGS,
            length: (!(size & !FLAGS)).wrapping_add(1),
            is_wide,
            is_prefetchable: low & PREFETCHABLE != 0,
        });
    }
    change_command(configuration, address, 0, command);
    (regions, ports)
}

/// Cerca una funzionalità nell'elenco del dispositivo e ne restituisce la posizione.
pub fn find_capability(
    configuration: &mut impl Configuration,
    address: Address,
    identifier: u8,
) -> Option<u16> {
    const HAS_CAPABILITIES: u32 = 1 << 20;
    const FIRST: u16 = 0x40;
    if configuration.read(address, register::COMMAND) & HAS_CAPABILITIES == 0 {
        return None;
    }
    let mut next = configuration.read(address, register::CAPABILITIES) as u8;
    // Un elenco che si richiude su sé stesso non deve bloccare il kernel.
    for _ in 0..(CAPABILITIES_END - FIRST) / 4 {
        let offset = u16::from(next & !3);
        if offset < FIRST {
            return None;
        }
        let header = configuration.read(address, offset);
        if header as u8 == identifier {
            return Some(offset);
        }
        next = (header >> 8) as u8;
    }
    None
}

/// Chiama `visit` per ogni funzione raggiungibile dal bus indicato, attraversando i collegamenti
/// configurati dal firmware.
pub fn scan<C: Configuration>(
    configuration: &mut C,
    first_bus: u8,
    mut visit: impl FnMut(&mut C, Function),
) {
    let mut pending = [0_u64; 4];
    let mark = |pending: &mut [u64; 4], bus: u8| {
        pending[usize::from(bus / 64)] |= 1 << (bus % 64);
    };
    mark(&mut pending, first_bus);
    // Ogni collegamento porta a un numero maggiore, quindi basta un passaggio.
    for bus in first_bus..=u8::MAX {
        if pending[usize::from(bus / 64)] & 1 << (bus % 64) == 0 {
            continue;
        }
        for device in 0..32 {
            for function in 0..8 {
                let address = Address {
                    bus,
                    device,
                    function,
                };
                let found = Function::read(configuration, address);
                if let Some(found) = found {
                    if let Kind::Bridge(next) = found.kind
                        && next > bus
                    {
                        mark(&mut pending, next);
                    }
                    visit(configuration, found);
                }
                const MULTIPLE: u32 = 1 << 23;
                if function == 0
                    && (found.is_none()
                        || configuration.read(address, register::HEADER) & MULTIPLE == 0)
                {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
