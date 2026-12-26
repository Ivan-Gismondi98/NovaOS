//! Lettura delle tabelle ACPI.
//!
//! Le tabelle vengono dal firmware, quindi lunghezze, somme e limiti si controllano prima
//! dell'uso. Il crate legge solo byte già disponibili: trovare la memoria giusta spetta al kernel.

#![no_std]
#![forbid(unsafe_code)]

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

impl PowerRegisters {
    /// Restituisce `None` se la macchina non ha i registri, o non li offre su porte di I/O.
    pub fn parse(table: &Table<'_>) -> Result<Option<Self>, AcpiError> {
        const DEFINITIONS: usize = 40;
        const ENABLE_PORT: usize = 48;
        const ENABLE_VALUE: usize = 52;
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
            definitions,
        }))
    }

    /// Cerca i valori nella tabella DSDT. `None` se mancano o non sono costanti.
    ///
    /// La tabella è un programma, che qui non si esegue: si cerca soltanto l'oggetto `_S5_`, che la specifica
    /// ACPI vuole costante.
    #[must_use]
    pub fn power_off(&self, definitions: &Table<'_>) -> Option<PowerOff> {
        if &definitions.signature() != b"DSDT" {
            return None;
        }
        let content = &definitions.0[HEADER_SIZE..];
        let kinds = (0..content.len()).find_map(|start| sleep_kinds(&content[start..]))?;
        Some(PowerOff {
            ports: self.ports,
            kinds,
            enable: self.enable,
        })
    }
}

/// Primi due valori del gruppo `_S5_`, se `code` inizia con la sua definizione.
fn sleep_kinds(code: &[u8]) -> Option<[u8; 2]> {
    const NAME: u8 = 0x08;
    const ROOT: u8 = b'\\';
    const PACKAGE: u8 = 0x12;
    const BYTE: u8 = 0x0a;
    let code = code.strip_prefix(&[NAME])?;
    let code = code.strip_prefix(&[ROOT]).unwrap_or(code);
    let code = code.strip_prefix(b"_S5_")?.strip_prefix(&[PACKAGE])?;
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

    /// Identificativi dei processori attivabili, compreso quello in uso.
    pub fn iter(&self) -> impl Iterator<Item = u32> + use<'a> {
        const ENABLED: u32 = 1;
        let mut entries = self.0;
        core::iter::from_fn(move || {
            let (entry, rest) = split_entry(entries)?;
            entries = rest;
            Some(entry)
        })
        .filter_map(|entry| {
            let (id, flags) = match (entry[0], entry.len()) {
                (0, 8) => (u32::from(entry[3]), read_u32(entry, 4).ok()?),
                // Formato per identificativi oltre 254.
                (9, 16) => (read_u32(entry, 4).ok()?, read_u32(entry, 8).ok()?),
                _ => return None,
            };
            (flags & ENABLED != 0).then_some(id)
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

/// Unità che controlla gli accessi in memoria dei dispositivi, dalla tabella DMAR di Intel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceIsolation<'a> {
    /// Indirizzo fisico dei registri.
    pub registers: u64,
    all_devices: bool,
    scopes: &'a [u8],
}

impl<'a> DeviceIsolation<'a> {
    /// Accetta una sola unità. Con più unità, o se il firmware chiede di lasciare ad alcuni
    /// dispositivi aree di memoria proprie, l'errore è [`AcpiError::Unsupported`].
    pub fn parse(table: &Table<'a>) -> Result<Self, AcpiError> {
        const FIRST_ENTRY: usize = HEADER_SIZE + 12;
        const UNIT: u16 = 0;
        const RESERVED_MEMORY: u16 = 1;
        const ALL_DEVICES: u8 = 1;
        if &table.signature() != b"DMAR" {
            return Err(AcpiError::Signature);
        }
        let mut entries = table.0.get(FIRST_ENTRY..).ok_or(AcpiError::Length)?;
        let mut found = None;
        while !entries.is_empty() {
            let header = read_u32(entries, 0)?;
            let length = (header >> 16) as usize;
            if length < 4 {
                return Err(AcpiError::Length);
            }
            let (entry, rest) = entries.split_at_checked(length).ok_or(AcpiError::Length)?;
            entries = rest;
            match header as u16 {
                UNIT => {
                    let flags = read_u32(entry, 4)?;
                    let registers =
                        u64::from(read_u32(entry, 8)?) | u64::from(read_u32(entry, 12)?) << 32;
                    // La parte alta di `flags` è il segmento PCI.
                    let usable =
                        flags >> 16 == 0 && registers != 0 && registers.is_multiple_of(4096);
                    if !usable || found.is_some() {
                        return Err(AcpiError::Unsupported);
                    }
                    let scopes = &entry[16..];
                    let mut rest = scopes;
                    while !rest.is_empty() {
                        (_, rest) = split_entry(rest).ok_or(AcpiError::Length)?;
                    }
                    found = Some(Self {
                        registers,
                        all_devices: flags as u8 & ALL_DEVICES != 0,
                        scopes,
                    });
                }
                RESERVED_MEMORY => return Err(AcpiError::Unsupported),
                _ => {}
            }
        }
        found.ok_or(AcpiError::Unsupported)
    }

    /// Indica se l'unità controlla la funzione PCI indicata e, se è un collegamento tra bus, tutto
    /// ciò che sta oltre.
    #[must_use]
    pub fn includes(&self, bus: u8, device: u8, function: u8) -> bool {
        const DEVICE: u8 = 1;
        const BRIDGE: u8 = 2;
        let mut scopes = self.scopes;
        let listed = core::iter::from_fn(move || {
            let (scope, rest) = split_entry(scopes)?;
            scopes = rest;
            Some(scope)
        })
        // Ignora i percorsi con più passaggi, più lunghi, che richiedono i numeri dei bus.
        .any(|scope| {
            matches!(scope, [DEVICE | BRIDGE, 8, _, _, _, start, path @ ..]
                if *start == bus && path == [device, function])
        });
        self.all_devices || listed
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

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;

    fn table(signature: &[u8; 4], body: &[u8]) -> Vec<u8> {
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

    #[test]
    fn only_one_isolation_unit_is_accepted() {
        fn unit(flags: u8, segment: u8, registers: u64) -> Vec<u8> {
            let mut bytes = std::vec![0, 0, 16, 0, flags, 0, segment, 0];
            bytes.extend(registers.to_le_bytes());
            bytes
        }
        let parse = |parts: &[Vec<u8>]| {
            let mut body = std::vec![0; 12];
            body.extend(parts.concat());
            let bytes = table(b"DMAR", &body);
            DeviceIsolation::parse(&Table::parse(&bytes).unwrap())
                .map(|unit| (unit.registers, unit.all_devices))
        };
        let good = unit(1, 0, 0xfed9_0000);
        let listed = |scopes: &[u8]| {
            let mut bytes = unit(0, 0, 0xfed9_0000);
            bytes.extend(scopes);
            bytes[2] = bytes.len() as u8;
            bytes
        };
        let other = std::vec![2, 0, 8, 0, 0, 0, 0, 0];
        let expected = Ok((0xfed9_0000, true));
        assert_eq!(parse(core::slice::from_ref(&good)), expected);
        assert_eq!(parse(&[other, good.clone()]), expected);
        let reserved = std::vec![1, 0, 4, 0];
        for parts in [
            &[][..],
            &[good.clone(), good.clone()],
            &[good.clone(), reserved],
            &[unit(1, 1, 0xfed9_0000)],
            &[unit(1, 0, 0xfed9_0010)],
            &[unit(1, 0, 0)],
        ] {
            assert_eq!(parse(parts), Err(AcpiError::Unsupported));
        }
        for part in [
            listed(&[1, 0]),
            listed(&[1, 9, 0, 0, 0, 0, 1, 0]),
            std::vec![0, 0, 0, 0],
            std::vec![0, 0, 99, 0],
            std::vec![0, 0],
        ] {
            assert_eq!(parse(&[part]), Err(AcpiError::Length));
        }
    }

    #[test]
    fn isolated_devices_are_listed() {
        let mut body = std::vec![0; 12];
        // Un controller degli interrupt, un dispositivo, un collegamento e un percorso più lungo.
        let scopes = [
            &[3, 8, 0, 0, 0, 0, 9, 0][..],
            &[1, 8, 0, 0, 0, 0, 2, 1],
            &[2, 8, 0, 0, 0, 0, 1, 0],
            &[1, 10, 0, 0, 0, 0, 4, 0, 5, 0],
        ]
        .concat();
        body.extend([0, 0, 16 + scopes.len() as u8, 0, 0, 0, 0, 0]);
        body.extend(0xfed9_0000_u64.to_le_bytes());
        body.extend(scopes);
        let bytes = table(b"DMAR", &body);
        let unit = DeviceIsolation::parse(&Table::parse(&bytes).unwrap()).unwrap();
        assert!(unit.includes(0, 2, 1) && unit.includes(0, 1, 0));
        for (bus, device, function) in [(0, 9, 0), (0, 2, 0), (1, 2, 1), (0, 4, 0), (0, 5, 0)] {
            assert!(!unit.includes(bus, device, function));
        }
    }
}
