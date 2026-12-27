//! Unità che controllano gli accessi in memoria dei dispositivi: tabella DMAR di Intel e IVRS di AMD.
//!
//! Un computer può averne più di una, ognuna per una parte dei dispositivi. Il firmware può inoltre chiedere che
//! alcuni raggiungano sempre certe aree di memoria: per esempio la scheda grafica, quella che sta mostrando.

use core::ops::{Range, RangeInclusive};

use crate::{AcpiError, HEADER_SIZE, Table, read_u32, split_entry};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Intel,
    Amd,
}

/// Funzione PCI: bus, dispositivo e funzione.
pub type Function = (u8, u8, u8);

/// Unità del computer, tutte dello stesso produttore, e aree riservate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceIsolation<'a> {
    pub vendor: Vendor,
    /// Tipo delle voci che descrivono le unità.
    unit_kind: u16,
    /// Voci già verificate da [`Self::parse`].
    entries: &'a [u8],
}

#[derive(Clone, Copy)]
struct Unit<'a> {
    registers: u64,
    /// Controlla tutti i dispositivi che nessun'altra indica. Solo Intel.
    has_others: bool,
    scopes: &'a [u8],
}

/// Area che alcuni dispositivi devono sempre raggiungere.
struct Reserved<'a> {
    range: Range<u64>,
    devices: ReservedFor<'a>,
}

enum ReservedFor<'a> {
    Scopes(&'a [u8]),
    Ids(RangeInclusive<u16>),
}

mod intel {
    pub(super) const UNIT: u16 = 0;
    pub(super) const RESERVED_MEMORY: u16 = 1;
    pub(super) const DEVICE: u8 = 1;
    pub(super) const BRIDGE: u8 = 2;
}

/// Tipi delle voci dei dispositivi AMD.
mod amd {
    use core::ops::RangeInclusive;

    /// Tipi che descrivono un'unità, via via più completi.
    pub(super) const UNITS: [u16; 3] = [0x10, 0x11, 0x40];
    pub(super) const RESERVED_MEMORY: RangeInclusive<u16> = 0x20..=0x22;
    pub(super) const RESERVED_FOR_ONE: u16 = 0x21;
    pub(super) const RESERVED_FOR_SOME: u16 = 0x22;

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

impl<'a> DeviceIsolation<'a> {
    /// Controlla tutte le voci. L'errore è [`AcpiError::Unsupported`] se manca un'unità o se una parte del computer
    /// resterebbe fuori controllo.
    pub fn parse(table: &Table<'a>) -> Result<Self, AcpiError> {
        let vendor = match &table.signature() {
            b"DMAR" => Vendor::Intel,
            b"IVRS" => Vendor::Amd,
            _ => return Err(AcpiError::Signature),
        };
        let entries = table.0.get(HEADER_SIZE + 12..).ok_or(AcpiError::Length)?;
        let mut unit_kind = None;
        let mut rest = entries;
        while !rest.is_empty() {
            let kind;
            (kind, _, rest) = split_block(vendor, rest)?;
            let is_unit = match vendor {
                Vendor::Intel => kind == intel::UNIT,
                Vendor::Amd => amd::UNITS.contains(&kind),
            };
            // Il firmware AMD può descrivere le stesse unità più volte: vale il tipo più completo.
            if is_unit && unit_kind < Some(kind) {
                unit_kind = Some(kind);
            }
        }
        let isolation = Self {
            vendor,
            unit_kind: unit_kind.ok_or(AcpiError::Unsupported)?,
            entries,
        };
        for (kind, entry) in isolation.blocks() {
            if kind == isolation.unit_kind {
                isolation.parse_unit(entry)?;
            }
            isolation.parse_reserved(kind, entry)?;
        }
        let mut units = isolation.units();
        while let Some(unit) = units.next() {
            if units.clone().any(|other| other.registers == unit.registers) {
                return Err(AcpiError::Unsupported);
            }
        }
        Ok(isolation)
    }

    /// Indirizzo fisico dei registri di ogni unità. La posizione è quella di [`Self::unit_of`].
    pub fn registers(&self) -> impl Iterator<Item = u64> {
        self.units().map(|unit| unit.registers)
    }

    /// Unità che controlla un dispositivo. `path` inizia dal dispositivo e prosegue con i collegamenti tra bus da cui
    /// dipende; `secondary` indica il bus oltre un collegamento.
    pub fn unit_of(
        &self,
        path: &[Function],
        secondary: impl Fn(Function) -> Option<u8>,
    ) -> Option<usize> {
        match self.vendor {
            Vendor::Intel => path
                .iter()
                .find_map(|function| {
                    self.units()
                        .position(|unit| includes(unit.scopes, *function, &secondary))
                })
                .or_else(|| self.units().position(|unit| unit.has_others)),
            Vendor::Amd => {
                let id = number(*path.first()?);
                self.units()
                    .position(|unit| includes_amd_device(unit.scopes, id))
            }
        }
    }

    /// Aree che il dispositivo deve sempre raggiungere. Gli argomenti sono quelli di [`Self::unit_of`].
    pub fn reserved_for(
        &self,
        path: &[Function],
        secondary: impl Fn(Function) -> Option<u8>,
    ) -> impl Iterator<Item = Range<u64>> {
        self.blocks()
            .filter_map(|(kind, entry)| self.parse_reserved(kind, entry).ok()?)
            .filter(move |area| match &area.devices {
                ReservedFor::Scopes(scopes) => {
                    let mut path = path.iter();
                    path.any(|function| includes(scopes, *function, &secondary))
                }
                ReservedFor::Ids(ids) => {
                    let mut path = path.first().into_iter();
                    path.any(|function| ids.contains(&number(*function)))
                }
            })
            .map(|area| area.range)
    }

    /// Tipo e contenuto di ogni voce, fino alla prima errata.
    fn blocks(&self) -> impl Iterator<Item = (u16, &'a [u8])> + Clone + use<'a> {
        let (vendor, mut rest) = (self.vendor, self.entries);
        core::iter::from_fn(move || {
            let (kind, entry, others) = split_block(vendor, rest).ok()?;
            rest = others;
            Some((kind, entry))
        })
    }

    fn units(&self) -> impl Iterator<Item = Unit<'a>> + Clone + use<'a> {
        let isolation = *self;
        self.blocks()
            .filter(move |(kind, _)| *kind == isolation.unit_kind)
            .filter_map(move |(_, entry)| isolation.parse_unit(entry).ok())
    }

    fn parse_unit(&self, entry: &'a [u8]) -> Result<Unit<'a>, AcpiError> {
        const HAS_OTHERS: u8 = 1;
        let registers = read_u64(entry, 8)?;
        let (segment, start, alignment) = match self.vendor {
            Vendor::Intel => (read_u32(entry, 4)? >> 16, 16, 0x1000),
            Vendor::Amd if self.unit_kind == amd::UNITS[0] => {
                (read_u32(entry, 16)? & 0xffff, 24, 0x4000)
            }
            Vendor::Amd => (read_u32(entry, 16)? & 0xffff, 40, 0x4000),
        };
        if segment != 0 || registers == 0 || !registers.is_multiple_of(alignment) {
            return Err(AcpiError::Unsupported);
        }
        let scopes = entry.get(start..).ok_or(AcpiError::Length)?;
        match self.vendor {
            Vendor::Intel => check_scopes(scopes)?,
            Vendor::Amd => check_amd_devices(scopes)?,
        }
        Ok(Unit {
            registers,
            has_others: self.vendor == Vendor::Intel && entry[4] & HAS_OTHERS != 0,
            scopes,
        })
    }

    /// `None` se la voce descrive altro.
    fn parse_reserved(
        &self,
        kind: u16,
        entry: &'a [u8],
    ) -> Result<Option<Reserved<'a>>, AcpiError> {
        let (start, end, devices) = match self.vendor {
            Vendor::Intel if kind == intel::RESERVED_MEMORY => {
                if read_u32(entry, 4)? >> 16 != 0 {
                    return Err(AcpiError::Unsupported);
                }
                let scopes = entry.get(24..).ok_or(AcpiError::Length)?;
                check_scopes(scopes)?;
                // Il secondo valore è l'ultimo byte.
                let end = read_u64(entry, 16)?.checked_add(1);
                (read_u64(entry, 8)?, end, ReservedFor::Scopes(scopes))
            }
            Vendor::Amd if amd::RESERVED_MEMORY.contains(&kind) => {
                let first = (read_u32(entry, 4)? & 0xffff) as u16;
                let last = (read_u32(entry, 4)? >> 16) as u16;
                let ids = match kind {
                    amd::RESERVED_FOR_ONE => first..=first,
                    amd::RESERVED_FOR_SOME => first..=last,
                    _ => 0..=u16::MAX,
                };
                let start = read_u64(entry, 16)?;
                let end = start.checked_add(read_u64(entry, 24)?);
                (start, end, ReservedFor::Ids(ids))
            }
            _ => return Ok(None),
        };
        let range = start..end.ok_or(AcpiError::Unsupported)?;
        let is_whole = (range.start | range.end).is_multiple_of(4096);
        if range.is_empty() || !is_whole {
            return Err(AcpiError::Unsupported);
        }
        Ok(Some(Reserved { range, devices }))
    }
}

fn number((bus, device, function): Function) -> u16 {
    u16::from(bus) << 8 | u16::from(device & 31) << 3 | u16::from(function & 7)
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, AcpiError> {
    let [low, high] = [read_u32(bytes, offset)?, read_u32(bytes, offset + 4)?];
    Ok(u64::from(high) << 32 | u64::from(low))
}

/// Separa la prima voce della tabella: tipo, contenuto e resto.
fn split_block(vendor: Vendor, entries: &[u8]) -> Result<(u16, &[u8], &[u8]), AcpiError> {
    let header = read_u32(entries, 0)?;
    let length = (header >> 16) as usize;
    if length < 4 {
        return Err(AcpiError::Length);
    }
    let (entry, rest) = entries.split_at_checked(length).ok_or(AcpiError::Length)?;
    let kind = match vendor {
        Vendor::Intel => header as u16,
        // Il secondo byte contiene altre indicazioni.
        Vendor::Amd => u16::from(header as u8),
    };
    Ok((kind, entry, rest))
}

fn check_scopes(mut scopes: &[u8]) -> Result<(), AcpiError> {
    while !scopes.is_empty() {
        (_, scopes) = split_entry(scopes).ok_or(AcpiError::Length)?;
    }
    Ok(())
}

/// Indica se l'elenco Intel comprende la funzione, che può essere un collegamento: allora comprende anche ciò che sta
/// oltre.
fn includes(
    mut scopes: &[u8],
    function: Function,
    secondary: &impl Fn(Function) -> Option<u8>,
) -> bool {
    core::iter::from_fn(move || {
        let (scope, rest) = split_entry(scopes)?;
        scopes = rest;
        Some(scope)
    })
    .any(|scope| {
        let [intel::DEVICE | intel::BRIDGE, _, _, _, _, bus, path @ ..] = scope else {
            return false;
        };
        // Un percorso con più passaggi attraversa altri collegamenti.
        let (steps, _) = path.as_chunks::<2>();
        let mut bus = Some(*bus);
        let mut found = None;
        for [device, step] in steps {
            let Some(from) = bus else {
                // Il collegamento manca, e con esso il dispositivo.
                return false;
            };
            let here = (from, *device, *step);
            found = Some(here);
            bus = secondary(here);
        }
        found == Some(function)
    })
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

    /// Senza altri collegamenti tra bus.
    fn alone(_: Function) -> Option<u8> {
        None
    }

    fn intel_unit(flags: u8, segment: u8, registers: u64, scopes: &[u8]) -> Vec<u8> {
        let mut bytes = std::vec![0, 0, 16 + scopes.len() as u8, 0, flags, 0, segment, 0];
        bytes.extend(registers.to_le_bytes());
        bytes.extend(scopes);
        bytes
    }

    fn intel_reserved(start: u64, last: u64, scopes: &[u8]) -> Vec<u8> {
        let mut bytes = std::vec![1, 0, 24 + scopes.len() as u8, 0, 0, 0, 0, 0];
        bytes.extend(start.to_le_bytes());
        bytes.extend(last.to_le_bytes());
        bytes.extend(scopes);
        bytes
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

    fn amd_reserved(kind: u8, first: u16, last: u16, start: u64, length: u64) -> Vec<u8> {
        let mut bytes = std::vec![kind, 7, 32, 0];
        bytes.extend(first.to_le_bytes());
        bytes.extend(last.to_le_bytes());
        bytes.extend([0; 8]);
        bytes.extend(start.to_le_bytes());
        bytes.extend(length.to_le_bytes());
        bytes
    }

    fn whole(signature: &[u8; 4], parts: &[Vec<u8>]) -> Vec<u8> {
        let mut body = std::vec![0; 12];
        body.extend(parts.concat());
        table(signature, &body)
    }

    fn registers(signature: &[u8; 4], parts: &[Vec<u8>]) -> Result<Vec<u64>, AcpiError> {
        let bytes = whole(signature, parts);
        let isolation = DeviceIsolation::parse(&Table::parse(&bytes).unwrap())?;
        Ok(isolation.registers().collect())
    }

    #[test]
    fn intel_tables_are_checked() {
        const BASE: u64 = 0xfed9_0000;
        let good = intel_unit(1, 0, BASE, &[]);
        let other = std::vec![2, 0, 8, 0, 0, 0, 0, 0];
        let parse = |parts: &[Vec<u8>]| registers(b"DMAR", parts);
        assert_eq!(parse(core::slice::from_ref(&good)), Ok(std::vec![BASE]));
        let two = [other, intel_unit(0, 0, BASE + 0x1000, &[]), good.clone()];
        assert_eq!(parse(&two), Ok(std::vec![BASE + 0x1000, BASE]));
        for parts in [
            &[][..],
            // Due volte gli stessi registri.
            &[good.clone(), good.clone()],
            &[intel_unit(1, 1, BASE, &[])],
            &[intel_unit(1, 0, BASE + 0x10, &[])],
            &[intel_unit(1, 0, 0, &[])],
            // Aree vuote, incomplete o senza fine.
            &[good.clone(), intel_reserved(0x2000, 0x1fff, &[])],
            &[good.clone(), intel_reserved(0x2000, 0x2ffe, &[])],
            &[good.clone(), intel_reserved(0x2000, u64::MAX, &[])],
        ] {
            assert_eq!(parse(parts), Err(AcpiError::Unsupported));
        }
        for part in [
            intel_unit(0, 0, BASE, &[1, 0]),
            intel_unit(0, 0, BASE, &[1, 9, 0, 0, 0, 0, 1, 0]),
            std::vec![1, 0, 4, 0],
            std::vec![0, 0, 0, 0],
            std::vec![0, 0, 99, 0],
            std::vec![0, 0],
        ] {
            let result = parse(&[good.clone(), part]);
            assert_eq!(result, Err(AcpiError::Length));
        }
    }

    /// Come un portatile: la scheda grafica ha la propria unità e un'area riservata, il resto ne ha un'altra.
    #[test]
    fn every_intel_device_has_its_unit() {
        const GRAPHICS: &[u8] = &[1, 8, 0, 0, 0, 0, 2, 0];
        let scopes = [
            GRAPHICS,
            // Un collegamento, e un dispositivo oltre un altro collegamento.
            &[2, 8, 0, 0, 0, 0, 1, 0],
            &[1, 10, 0, 0, 0, 0, 4, 0, 5, 0],
            // Un collegamento che non c'è.
            &[1, 10, 0, 0, 0, 0, 9, 0, 5, 0],
            // Un controller degli interrupt.
            &[3, 8, 0, 0, 0, 0, 7, 0],
        ]
        .concat();
        let bytes = whole(
            b"DMAR",
            &[
                intel_unit(0, 0, 0xfed9_0000, &scopes),
                intel_unit(1, 0, 0xfed9_1000, &[]),
                intel_reserved(0x8000_0000, 0x803f_ffff, GRAPHICS),
            ],
        );
        let isolation = DeviceIsolation::parse(&Table::parse(&bytes).unwrap()).unwrap();
        let secondary = |function| match function {
            (0, 1, 0) => Some(1),
            (0, 4, 0) => Some(2),
            _ => None,
        };
        let unit = |path: &[Function]| isolation.unit_of(path, secondary);
        assert_eq!(unit(&[(0, 2, 0)]), Some(0));
        assert_eq!(unit(&[(1, 0, 0), (0, 1, 0)]), Some(0));
        assert_eq!(unit(&[(2, 5, 0), (0, 4, 0)]), Some(0));
        assert_eq!(unit(&[(2, 6, 0), (0, 4, 0)]), Some(1));
        for function in [(0, 2, 1), (0, 4, 0), (0, 5, 0), (0, 7, 0), (0, 9, 0)] {
            assert_eq!(unit(&[function]), Some(1));
        }
        let areas = |path: &[Function]| {
            isolation
                .reserved_for(path, secondary)
                .map(|area| (area.start, area.end))
                .collect::<Vec<_>>()
        };
        assert_eq!(areas(&[(0, 2, 0)]), [(0x8000_0000, 0x8040_0000)]);
        assert!(areas(&[(0, 3, 0)]).is_empty());

        // Senza un'unità per tutti gli altri, qualcuno resta fuori.
        let bytes = whole(b"DMAR", &[intel_unit(0, 0, 0xfed9_0000, GRAPHICS)]);
        let isolation = DeviceIsolation::parse(&Table::parse(&bytes).unwrap()).unwrap();
        assert_eq!(isolation.unit_of(&[(0, 3, 0)], alone), None);
    }

    #[test]
    fn amd_tables_are_checked() {
        const BASE: u64 = 0xfed8_0000;
        const ALL: &[u8] = &[1, 0, 0, 0];
        let parse = |parts: &[Vec<u8>]| registers(b"IVRS", parts);
        let good = amd_unit(0x10, 0, BASE, ALL);
        assert_eq!(parse(core::slice::from_ref(&good)), Ok(std::vec![BASE]));
        let two = [good.clone(), amd_unit(0x10, 0, BASE + 0x4000, ALL)];
        assert_eq!(parse(&two), Ok(std::vec![BASE, BASE + 0x4000]));
        // Le stesse unità, descritte meglio, in qualsiasi ordine.
        let long = amd_unit(0x40, 0, BASE, ALL);
        assert_eq!(parse(&[good.clone(), long.clone()]), Ok(std::vec![BASE]));
        assert_eq!(parse(&[long, good.clone()]), Ok(std::vec![BASE]));
        for parts in [
            &[][..],
            &[good.clone(), good.clone()],
            &[amd_unit(0x10, 1, BASE, ALL)],
            &[amd_unit(0x10, 0, 0, ALL)],
            &[amd_unit(0x10, 0, BASE + 0x1000, ALL)],
            &[good.clone(), amd_reserved(0x21, 8, 0, 0x1000, 0x10)],
            &[good.clone(), amd_reserved(0x21, 8, 0, 0x1000, 0)],
        ] {
            assert_eq!(parse(parts), Err(AcpiError::Unsupported));
        }
        for part in [
            amd_unit(0x10, 0, BASE, &[2, 0, 0]),
            amd_unit(0x10, 0, BASE, &[0x42, 0, 0, 0]),
            amd_unit(0x10, 0, BASE, &[0x80, 0, 0, 0]),
            std::vec![0x10, 0, 20, 0],
            std::vec![0x10, 0, 0, 0],
            std::vec![0x21, 0, 4, 0],
        ] {
            assert!(parse(&[good.clone(), part]).is_err());
        }
        assert!(parse(&[amd_unit(0x40, 0, BASE, &[0xf0; 22])]).is_err());
    }

    #[test]
    fn every_amd_device_has_its_unit() {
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
        let bytes = whole(
            b"IVRS",
            &[
                amd_unit(0x40, 0, 0xfed8_0000, &devices),
                amd_unit(0x40, 0, 0xfed8_4000, &[2, 0, 3, 0]),
                amd_reserved(0x21, 0x11, 0, 0x5000, 0x2000),
                amd_reserved(0x22, 0x100, 0x1ff, 0x9000, 0x1000),
            ],
        );
        let isolation = DeviceIsolation::parse(&Table::parse(&bytes).unwrap()).unwrap();
        let unit = |function| isolation.unit_of(&[function], alone);
        for function in [(0, 2, 1), (1, 0, 0), (1, 31, 7), (0, 6, 0)] {
            assert_eq!(unit(function), Some(0));
        }
        assert_eq!(unit((3, 0, 0)), Some(1));
        for function in [(0, 2, 0), (1, 5, 0), (2, 0, 0), (0, 0, 0)] {
            assert_eq!(unit(function), None);
        }
        // Un collegamento non comprende ciò che sta oltre.
        assert_eq!(isolation.unit_of(&[(4, 0, 0), (0, 2, 1)], alone), None);
        let areas = |function| {
            isolation
                .reserved_for(&[function], alone)
                .map(|area| (area.start, area.end))
                .collect::<Vec<_>>()
        };
        assert_eq!(areas((0, 2, 1)), [(0x5000, 0x7000)]);
        assert_eq!(areas((1, 3, 0)), [(0x9000, 0xa000)]);
        assert!(areas((0, 3, 0)).is_empty());
    }
}
