//! Lettura di un eseguibile ELF.

use alloc::vec::Vec;
use core::ops::Range;

use crate::{Access, Machine, PAGE, round_up};

const HEADER: usize = 64;
const ENTRY: usize = 56;
const MAX_ENTRIES: usize = 64;
const EXECUTABLE: u16 = 2;
const RELOCATABLE: u16 = 3;
const LOAD: u32 = 1;
const INTERPRETER: u32 = 3;
const ENTRIES: u32 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramError {
    /// Non è un eseguibile ELF valido per questo processore.
    Format,
    /// Una parte sarebbe insieme scrivibile ed eseguibile.
    WritableCode,
    /// Non entra negli indirizzi disponibili.
    Address,
}

/// Parte del file da copiare in memoria. Ciò che supera `file` vale zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub address: u64,
    pub size: u64,
    /// Posizione e fine nel file.
    pub file: Range<u64>,
    pub access: Access,
}

impl Segment {
    /// Pagine che la contengono.
    #[must_use]
    pub fn pages(&self) -> Range<u64> {
        // `parse` ha controllato che la fine arrotondata esista.
        let end = round_up(self.address + self.size).unwrap_or(u64::MAX);
        self.address / PAGE * PAGE..end
    }
}

/// Eseguibile per Linux. Gli indirizzi sono quelli del file: se [`Self::is_movable`] vanno aumentati tutti
/// della stessa quantità.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Executable {
    pub is_movable: bool,
    pub entry: u64,
    /// In ordine di indirizzo, senza pagine in comune.
    pub segments: Vec<Segment>,
    /// Indirizzo e numero delle voci che descrivono le parti: servono alla libreria C.
    pub entries: (u64, u64),
    /// Posizione nel file del nome del programma che carica le librerie dinamiche.
    pub interpreter: Option<Range<u64>>,
}

struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn get<const N: usize>(&self, offset: usize) -> Option<[u8; N]> {
        self.0.get(offset..)?.first_chunk().copied()
    }

    fn short(&self, offset: usize) -> Option<u16> {
        self.get(offset).map(u16::from_le_bytes)
    }

    fn word(&self, offset: usize) -> Option<u32> {
        self.get(offset).map(u32::from_le_bytes)
    }

    fn long(&self, offset: usize) -> Option<u64> {
        self.get(offset).map(u64::from_le_bytes)
    }
}

impl Executable {
    /// Byte iniziali del file che [`Self::parse`] può richiedere, per qualsiasi programma comune.
    pub const HEAD: usize = HEADER + MAX_ENTRIES * ENTRY;

    /// `head` è l'inizio del file, `length` la lunghezza completa. Gli indirizzi devono stare in `limits`,
    /// se il programma non si può spostare.
    pub fn parse(
        head: &[u8],
        length: u64,
        limits: Range<u64>,
        machine: Machine,
    ) -> Result<Self, ProgramError> {
        let mut program = read(head, length, machine).ok_or(ProgramError::Format)??;
        program.segments.sort_by_key(|segment| segment.address);
        let pages = program.pages().ok_or(ProgramError::Format)?;
        let overlaps = program
            .segments
            .windows(2)
            .any(|pair| pair[1].pages().start < pair[0].pages().end);
        if overlaps {
            return Err(ProgramError::Format);
        }
        let fits = if program.is_movable {
            pages.end - pages.start <= limits.end - limits.start
        } else {
            pages.start >= limits.start && pages.end <= limits.end
        };
        if !fits {
            return Err(ProgramError::Address);
        }
        let is_code = |segment: &Segment| {
            segment.access.execute
                && (segment.address..segment.address + segment.size).contains(&program.entry)
        };
        if !program.segments.iter().any(is_code) {
            return Err(ProgramError::Format);
        }
        Ok(program)
    }

    /// Dalla prima all'ultima pagina. `None` senza parti da caricare.
    #[must_use]
    pub fn pages(&self) -> Option<Range<u64>> {
        let first = self.segments.first()?.pages().start;
        Some(first..self.segments.last()?.pages().end)
    }
}

/// `None` se il file è troppo corto o i valori non hanno senso.
fn read(head: &[u8], length: u64, machine: Machine) -> Option<Result<Executable, ProgramError>> {
    let bytes = Bytes(head);
    // ELF a 64 bit, little endian, versione 1.
    let is_known = bytes.get(0)? == *b"\x7fELF\x02\x01\x01" && bytes.short(18)? == machine.elf();
    let kind = bytes.short(16)?;
    if !is_known || ![EXECUTABLE, RELOCATABLE].contains(&kind) {
        return None;
    }
    let entry = bytes.long(24)?;
    let table = usize::try_from(bytes.long(32)?).ok()?;
    let count = usize::from(bytes.short(56)?);
    if usize::from(bytes.short(54)?) != ENTRY || count > MAX_ENTRIES {
        return None;
    }
    let mut segments = Vec::new();
    let mut interpreter = None;
    let mut declared = None;
    for index in 0..count {
        let start = table.checked_add(index * ENTRY)?;
        let word = |offset: usize| bytes.word(start.checked_add(offset)?);
        let long = |offset: usize| bytes.long(start.checked_add(offset)?);
        let (kind, flags) = (word(0)?, word(4)?);
        let (offset, address) = (long(8)?, long(16)?);
        let (stored, size) = (long(32)?, long(40)?);
        let file = offset..offset.checked_add(stored)?;
        match kind {
            LOAD if size == 0 => {}
            LOAD => {
                let access = Access {
                    read: true,
                    write: flags & 2 != 0,
                    execute: flags & 1 != 0,
                };
                if access.is_writable_code() {
                    return Some(Err(ProgramError::WritableCode));
                }
                // Metà degli indirizzi: le somme seguenti non possono uscire dai 64 bit.
                let end = address.checked_add(size)?;
                if stored > size || file.end > length || end > i64::MAX as u64 {
                    return None;
                }
                segments.push(Segment {
                    address,
                    size,
                    file,
                    access,
                });
            }
            INTERPRETER if file.end <= length => interpreter = Some(file),
            INTERPRETER => return None,
            ENTRIES => declared = Some(address),
            _ => {}
        }
    }
    let table = table as u64;
    // Senza un indirizzo dichiarato si cerca la parte che contiene le voci.
    let loaded = segments.iter().find_map(|segment| {
        let end = table.checked_add((count * ENTRY) as u64)?;
        (segment.file.start <= table && end <= segment.file.end)
            .then(|| segment.address + (table - segment.file.start))
    });
    Some(Ok(Executable {
        is_movable: kind == RELOCATABLE,
        entry,
        segments,
        entries: (declared.or(loaded).unwrap_or(0), count as u64),
        interpreter,
    }))
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    const LIMITS: Range<u64> = 0x1_0000..0x100_0000_0000;

    /// Programma con le parti indicate: tipo, permessi, posizione, indirizzo, byte nel file e in memoria.
    fn file(kind: u16, entry: u64, parts: &[[u64; 6]]) -> Vec<u8> {
        let mut data = vec![0; 0x3000];
        data[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
        data[16..18].copy_from_slice(&kind.to_le_bytes());
        data[18] = 62;
        data[24..32].copy_from_slice(&entry.to_le_bytes());
        data[32] = 64;
        data[54] = 56;
        data[56] = parts.len() as u8;
        for (index, part) in parts.iter().enumerate() {
            let [kind, flags, offset, address, stored, size] = *part;
            let start = HEADER + index * ENTRY;
            data[start..start + 8].copy_from_slice(&(kind | flags << 32).to_le_bytes());
            for (position, value) in [(8, offset), (16, address), (32, stored), (40, size)] {
                data[start + position..][..8].copy_from_slice(&value.to_le_bytes());
            }
        }
        data
    }

    fn parse(data: &[u8]) -> Result<Executable, ProgramError> {
        let head = &data[..data.len().min(Executable::HEAD)];
        Executable::parse(head, data.len() as u64, LIMITS, Machine::X86_64)
    }

    const CODE: [u64; 6] = [1, 5, 0, 0x40_0000, 0x1200, 0x1200];
    const DATA: [u64; 6] = [1, 6, 0x1200, 0x40_2200, 0x100, 0x2000];

    #[test]
    fn a_static_program_is_read() {
        let program = parse(&file(2, 0x40_1000, &[DATA, CODE])).unwrap();
        assert!(!program.is_movable && program.interpreter.is_none());
        assert_eq!(program.entries, (0x40_0040, 2));
        assert_eq!(program.pages(), Some(0x40_0000..0x40_5000));
        let [code, data] = &program.segments[..] else {
            panic!("parti: {:?}", program.segments);
        };
        assert!(code.access.execute && !code.access.write);
        assert!(data.access.write && !data.access.execute);
        assert_eq!(
            (data.pages(), data.file.clone()),
            (0x40_2000..0x40_5000, 0x1200..0x1300)
        );

        let dynamic = [CODE, [3, 4, 0x1000, 0, 28, 28], [6, 4, 0, 0x40_0777, 0, 0]];
        let program = parse(&file(2, 0x40_1000, &dynamic)).unwrap();
        assert_eq!(program.interpreter, Some(0x1000..0x101c));
        assert_eq!(program.entries, (0x40_0777, 3));

        let mut movable = CODE;
        movable[3] = 0;
        assert!(parse(&file(3, 0x1000, &[movable])).unwrap().is_movable);
        // Un programma che non si può spostare non può stare lì.
        let fixed = parse(&file(2, 0x1000, &[movable]));
        assert_eq!(fixed, Err(ProgramError::Address));
    }

    #[test]
    fn wrong_programs_are_refused() {
        let change = |index: usize, value: u64| {
            let mut code = CODE;
            code[index] = value;
            parse(&file(2, 0x40_1000, &[code, DATA]))
        };
        assert!(change(0, 1).is_ok());
        assert_eq!(change(1, 7), Err(ProgramError::WritableCode));
        for result in [
            // Senza codice, oltre la fine del file o degli indirizzi, più byte nel file che in memoria.
            change(1, 4),
            change(2, 0x3000),
            change(2, u64::MAX),
            change(3, u64::MAX - 0x1000),
            change(3, i64::MAX as u64),
            change(4, 0x1201),
            // Pagina in comune con la parte successiva.
            change(5, 0x2001),
        ] {
            assert_eq!(result, Err(ProgramError::Format));
        }
        assert_eq!(parse(&file(2, 0, &[])), Err(ProgramError::Format));
        assert_eq!(
            parse(&file(1, 0x40_1000, &[CODE])),
            Err(ProgramError::Format)
        );

        // Di un altro processore.
        let mut foreign = file(2, 0x40_1000, &[CODE]);
        foreign[18] = 183;
        assert_eq!(parse(&foreign), Err(ProgramError::Format));
        let result = Executable::parse(&foreign, 0x3000, LIMITS, Machine::Arm64);
        assert!(result.is_ok());

        // Nessun byte dell'intestazione deve provocare un'interruzione.
        let good = file(2, 0x40_1000, &[CODE, DATA]);
        for index in 0..HEADER + 2 * ENTRY {
            for value in [0, 1, 0x7f, 0x80, 0xff] {
                let mut data = good.clone();
                data[index] = value;
                let _ = parse(&data);
            }
            let _ = parse(&good[..index]);
        }
    }
}
