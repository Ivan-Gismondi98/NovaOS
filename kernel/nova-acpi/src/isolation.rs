//! Unità che controlla gli accessi in memoria dei dispositivi: tabella DMAR di Intel e IVRS di AMD.

use crate::{AcpiError, HEADER_SIZE, Table, read_u32, split_entry};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Intel,
    Amd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceIsolation<'a> {
    pub vendor: Vendor,
    /// Indirizzo fisico dei registri.
    pub registers: u64,
    all_devices: bool,
    /// Dispositivi controllati, già verificati da [`Self::parse`].
    scopes: &'a [u8],
}

impl<'a> DeviceIsolation<'a> {
    /// Accetta una sola unità. Con più unità, o se il firmware chiede di lasciare ad alcuni
    /// dispositivi aree di memoria proprie, l'errore è [`AcpiError::Unsupported`].
    pub fn parse(table: &Table<'a>) -> Result<Self, AcpiError> {
        match &table.signature() {
            b"DMAR" => Self::parse_intel(table),
            b"IVRS" => Self::parse_amd(table),
            _ => Err(AcpiError::Signature),
        }
    }

    fn parse_intel(table: &Table<'a>) -> Result<Self, AcpiError> {
        const FIRST_ENTRY: usize = HEADER_SIZE + 12;
        const UNIT: u16 = 0;
        const RESERVED_MEMORY: u16 = 1;
        const ALL_DEVICES: u8 = 1;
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
                        vendor: Vendor::Intel,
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

    /// Il firmware può descrivere la stessa unità più volte, con tipi via via più completi: vale l'ultimo.
    fn parse_amd(table: &Table<'a>) -> Result<Self, AcpiError> {
        /// Tipi che descrivono un'unità, e byte prima dei suoi dispositivi.
        const UNITS: [(u8, usize); 3] = [(0x10, 24), (0x11, 40), (0x40, 40)];
        const RESERVED_MEMORY: core::ops::RangeInclusive<u8> = 0x20..=0x22;
        let mut entries = table.0.get(HEADER_SIZE + 12..).ok_or(AcpiError::Length)?;
        let mut found: Option<(u8, Self)> = None;
        while !entries.is_empty() {
            let header = read_u32(entries, 0)?;
            let (kind, length) = (header as u8, (header >> 16) as usize);
            if length < 4 {
                return Err(AcpiError::Length);
            }
            let (entry, rest) = entries.split_at_checked(length).ok_or(AcpiError::Length)?;
            entries = rest;
            if RESERVED_MEMORY.contains(&kind) {
                return Err(AcpiError::Unsupported);
            }
            let Some((_, start)) = UNITS.iter().find(|(known, _)| *known == kind) else {
                continue;
            };
            let scopes = entry.get(*start..).ok_or(AcpiError::Length)?;
            let registers = u64::from(read_u32(entry, 8)?) | u64::from(read_u32(entry, 12)?) << 32;
            let segment = read_u32(entry, 16)? as u16;
            if segment != 0 || registers == 0 || !registers.is_multiple_of(0x4000) {
                return Err(AcpiError::Unsupported);
            }
            check_amd_devices(scopes)?;
            let unit = Self {
                vendor: Vendor::Amd,
                registers,
                all_devices: false,
                scopes,
            };
            match &found {
                Some((_, other)) if other.registers != registers => {
                    return Err(AcpiError::Unsupported);
                }
                Some((best, _)) if *best >= kind => {}
                _ => found = Some((kind, unit)),
            }
        }
        found.map(|(_, unit)| unit).ok_or(AcpiError::Unsupported)
    }

    /// Indica se l'unità controlla la funzione PCI indicata.
    #[must_use]
    pub fn includes(&self, bus: u8, device: u8, function: u8) -> bool {
        match self.vendor {
            Vendor::Intel => self.all_devices || self.lists(bus, device, function),
            Vendor::Amd => {
                let id =
                    u16::from(bus) << 8 | u16::from(device & 31) << 3 | u16::from(function & 7);
                includes_amd_device(self.scopes, id)
            }
        }
    }

    /// Vero se l'unità che controlla un collegamento tra bus controlla anche tutto ciò che sta oltre.
    #[must_use]
    pub fn includes_children(&self) -> bool {
        self.vendor == Vendor::Intel
    }

    fn lists(&self, bus: u8, device: u8, function: u8) -> bool {
        const DEVICE: u8 = 1;
        const BRIDGE: u8 = 2;
        let mut scopes = self.scopes;
        core::iter::from_fn(move || {
            let (scope, rest) = split_entry(scopes)?;
            scopes = rest;
            Some(scope)
        })
        // Ignora i percorsi con più passaggi, più lunghi, che richiedono i numeri dei bus.
        .any(|scope| {
            matches!(scope, [DEVICE | BRIDGE, 8, _, _, _, start, path @ ..]
                if *start == bus && path == [device, function])
        })
    }
}

/// Tipi delle voci dei dispositivi AMD.
mod amd {
    pub(super) const ALL: u8 = 1;
    pub(super) const ONE: u8 = 2;
    pub(super) const FIRST: u8 = 3;
    pub(super) const LAST: u8 = 4;
    /// Le voci con "alias" indicano dispositivi che si presentano con il numero di un altro.
    pub(super) const ONE_ALIAS: u8 = 0x42;
    pub(super) const FIRST_ALIAS: u8 = 0x43;
    pub(super) const ONE_EXTENDED: u8 = 0x46;
    pub(super) const FIRST_EXTENDED: u8 = 0x47;
    /// Dispositivo senza numero PCI, con un nome di lunghezza variabile.
    pub(super) const NAMED: u8 = 0xf0;
}

/// Separa la prima voce dei dispositivi AMD: tipo, numero del dispositivo e resto.
fn split_amd_entry(entries: &[u8]) -> Option<(u8, u16, &[u8])> {
    let kind = *entries.first()?;
    let length = match kind {
        amd::NAMED => 22 + usize::from(*entries.get(21)?),
        // I due bit alti indicano la lunghezza.
        0..0x80 => 4 << (kind >> 6),
        _ => return None,
    };
    let (entry, rest) = entries.split_at_checked(length)?;
    Some((kind, u16::from_le_bytes([entry[1], entry[2]]), rest))
}

fn check_amd_devices(mut entries: &[u8]) -> Result<(), AcpiError> {
    while !entries.is_empty() {
        (_, _, entries) = split_amd_entry(entries).ok_or(AcpiError::Length)?;
    }
    Ok(())
}

fn includes_amd_device(mut entries: &[u8], id: u16) -> bool {
    let mut is_included = false;
    // Inizio di un intervallo, e se i suoi dispositivi usano il proprio numero.
    let mut range = None;
    while let Some((kind, device, rest)) = split_amd_entry(entries) {
        entries = rest;
        match kind {
            amd::ALL => is_included = true,
            amd::ONE | amd::ONE_EXTENDED if device == id => is_included = true,
            // Avrebbe le regole del dispositivo che finge di essere.
            amd::ONE_ALIAS if device == id => is_included = false,
            amd::FIRST | amd::FIRST_EXTENDED => range = Some((device, true)),
            amd::FIRST_ALIAS => range = Some((device, false)),
            amd::LAST => {
                if let Some((first, is_own)) = range.take()
                    && (first..=device).contains(&id)
                {
                    is_included = is_own;
                }
            }
            _ => {}
        }
    }
    is_included
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;
    use crate::tests::table;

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

    /// Unità AMD con i dispositivi indicati.
    fn amd_unit(kind: u8, segment: u8, registers: u64, devices: &[u8]) -> Vec<u8> {
        let start = if kind == 0x10 { 24 } else { 40 };
        let mut bytes = std::vec![kind, 0, (start + devices.len()) as u8, 0, 2, 0, 0x40, 0];
        bytes.extend(registers.to_le_bytes());
        bytes.extend([segment, 0]);
        bytes.resize(start, 0);
        bytes.extend(devices);
        bytes
    }

    fn ivrs(parts: &[Vec<u8>]) -> Vec<u8> {
        let mut body = std::vec![0; 12];
        body.extend(parts.concat());
        table(b"IVRS", &body)
    }

    #[test]
    fn only_one_amd_unit_is_accepted() {
        const BASE: u64 = 0xfed8_0000;
        const ALL: &[u8] = &[1, 0, 0, 0];
        let parse = |parts: &[Vec<u8>]| {
            let bytes = ivrs(parts);
            DeviceIsolation::parse(&Table::parse(&bytes).unwrap())
                .map(|unit| (unit.vendor, unit.registers, unit.includes(3, 2, 1)))
        };
        let good = amd_unit(0x10, 0, BASE, ALL);
        let expected = Ok((Vendor::Amd, BASE, true));
        assert_eq!(parse(core::slice::from_ref(&good)), expected);
        // Lo stesso tipo di unità, descritto meglio, in qualsiasi ordine.
        let short = amd_unit(0x10, 0, BASE, &[]);
        let long = amd_unit(0x40, 0, BASE, ALL);
        assert_eq!(parse(&[short.clone(), long.clone()]), expected);
        assert_eq!(parse(&[long, short]), expected);
        for parts in [
            &[][..],
            &[good.clone(), amd_unit(0x10, 0, BASE + 0x4000, ALL)],
            &[good.clone(), std::vec![0x21, 0, 4, 0]],
            &[amd_unit(0x10, 1, BASE, ALL)],
            &[amd_unit(0x10, 0, 0, ALL)],
            &[amd_unit(0x10, 0, BASE + 0x1000, ALL)],
        ] {
            assert_eq!(parse(parts), Err(AcpiError::Unsupported));
        }
        for part in [
            amd_unit(0x10, 0, BASE, &[2, 0, 0]),
            amd_unit(0x10, 0, BASE, &[0x42, 0, 0, 0]),
            amd_unit(0x10, 0, BASE, &[0x80, 0, 0, 0]),
            amd_unit(0x40, 0, BASE, &[0xf0; 22]),
            std::vec![0x10, 0, 20, 0],
            std::vec![0x10, 0, 0, 0],
        ] {
            assert!(parse(&[part]).is_err());
        }
    }

    #[test]
    fn amd_devices_are_listed() {
        let named = [&[0xf0][..], &[0; 20], &[3, b'a', b'b', b'c']].concat();
        let devices = [
            // 00:02.1, poi tutto il bus 1, tranne 01:05.0 che si presenta come un altro.
            &[2, 0x11, 0, 0][..],
            &[3, 0, 1, 0],
            &[4, 0xff, 1, 0],
            &[0x42, 0x28, 1, 0, 0, 0, 1, 0],
            &named,
            // Bus 2 dietro un collegamento tradizionale.
            &[0x43, 0, 2, 0, 0, 0x20, 0, 0],
            &[4, 0xff, 2, 0],
            &[0x46, 0x30, 0, 0, 0, 0, 0, 0],
            // Controller degli interrupt.
            &[0x48, 0, 0, 0, 0, 0xa0, 0, 1],
        ]
        .concat();
        let bytes = ivrs(&[amd_unit(0x40, 0, 0xfed8_0000, &devices)]);
        let unit = DeviceIsolation::parse(&Table::parse(&bytes).unwrap()).unwrap();
        assert!(!unit.includes_children());
        for (bus, device, function) in [(0, 2, 1), (1, 0, 0), (1, 31, 7), (0, 6, 0)] {
            assert!(unit.includes(bus, device, function));
        }
        for (bus, device, function) in [(0, 2, 0), (1, 5, 0), (2, 0, 0), (3, 0, 0), (0, 0, 0)] {
            assert!(!unit.includes(bus, device, function));
        }
    }
}
