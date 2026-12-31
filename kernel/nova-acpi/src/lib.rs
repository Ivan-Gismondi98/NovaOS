//! Lettura delle tabelle ACPI.
//!
//! Le tabelle vengono dal firmware, quindi lunghezze, somme e limiti si controllano prima
//! dell'uso. Il crate legge solo byte già disponibili: trovare la memoria giusta spetta al kernel.

#![no_std]
#![forbid(unsafe_code)]

mod isolation;
mod messages;

use core::ops::Range;

pub use isolation::{DeviceIsolation, Function, Vendor};
pub use messages::{IsolationRoute, MessageRoute, MessageRoutes};

/// Intestazione comune a tutte le tabelle.
pub const HEADER_SIZE: usize = 36;
/// Limite prudente: le tabelle usate dal kernel occupano pochi KiB.
const MAX_SIZE: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcpiError {
    Length,
    Checksum,
    Signature,
    /// Il valore non è tra quelli che il kernel sa usare.
    Unsupported,
}

/// Lunghezza totale di una tabella, letta dalla sua intestazione.
pub fn table_length(header: &[u8]) -> Result<usize, AcpiError> {
    match read_u32(header, 4)? as usize {
        length @ HEADER_SIZE..=MAX_SIZE => Ok(length),
        _ => Err(AcpiError::Length),
    }
}

/// Tabella con lunghezza e somma corrette.
#[derive(Clone, Copy, Debug)]
pub struct Table<'a>(&'a [u8]);

impl<'a> Table<'a> {
    /// Legge la tabella all'inizio di `bytes`.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, AcpiError> {
        let bytes = bytes.get(..table_length(bytes)?).ok_or(AcpiError::Length)?;
        if bytes.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte)) != 0 {
            return Err(AcpiError::Checksum);
        }
        Ok(Self(bytes))
    }

    #[must_use]
    pub fn signature(&self) -> [u8; 4] {
        [self.0[0], self.0[1], self.0[2], self.0[3]]
    }

    /// Indirizzi fisici delle tabelle elencate da una XSDT o da una RSDT.
    pub fn addresses(&self) -> Result<impl Iterator<Item = u64> + use<'a>, AcpiError> {
        let size = match &self.signature() {
            b"XSDT" => 8,
            b"RSDT" => 4,
            _ => return Err(AcpiError::Signature),
        };
        Ok(self.0[HEADER_SIZE..].chunks_exact(size).map(|entry| {
            entry
                .iter()
                .rev()
                .fold(0, |value, byte| value << 8 | u64::from(*byte))
        }))
    }
}

/// Contatore a frequenza fissa descritto dalla tabella FADT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerTimer {
    /// Porta di I/O da cui si legge un valore a 32 bit.
    pub port: u16,
    /// Bit significativi: 24 o 32.
    pub bits: u32,
}

impl PowerTimer {
    /// Hertz, stabiliti dalla specifica ACPI.
    pub const FREQUENCY: u64 = 3_579_545;

    /// Restituisce `None` se la macchina non ha il contatore.
    pub fn parse(table: &Table<'_>) -> Result<Option<Self>, AcpiError> {
        const BLOCK: usize = 76;
        const BLOCK_LENGTH: usize = 91;
        const FLAGS: usize = 112;
        const EXTENDED_BLOCK: usize = 208;
        const WIDE: u32 = 1 << 8;
        const HARDWARE_REDUCED: u32 = 1 << 20;
        const IO_SPACE: u8 = 1;

        if &table.signature() != b"FACP" {
            return Err(AcpiError::Signature);
        }
        let flags = read_u32(table.0, FLAGS)?;
        if flags & HARDWARE_REDUCED != 0 {
            return Ok(None);
        }

        // Il campo esteso esiste dalla revisione 2 e, se presente, ha la precedenza.
        let extended = table
            .0
            .get(EXTENDED_BLOCK..EXTENDED_BLOCK + 12)
            .filter(|block| block[4..].iter().any(|byte| *byte != 0));
        let port = match extended {
            Some(block) if block[0] != IO_SPACE => return Err(AcpiError::Unsupported),
            Some(block) if read_u32(block, 8)? != 0 => return Err(AcpiError::Unsupported),
            Some(block) => read_u32(block, 4)?,
            None if table.0[BLOCK_LENGTH] == 4 => read_u32(table.0, BLOCK)?,
            None => 0,
        };
        if port == 0 {
            return Ok(None);
        }
        Ok(Some(Self {
            port: u16::try_from(port).map_err(|_| AcpiError::Unsupported)?,
            bits: if flags & WIDE != 0 { 32 } else { 24 },
        }))
    }
}

/// Registri che spengono il computer, descritti dalla tabella FADT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerRegisters {
    /// Il secondo vale zero se manca.
    ports: [u16; 2],
    enable: Option<(u16, u8)>,
    /// Porte degli avvisi, zero se mancano.
    events: [u16; 2],
    /// Indirizzo fisico della tabella FACS, dove il firmware cerca il punto di ripresa. Zero se manca.
    pub wake_table: u64,
    /// Indirizzo fisico della tabella DSDT, con i valori da scrivere.
    pub definitions: u64,
}

/// Come spegnere il computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerOff {
    /// Porte dei registri di controllo. La seconda vale zero se manca.
    pub ports: [u16; 2],
    /// Valori, da 0 a 7, che indicano lo spegnimento nei due registri.
    pub kinds: [u8; 2],
    /// Porta e valore con cui il sistema operativo ottiene il controllo di quei registri.
    pub enable: Option<(u16, u8)>,
}

/// Come sospendere il computer conservando la memoria.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sleep {
    /// Come in [`PowerOff`], con i valori che indicano la sospensione.
    pub registers: PowerOff,
    /// Porte degli avvisi, che contengono anche la causa del risveglio. Zero se mancano.
    pub events: [u16; 2],
    /// Indirizzo fisico della tabella FACS.
    pub wake_table: u64,
}

/// Dove scrivere, nella tabella FACS, l'indirizzo da cui riprendere a 16 bit.
pub const WAKE_ADDRESS: usize = 12;
/// Altra forma, di 64 bit: se non è zero prevale, e il processore riprende a 32 bit senza paginazione.
pub const EXTENDED_WAKE_ADDRESS: usize = 24;
/// Con il primo bit acceso l'altra forma riprenderebbe a 64 bit.
pub const WAKE_OPTIONS: usize = 36;
/// Byte della tabella FACS.
pub const WAKE_TABLE_SIZE: usize = 64;

/// Indica se `table` è una tabella FACS con lo spazio per i due indirizzi.
#[must_use]
pub fn is_wake_table(table: &[u8]) -> bool {
    table.starts_with(b"FACS")
        && read_u32(table, 4).is_ok_and(|length| length as usize >= WAKE_TABLE_SIZE)
}

impl PowerRegisters {
    /// Restituisce `None` se la macchina non ha i registri, o non li offre su porte di I/O.
    pub fn parse(table: &Table<'_>) -> Result<Option<Self>, AcpiError> {
        const DEFINITIONS: usize = 40;
        const ENABLE_PORT: usize = 48;
        const ENABLE_VALUE: usize = 52;
        const WAKE_TABLE: usize = 36;
        const EVENTS: [usize; 2] = [56, 60];
        const CONTROL: [usize; 2] = [64, 68];
        const FLAGS: usize = 112;
        const EXTENDED_DEFINITIONS: usize = 140;
        const EXTENDED_CONTROL: [usize; 2] = [172, 184];
        const HARDWARE_REDUCED: u32 = 1 << 20;
        const IO_SPACE: u8 = 1;

        if &table.signature() != b"FACP" {
            return Err(AcpiError::Signature);
        }
        if read_u32(table.0, FLAGS)? & HARDWARE_REDUCED != 0 {
            return Ok(None);
        }
        let mut ports = [0; 2];
        for (index, port) in ports.iter_mut().enumerate() {
            // Il campo esteso, se presente, ha la precedenza.
            let start = EXTENDED_CONTROL[index];
            let extended = table.0.get(start..start + 12);
            let extended = extended.filter(|block| block[4..].iter().any(|byte| *byte != 0));
            let address = match extended {
                Some(block) if block[0] != IO_SPACE => return Ok(None),
                Some(block) => {
                    u64::from(read_u32(block, 8)?) << 32 | u64::from(read_u32(block, 4)?)
                }
                None => u64::from(read_u32(table.0, CONTROL[index])?),
            };
            *port = u16::try_from(address).map_err(|_| AcpiError::Unsupported)?;
        }
        if ports[0] == 0 {
            return Ok(None);
        }
        let definitions = match table.0.get(EXTENDED_DEFINITIONS..EXTENDED_DEFINITIONS + 8) {
            Some(address) if address.iter().any(|byte| *byte != 0) => {
                u64::from(read_u32(address, 4)?) << 32 | u64::from(read_u32(address, 0)?)
            }
            _ => u64::from(read_u32(table.0, DEFINITIONS)?),
        };
        let enable = u16::try_from(read_u32(table.0, ENABLE_PORT)?);
        let enable = enable.map_err(|_| AcpiError::Unsupported)?;
        Ok(Some(Self {
            ports,
            enable: (enable != 0).then_some((enable, table.0[ENABLE_VALUE])),
            events: EVENTS.map(|offset| {
                let port = read_u32(table.0, offset).ok();
                port.and_then(|port| u16::try_from(port).ok()).unwrap_or(0)
            }),
            wake_table: u64::from(read_u32(table.0, WAKE_TABLE)?),
            definitions,
        }))
    }

    /// Cerca i valori nella tabella DSDT. `None` se mancano o non sono costanti.
    ///
    /// La tabella è un programma, che qui non si esegue: si cerca soltanto l'oggetto `_S5_`, che la specifica
    /// ACPI vuole costante.
    #[must_use]
    pub fn power_off(&self, definitions: &Table<'_>) -> Option<PowerOff> {
        self.state(definitions, b"_S5_")
    }

    /// Come [`Self::power_off`], per la sospensione: l'oggetto è `_S3_`, assente se il computer non la prevede.
    #[must_use]
    pub fn sleep(&self, definitions: &Table<'_>) -> Option<Sleep> {
        let registers = self.state(definitions, b"_S3_")?;
        (self.wake_table != 0).then_some(Sleep {
            registers,
            events: self.events,
            wake_table: self.wake_table,
        })
    }

    fn state(&self, definitions: &Table<'_>, name: &[u8; 4]) -> Option<PowerOff> {
        if &definitions.signature() != b"DSDT" {
            return None;
        }
        let content = &definitions.0[HEADER_SIZE..];
        let kinds = (0..content.len()).find_map(|start| sleep_kinds(&content[start..], name))?;
        Some(PowerOff {
            ports: self.ports,
            kinds,
            enable: self.enable,
        })
    }
}

/// Primi due valori del gruppo `name`, se `code` inizia con la sua definizione.
fn sleep_kinds(code: &[u8], name: &[u8; 4]) -> Option<[u8; 2]> {
    const NAME: u8 = 0x08;
    const ROOT: u8 = b'\\';
    const PACKAGE: u8 = 0x12;
    const BYTE: u8 = 0x0a;
    let code = code.strip_prefix(&[NAME])?;
    let code = code.strip_prefix(&[ROOT]).unwrap_or(code);
    let code = code.strip_prefix(name)?.strip_prefix(&[PACKAGE])?;
    // I due bit alti dicono quanti altri byte occupa la lunghezza. Poi viene il numero di elementi.
    let length = 1 + usize::from(code.first()? >> 6);
    let (count, mut code) = code.get(length..)?.split_first()?;
    if *count < 2 {
        return None;
    }
    let mut kinds = [0; 2];
    for kind in &mut kinds {
        (*kind, code) = match code {
            [BYTE, value, rest @ ..] => (*value, rest),
            // Zero e uno hanno una forma breve.
            [value @ 0..=1, rest @ ..] => (*value, rest),
            _ => return None,
        };
        if *kind > 7 {
            return None;
        }
    }
    Some(kinds)
}

/// Registro con cui riavviare il computer, descritto dalla tabella FADT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResetRegister {
    /// Porta di I/O e valore da scrivere.
    pub port: u16,
    pub value: u8,
}

impl ResetRegister {
    /// Restituisce `None` se la macchina non ha il registro, o non lo offre su una porta di I/O.
    pub fn parse(table: &Table<'_>) -> Result<Option<Self>, AcpiError> {
        const FLAGS: usize = 112;
        const REGISTER: usize = 116;
        const VALUE: usize = 128;
        const SUPPORTED: u32 = 1 << 10;
        const IO_SPACE: u8 = 1;

        if &table.signature() != b"FACP" {
            return Err(AcpiError::Signature);
        }
        let (Some(register), Some(value)) =
            (table.0.get(REGISTER..REGISTER + 12), table.0.get(VALUE))
        else {
            // Tabella precedente alla revisione 2.
            return Ok(None);
        };
        if read_u32(table.0, FLAGS)? & SUPPORTED == 0 || register[0] != IO_SPACE {
            return Ok(None);
        }
        let port = u64::from(read_u32(register, 8)?) << 32 | u64::from(read_u32(register, 4)?);
        Ok(Some(Self {
            port: u16::try_from(port).map_err(|_| AcpiError::Unsupported)?,
            value: *value,
        }))
    }
}

/// Come chiamare il firmware di un computer ARM64 (interfaccia PSCI), descritto dalla tabella FADT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirmwareCalls {
    /// Vero per l'istruzione `hvc`, falso per `smc`.
    pub uses_hypervisor: bool,
}

impl FirmwareCalls {
    /// Restituisce `None` se la macchina non ha l'interfaccia, come ogni computer x86-64.
    pub fn parse(table: &Table<'_>) -> Result<Option<Self>, AcpiError> {
        const FLAGS: usize = 129;
        const PRESENT: u8 = 1 << 0;
        const HYPERVISOR: u8 = 1 << 1;
        if &table.signature() != b"FACP" {
            return Err(AcpiError::Signature);
        }
        // Il campo manca nelle tabelle precedenti alla revisione 5.1.
        let flags = table.0.get(FLAGS).copied().unwrap_or(0);
        Ok((flags & PRESENT != 0).then_some(Self {
            uses_hypervisor: flags & HYPERVISOR != 0,
        }))
    }
}

/// Registri del controller degli interrupt di un computer ARM64, GICv3 o GICv4: indirizzi fisici.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterruptAreas {
    /// Parte comune.
    pub shared: Range<u64>,
    /// Parti dei singoli processori, una dopo l'altra.
    pub processors: Range<u64>,
}

/// Parte del controller degli interrupt che riceve i messaggi dei dispositivi, su ARM64 (ITS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageUnit {
    /// Con cui la indica [`MessageRoute`].
    pub id: u32,
    /// Indirizzo fisico dei registri.
    pub start: u64,
}

impl MessageUnit {
    /// Lunghezza dei registri.
    pub const LENGTH: u64 = 128 * 1024;
    /// Pagina in cui scrivono i dispositivi, dall'inizio dei registri.
    pub const MESSAGE_PAGE: u64 = 64 * 1024;
}

/// Tabella MADT: processori e controller degli interrupt.
#[derive(Clone, Copy, Debug)]
pub struct Processors<'a>(&'a [u8]);

impl<'a> Processors<'a> {
    pub fn parse(table: &Table<'a>) -> Result<Self, AcpiError> {
        const FIRST_ENTRY: usize = HEADER_SIZE + 8;
        if &table.signature() != b"APIC" {
            return Err(AcpiError::Signature);
        }
        let mut entries = table.0.get(FIRST_ENTRY..).ok_or(AcpiError::Length)?;
        let all = Self(entries);
        while !entries.is_empty() {
            (_, entries) = split_entry(entries).ok_or(AcpiError::Length)?;
        }
        Ok(all)
    }

    fn entries(&self) -> impl Iterator<Item = &'a [u8]> + use<'a> {
        let mut entries = self.0;
        core::iter::from_fn(move || {
            let (entry, rest) = split_entry(entries)?;
            entries = rest;
            Some(entry)
        })
    }

    /// Identificativi dei processori attivabili, compreso quello in uso. Su ARM64 sono i quattro numeri di `MPIDR_EL1`,
    /// uno per byte.
    pub fn iter(&self) -> impl Iterator<Item = u32> + use<'a> {
        const ENABLED: u32 = 1;
        self.entries().filter_map(|entry| {
            let (id, flags) = match (entry[0], entry.len()) {
                (0, 8) => (u32::from(entry[3]), read_u32(entry, 4).ok()?),
                // Formato per identificativi oltre 254.
                (9, 16) => (read_u32(entry, 4).ok()?, read_u32(entry, 8).ok()?),
                // ARM64: il primo dei quattro numeri è separato dagli altri.
                (11, 76..) => {
                    let id = read_u64(entry, 68).ok()?;
                    let id = (id >> 32 & 0xff) << 24 | id & 0xff_ffff;
                    (u32::try_from(id).ok()?, read_u32(entry, 12).ok()?)
                }
                _ => return None,
            };
            (flags & ENABLED != 0).then_some(id)
        })
    }

    /// Parti che ricevono i messaggi dei dispositivi su ARM64. Salta quelle con un indirizzo non valido.
    pub fn message_units(&self) -> impl Iterator<Item = MessageUnit> + use<'a> {
        const UNIT: u8 = 15;
        const ALIGNMENT: u64 = 64 * 1024;
        self.entries().filter_map(|entry| {
            if entry[0] != UNIT {
                return None;
            }
            let start = read_u64(entry, 8).ok()?;
            let is_valid = start != 0
                && start.is_multiple_of(ALIGNMENT)
                && start.checked_add(MessageUnit::LENGTH).is_some();
            is_valid.then_some(MessageUnit {
                id: read_u32(entry, 4).ok()?,
                start,
            })
        })
    }

    /// Registri del controller degli interrupt su ARM64. `None` se manca, se è di una versione precedente alla 3 o se i
    /// registri dei processori sono descritti uno per uno, forma che il kernel non usa ancora.
    #[must_use]
    pub fn interrupt_areas(&self) -> Option<InterruptAreas> {
        const SHARED: u8 = 12;
        const SHARED_LENGTH: u64 = 64 * 1024;
        const PROCESSORS: u8 = 14;
        /// Oltre non c'è alcun computer: ogni processore ne usa al massimo 256 KiB.
        const MAX_LENGTH: u64 = 256 * 1024 * 1024;
        let find = |kind| self.entries().find(|entry| entry[0] == kind);
        let shared = find(SHARED).filter(|entry| matches!(entry.get(20), Some(3 | 4)))?;
        let processors = find(PROCESSORS)?;
        let area = |start: u64, length: u64| {
            let is_valid = start != 0
                && start.is_multiple_of(SHARED_LENGTH)
                && length != 0
                && length.is_multiple_of(SHARED_LENGTH)
                && length <= MAX_LENGTH;
            let end = start.checked_add(length)?;
            is_valid.then_some(start..end)
        };
        Some(InterruptAreas {
            shared: area(read_u64(shared, 8).ok()?, SHARED_LENGTH)?,
            processors: area(
                read_u64(processors, 4).ok()?,
                read_u32(processors, 12).ok()?.into(),
            )?,
        })
    }
}

/// Tabella SRAT: a quale nodo, cioè gruppo di processori e memoria vicini, appartengono processori e aree di memoria.
#[derive(Clone, Copy, Debug)]
pub struct Nodes<'a> {
    entries: &'a [u8],
    /// La prima versione della tabella ha numeri di nodo da 8 bit.
    is_short: bool,
}

impl<'a> Nodes<'a> {
    pub fn parse(table: &Table<'a>) -> Result<Self, AcpiError> {
        const REVISION: usize = 8;
        const FIRST_ENTRY: usize = HEADER_SIZE + 12;
        if &table.signature() != b"SRAT" {
            return Err(AcpiError::Signature);
        }
        let entries = table.0.get(FIRST_ENTRY..).ok_or(AcpiError::Length)?;
        let mut rest = entries;
        while !rest.is_empty() {
            (_, rest) = split_entry(rest).ok_or(AcpiError::Length)?;
        }
        Ok(Self {
            entries,
            is_short: table.0[REVISION] < 2,
        })
    }

    /// Nodo di un processore, dato il suo identificativo. `None` se la tabella non lo elenca.
    #[must_use]
    pub fn node_of(&self, processor: u32) -> Option<u32> {
        const ENABLED: u32 = 1;
        let mut entries = self.entries;
        while let Some((entry, rest)) = split_entry(entries) {
            entries = rest;
            let (id, flags, node) = match (entry[0], entry.len()) {
                (0, 16) => {
                    let high = if self.is_short {
                        [0; 3]
                    } else {
                        [entry[9], entry[10], entry[11]]
                    };
                    let node = u32::from_le_bytes([entry[2], high[0], high[1], high[2]]);
                    (u32::from(entry[3]), read_u32(entry, 4).ok()?, node)
                }
                // Formato per identificativi oltre 254.
                (2, 24) => (
                    read_u32(entry, 8).ok()?,
                    read_u32(entry, 12).ok()?,
                    read_u32(entry, 4).ok()?,
                ),
                _ => continue,
            };
            if id == processor && flags & ENABLED != 0 {
                return Some(node);
            }
        }
        None
    }

    /// Aree di memoria fisica, con il loro nodo. Quelle che non esistono mancano.
    pub fn memory(&self) -> impl Iterator<Item = (Range<u64>, u32)> {
        const ENABLED: u32 = 1;
        let mut entries = self.entries;
        core::iter::from_fn(move || {
            let (entry, rest) = split_entry(entries)?;
            entries = rest;
            Some(entry)
        })
        .filter(|entry| (entry[0], entry.len()) == (1, 40))
        .filter_map(|entry| {
            let is_enabled = read_u32(entry, 28).ok()? & ENABLED != 0;
            let node = read_u32(entry, 2).ok()?;
            let node = if self.is_short { node & 0xff } else { node };
            let (start, length) = (read_u64(entry, 8).ok()?, read_u64(entry, 16).ok()?);
            let end = start.checked_add(length)?;
            is_enabled.then_some((start..end, node))
        })
    }
}

/// Area di memoria con la configurazione dei dispositivi PCI, dalla tabella MCFG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciConfiguration {
    /// Indirizzo fisico corrispondente al bus zero. Ogni bus occupa 1 MiB.
    pub base: u64,
    pub first_bus: u8,
    pub last_bus: u8,
}

impl PciConfiguration {
    /// Legge l'area del segmento zero, l'unico che i computer desktop usano. `None` se manca.
    pub fn parse(table: &Table<'_>) -> Result<Option<Self>, AcpiError> {
        const FIRST_ENTRY: usize = HEADER_SIZE + 8;
        const BUS_SIZE: u64 = 1 << 20;
        if &table.signature() != b"MCFG" {
            return Err(AcpiError::Signature);
        }
        let entries = table.0.get(FIRST_ENTRY..).ok_or(AcpiError::Length)?;
        let Some(entry) = entries
            .as_chunks::<16>()
            .0
            .iter()
            .find(|entry| entry[8..10] == [0, 0])
        else {
            return Ok(None);
        };
        let base = u64::from(read_u32(entry, 0)?) | u64::from(read_u32(entry, 4)?) << 32;
        let [first_bus, last_bus] = [entry[10], entry[11]];
        let end = (u64::from(last_bus) + 1)
            .checked_mul(BUS_SIZE)
            .and_then(|size| base.checked_add(size));
        if first_bus > last_bus || end.is_none() || !base.is_multiple_of(BUS_SIZE) {
            return Err(AcpiError::Unsupported);
        }
        Ok(Some(Self {
            base,
            first_bus,
            last_bus,
        }))
    }
}

/// Separa la prima voce: il primo byte è il tipo, il secondo la lunghezza.
fn split_entry(entries: &[u8]) -> Option<(&[u8], &[u8])> {
    let length = usize::from(*entries.get(1)?);
    if length < 2 {
        return None;
    }
    entries.split_at_checked(length)
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, AcpiError> {
    bytes
        .get(offset..)
        .and_then(|bytes| bytes.first_chunk::<4>())
        .map(|bytes| u32::from_le_bytes(*bytes))
        .ok_or(AcpiError::Length)
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, AcpiError> {
    let low = read_u32(bytes, offset)?;
    let high = read_u32(bytes, offset + 4)?;
    Ok(u64::from(high) << 32 | u64::from(low))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;

    pub(crate) fn table(signature: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::from(*signature);
        bytes.extend((u32::try_from(HEADER_SIZE + body.len()).unwrap()).to_le_bytes());
        bytes.resize(HEADER_SIZE, 0);
        bytes.extend(body);
        fix_sum(&mut bytes);
        bytes
    }

    fn fix_sum(bytes: &mut [u8]) {
        bytes[9] = 0;
        bytes[9] = bytes
            .iter()
            .fold(0_u8, |sum, byte| sum.wrapping_add(*byte))
            .wrapping_neg();
    }

    fn fadt(edit: impl FnOnce(&mut [u8])) -> Result<Option<PowerTimer>, AcpiError> {
        let mut bytes = table(b"FACP", &[0; 244 - HEADER_SIZE]);
        bytes[76..80].copy_from_slice(&0x608_u32.to_le_bytes());
        bytes[91] = 4;
        edit(&mut bytes);
        fix_sum(&mut bytes);
        PowerTimer::parse(&Table::parse(&bytes).unwrap())
    }

    #[test]
    fn altered_tables_are_rejected() {
        let good = table(b"XSDT", &[1; 8]);
        assert!(Table::parse(&good).is_ok());
        assert_eq!(
            Table::parse(&good[..good.len() - 1]).unwrap_err(),
            AcpiError::Length
        );
        assert_eq!(Table::parse(&good[..6]).unwrap_err(), AcpiError::Length);
        for length in [0_u32, 35, u32::MAX] {
            let mut bytes = good.clone();
            bytes[4..8].copy_from_slice(&length.to_le_bytes());
            assert_eq!(Table::parse(&bytes).unwrap_err(), AcpiError::Length);
        }
        let mut bytes = good;
        bytes[40] ^= 1;
        assert_eq!(Table::parse(&bytes).unwrap_err(), AcpiError::Checksum);
    }

    #[test]
    fn arm64_message_units_are_read() {
        let unit = |id: u32, start: u64| {
            let mut entry = Vec::from([15, 20, 0, 0]);
            entry.extend(id.to_le_bytes());
            entry.extend(start.to_le_bytes());
            entry.extend([0; 4]);
            entry
        };
        let mut body = Vec::from([0; 8]);
        for entry in [
            unit(3, 0x808_0000),
            unit(4, 0),
            unit(5, 0x808_0001),
            unit(6, u64::MAX - 0xffff),
            Vec::from([15, 8, 0, 0, 0, 0, 0, 0]),
        ] {
            body.extend(entry);
        }
        let bytes = table(b"APIC", &body);
        let list = Processors::parse(&Table::parse(&bytes).unwrap()).unwrap();
        let expected = MessageUnit {
            id: 3,
            start: 0x808_0000,
        };
        assert_eq!(list.message_units().collect::<Vec<_>>(), [expected]);
    }

    #[test]
    fn arm64_processors_and_interrupt_areas_are_read() {
        let processor = |id: u64, flags: u8| {
            let mut entry = Vec::from([0; 80]);
            entry[..2].copy_from_slice(&[11, 80]);
            entry[12] = flags;
            entry[68..76].copy_from_slice(&id.to_le_bytes());
            entry
        };
        let shared = |version: u8| {
            let mut entry = Vec::from([0; 24]);
            entry[..2].copy_from_slice(&[12, 24]);
            entry[8..16].copy_from_slice(&0x800_0000_u64.to_le_bytes());
            entry[20] = version;
            entry
        };
        let processors = |start: u64, length: u32| {
            let mut entry = Vec::from([14, 16, 0, 0]);
            entry.extend(start.to_le_bytes());
            entry.extend(length.to_le_bytes());
            entry
        };
        let parse = |entries: &[Vec<u8>]| {
            let mut body = Vec::from([0; 8]);
            body.extend(entries.iter().flatten());
            let bytes = table(b"APIC", &body);
            let list = Processors::parse(&Table::parse(&bytes).unwrap()).unwrap();
            (list.iter().collect::<Vec<_>>(), list.interrupt_areas())
        };

        let (ids, areas) = parse(&[
            shared(3),
            processor(0x8000_0000, 1),
            processor(0x12_8003_0201, 1),
            processor(7, 0),
            processors(0x80a_0000, 0xf6_0000),
        ]);
        assert_eq!(ids, [0, 0x1203_0201]);
        let areas = areas.unwrap();
        assert_eq!(areas.shared, 0x800_0000..0x801_0000);
        assert_eq!(areas.processors, 0x80a_0000..0x900_0000);

        // Versione vecchia, parti assenti, indirizzi e lunghezze non validi.
        let good = processors(0x80a_0000, 0x2_0000);
        for entries in [
            &[shared(2), good.clone()][..],
            &[shared(3)],
            &[good],
            &[shared(3), processors(0, 0x2_0000)],
            &[shared(3), processors(0x80a_0001, 0x2_0000)],
            &[shared(3), processors(0x80a_0000, 0)],
            &[shared(3), processors(0x80a_0000, 0xffff_0000)],
            &[shared(3), processors(u64::MAX - 0xffff, 0x2_0000)],
        ] {
            assert_eq!(parse(entries).1, None);
        }
    }

    #[test]
    fn firmware_calls_need_their_flag() {
        let parse = |flags| {
            let mut bytes = table(b"FACP", &[0; 244 - HEADER_SIZE]);
            bytes[129] = flags;
            fix_sum(&mut bytes);
            FirmwareCalls::parse(&Table::parse(&bytes).unwrap()).unwrap()
        };
        assert_eq!(parse(0), None);
        assert_eq!(parse(2), None);
        let calls = |uses_hypervisor| Some(FirmwareCalls { uses_hypervisor });
        assert_eq!(parse(1), calls(false));
        assert_eq!(parse(3), calls(true));
        let short = table(b"FACP", &[0; 116 - HEADER_SIZE]);
        assert_eq!(
            FirmwareCalls::parse(&Table::parse(&short).unwrap()),
            Ok(None)
        );
    }

    #[test]
    fn the_reset_register_must_be_a_port() {
        let parse = |edit: fn(&mut [u8])| {
            let mut bytes = table(b"FACP", &[0; 244 - HEADER_SIZE]);
            bytes[113] = 1 << 2;
            bytes[116] = 1;
            bytes[120..122].copy_from_slice(&0xcf9_u16.to_le_bytes());
            bytes[128] = 6;
            edit(&mut bytes);
            fix_sum(&mut bytes);
            ResetRegister::parse(&Table::parse(&bytes).unwrap())
        };
        let register = ResetRegister {
            port: 0xcf9,
            value: 6,
        };
        assert_eq!(parse(|_| {}), Ok(Some(register)));
        assert_eq!(parse(|bytes| bytes[113] = 0), Ok(None));
        assert_eq!(parse(|bytes| bytes[116] = 0), Ok(None));
        assert_eq!(parse(|bytes| bytes[124] = 1), Err(AcpiError::Unsupported));
        let short = table(b"FACP", &[0; 116 - HEADER_SIZE]);
        let short = Table::parse(&short).unwrap();
        assert_eq!(ResetRegister::parse(&short), Ok(None));
    }

    #[test]
    fn power_off_needs_registers_and_values() {
        let parse = |edit: fn(&mut [u8])| {
            let mut bytes = table(b"FACP", &[0; 244 - HEADER_SIZE]);
            bytes[40..44].copy_from_slice(&0x7f00_1000_u32.to_le_bytes());
            bytes[48] = 0xb2;
            bytes[52] = 2;
            bytes[64..66].copy_from_slice(&0x604_u16.to_le_bytes());
            edit(&mut bytes);
            fix_sum(&mut bytes);
            PowerRegisters::parse(&Table::parse(&bytes).unwrap())
        };
        let registers = parse(|_| {}).unwrap().unwrap();
        assert_eq!(registers.definitions, 0x7f00_1000);
        let extended = |bytes: &mut [u8]| {
            bytes[144] = 1;
            bytes[172] = 1;
            bytes[176..178].copy_from_slice(&0x1804_u16.to_le_bytes());
            bytes[68] = 0x44;
            bytes[48] = 0;
        };
        let other = parse(extended).unwrap().unwrap();
        assert_eq!(other.definitions, 1 << 32);
        assert_eq!((other.ports, other.enable), ([0x1804, 0x44], None));
        assert_eq!(parse(|bytes| bytes[114] = 0x10), Ok(None));
        assert_eq!(
            parse(|bytes| bytes[65] = 0),
            parse(|_| {}).map(|_| Some(PowerRegisters {
                ports: [4, 0],
                ..registers
            }))
        );
        assert_eq!(parse(|bytes| bytes[64..66].fill(0)), Ok(None));
        assert_eq!(parse(|bytes| bytes[66] = 1), Err(AcpiError::Unsupported));
        assert_eq!(parse(|bytes| bytes[176] = 4), Ok(None), "non è una porta");

        let find = |signature: &[u8; 4], code: &[u8]| {
            let bytes = table(signature, code);
            let found = registers.power_off(&Table::parse(&bytes).unwrap());
            found.map(|found| {
                assert_eq!((found.ports, found.enable), ([0x604, 0], Some((0xb2, 2))));
                found.kinds
            })
        };
        // Come in QEMU, poi con altre forme ammesse.
        let zero = b"\x08_S5_\x12\x06\x04\x00\x00\x00\x00";
        assert_eq!(find(b"DSDT", zero), Some([0, 0]));
        assert_eq!(find(b"SSDT", zero), None);
        let longer = b"_S5_\x08\\_S5_\x12\x4a\x00\x02\x0a\x07\x01\xff";
        assert_eq!(find(b"DSDT", longer), Some([7, 1]));
        for wrong in [
            b"\x08_S5_\x12\x06\x01\x00\x00".as_slice(),
            b"\x08_S5_\x12\x06\x04\x0a\x08\x00",
            b"\x08_S5_\x12\x06\x04\x0b\x00\x00",
            b"\x08_S4_\x12\x06\x04\x00\x00",
        ] {
            assert_eq!(find(b"DSDT", wrong), None);
        }
        for length in 0..zero.len() - 2 {
            assert_eq!(find(b"DSDT", &zero[..length]), None);
        }
    }

    #[test]
    fn suspension_needs_its_object_and_the_wake_table() {
        let parse = |edit: fn(&mut [u8])| {
            let mut bytes = table(b"FACP", &[0; 244 - HEADER_SIZE]);
            bytes[36..40].copy_from_slice(&0x7fe_0000_u32.to_le_bytes());
            bytes[40..44].copy_from_slice(&0x7fe_1000_u32.to_le_bytes());
            bytes[56..58].copy_from_slice(&0x600_u16.to_le_bytes());
            bytes[64..66].copy_from_slice(&0x604_u16.to_le_bytes());
            edit(&mut bytes);
            fix_sum(&mut bytes);
            PowerRegisters::parse(&Table::parse(&bytes).unwrap())
                .unwrap()
                .unwrap()
        };
        let registers = parse(|_| {});
        // Come in QEMU, dove precede quello dello spegnimento.
        let both = b"\x08_S3_\x12\x06\x04\x01\x01\x00\x00\x08_S5_\x12\x06\x04\x00\x00\x00\x00";
        let bytes = table(b"DSDT", both);
        let definitions = Table::parse(&bytes).unwrap();
        let sleep = registers.sleep(&definitions).unwrap();
        assert_eq!(sleep.registers.kinds, [1, 1]);
        assert_eq!(
            (sleep.registers.ports, sleep.events),
            ([0x604, 0], [0x600, 0])
        );
        assert_eq!(sleep.wake_table, 0x7fe_0000);
        assert_eq!(registers.power_off(&definitions).unwrap().kinds, [0, 0]);
        assert_eq!(
            parse(|bytes| bytes[36..40].fill(0)).sleep(&definitions),
            None
        );
        let bytes = table(b"DSDT", b"\x08_S5_\x12\x06\x04\x00\x00\x00\x00");
        assert_eq!(registers.sleep(&Table::parse(&bytes).unwrap()), None);

        let mut wake = [0; WAKE_TABLE_SIZE];
        wake[..4].copy_from_slice(b"FACS");
        assert!(!is_wake_table(&wake), "lunghezza errata");
        wake[4] = 64;
        assert!(is_wake_table(&wake));
        assert!(!is_wake_table(&wake[..7]));
        wake[0] = b'X';
        assert!(!is_wake_table(&wake));
    }

    #[test]
    fn root_tables_list_addresses() {
        let body = [1, 0, 0, 0, 2, 0, 0, 0, 0xff];
        let list = |signature| -> Vec<u64> {
            let bytes = table(signature, &body);
            let table = Table::parse(&bytes).unwrap();
            table.addresses().unwrap().collect()
        };
        assert_eq!(list(b"RSDT"), [1, 2]);
        assert_eq!(list(b"XSDT"), [0x2_0000_0001]);
        let bytes = table(b"FACP", &body);
        assert!(Table::parse(&bytes).unwrap().addresses().is_err());
    }

    #[test]
    fn power_timer_is_found() {
        let timer = |port, bits| Ok(Some(PowerTimer { port, bits }));
        assert_eq!(fadt(|_| {}), timer(0x608, 24));
        assert_eq!(fadt(|bytes| bytes[113] = 1), timer(0x608, 32));
        assert_eq!(fadt(|bytes| bytes[114] = 0x10), Ok(None));
        assert_eq!(fadt(|bytes| bytes[91] = 0), Ok(None));
        // Il campo esteso prevale, ma solo se indica una porta.
        assert_eq!(
            fadt(|bytes| bytes[208..216].copy_from_slice(&[1, 32, 0, 3, 8, 0xb0, 0, 0])),
            timer(0xb008, 24)
        );
        assert_eq!(
            fadt(|bytes| bytes[208..216].copy_from_slice(&[0, 32, 0, 3, 8, 0xb0, 0, 0])),
            Err(AcpiError::Unsupported)
        );
        assert_eq!(
            fadt(|bytes| bytes[78] = 1),
            Err(AcpiError::Unsupported),
            "porta oltre 16 bit"
        );
    }

    #[test]
    fn enabled_processors_are_listed() {
        let mut body = Vec::from([0; 8]);
        body.extend([0, 8, 0, 3, 1, 0, 0, 0]);
        body.extend([0, 8, 1, 4, 0, 0, 0, 0]);
        body.extend([1, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        body.extend([9, 16, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        let bytes = table(b"APIC", &body);
        let processors = Processors::parse(&Table::parse(&bytes).unwrap()).unwrap();
        assert_eq!(processors.iter().collect::<Vec<_>>(), [3, 256]);

        // Una voce di lunghezza nulla o tronca bloccherebbe o altererebbe la lettura.
        for entry in [[0, 0], [0, 8]] {
            let mut body = Vec::from([0; 8]);
            body.extend(entry);
            let bytes = table(b"APIC", &body);
            assert!(Processors::parse(&Table::parse(&bytes).unwrap()).is_err());
        }
    }

    #[test]
    fn processors_belong_to_nodes() {
        let mut body = Vec::from([0; 12]);
        body.extend([0, 16, 1, 3, 1, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0]);
        body.extend([0, 16, 7, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        body.extend([1, 40]);
        body.extend([0; 38]);
        body.extend([2, 24, 0, 0, 5, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0]);
        body.extend([0; 8]);
        let mut bytes = table(b"SRAT", &body);
        let node = |bytes: &[u8], processor| {
            let nodes = Nodes::parse(&Table::parse(bytes).unwrap()).unwrap();
            nodes.node_of(processor)
        };
        assert_eq!(node(&bytes, 3), Some(1), "numero da 8 bit");
        bytes[8] = 3;
        fix_sum(&mut bytes);
        assert_eq!(node(&bytes, 3), Some(0x201));
        assert_eq!(node(&bytes, 256), Some(5));
        assert_eq!(node(&bytes, 4), None, "processore disattivato");
        assert_eq!(node(&bytes, 9), None);

        for entry in [[0, 0], [0, 16]] {
            let mut body = Vec::from([0; 12]);
            body.extend(entry);
            let bytes = table(b"SRAT", &body);
            assert!(Nodes::parse(&Table::parse(&bytes).unwrap()).is_err());
        }
    }

    #[test]
    fn memory_belongs_to_nodes() {
        let area = |node: u32, start: u64, length: u64, flags: u32| {
            let mut entry = Vec::from([1, 40]);
            entry.extend(node.to_le_bytes());
            entry.extend([0; 2]);
            entry.extend(start.to_le_bytes());
            entry.extend(length.to_le_bytes());
            entry.extend([0; 4]);
            entry.extend(flags.to_le_bytes());
            entry.extend([0; 8]);
            entry
        };
        let mut body = Vec::from([0; 12]);
        body.extend(area(0x201, 0, 0x8000_0000, 1));
        body.extend([0, 16, 1, 3, 1, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0]);
        body.extend(area(2, 0x9000_0000, 0x1000, 0));
        body.extend(area(3, u64::MAX, 2, 1));
        body.extend(area(4, 0x1_0000_0000, 0x1000, 3));
        let mut bytes = table(b"SRAT", &body);
        let areas = |bytes: &[u8]| {
            let nodes = Nodes::parse(&Table::parse(bytes).unwrap()).unwrap();
            nodes.memory().collect::<Vec<_>>()
        };
        let last = (0x1_0000_0000..0x1_0000_1000, 4);
        assert_eq!(areas(&bytes), [(0..0x8000_0000, 1), last.clone()]);
        bytes[8] = 3;
        fix_sum(&mut bytes);
        assert_eq!(areas(&bytes), [(0..0x8000_0000, 0x201), last]);
    }

    #[test]
    fn pci_configuration_is_checked() {
        let parse = |segment: u8, base: u64, buses: [u8; 2]| {
            let mut body = std::vec![0; 8];
            body.extend(base.to_le_bytes());
            body.extend([segment, 0, buses[0], buses[1], 0, 0, 0, 0]);
            PciConfiguration::parse(&Table::parse(&table(b"MCFG", &body)).unwrap())
        };
        let expected = PciConfiguration {
            base: 0xe000_0000,
            first_bus: 0,
            last_bus: 255,
        };
        assert_eq!(parse(0, 0xe000_0000, [0, 255]), Ok(Some(expected)));
        assert_eq!(parse(1, 0xe000_0000, [0, 255]), Ok(None));
        for (base, buses) in [
            (0xe000_0000, [2, 1]),
            (0xe000_1000, [0, 255]),
            (0xffff_ffff_fff0_0000, [0, 255]),
        ] {
            assert_eq!(parse(0, base, buses), Err(AcpiError::Unsupported));
        }
        let short = table(b"MCFG", &[0; 4]);
        let result = PciConfiguration::parse(&Table::parse(&short).unwrap());
        assert_eq!(result, Err(AcpiError::Length));
    }
}
