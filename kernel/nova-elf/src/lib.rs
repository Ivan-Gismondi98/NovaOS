//! Lettura dei programmi in formato ELF.
//!
//! Accetta solo ciò che serve a NOVA OS: programmi a 64 bit per l'architettura per cui è
//! compilato, collegati staticamente e caricabili a qualsiasi indirizzo. Il file può essere ostile, quindi ogni valore si controlla
//! prima dell'uso; nulla viene eseguito o copiato qui.

#![no_std]
#![forbid(unsafe_code)]

use core::ops::Range;

pub const PAGE_SIZE: u64 = 4096;
/// Dimensione massima in memoria di un programma.
pub const MAX_SIZE: u64 = 64 * 1024 * 1024;
const MAX_SEGMENTS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElfError {
    /// Il file finisce prima del previsto o un intervallo ne esce.
    Truncated,
    /// Non è un programma per questa architettura, o non si può spostare.
    Format,
    /// Segmenti non allineati, sovrapposti, in disordine o troppo grandi.
    Segments,
    /// Un segmento è insieme scrivibile ed eseguibile.
    Permissions,
    /// Il punto di ingresso non è in un segmento eseguibile.
    Entry,
    /// Correzione degli indirizzi di tipo non previsto o fuori dal programma.
    Relocation,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Segment<'a> {
    /// Indirizzo rispetto all'inizio del programma, multiplo di una pagina.
    pub address: u64,
    /// Contenuto iniziale; il resto è zero.
    pub data: &'a [u8],
    /// Dimensione in memoria, multipla di una pagina.
    pub size: u64,
    pub write: bool,
    pub execute: bool,
}

/// Programma controllato.
#[derive(Clone, Copy, Debug)]
pub struct Program<'a> {
    pub entry: u64,
    /// Byte occupati dall'indirizzo zero alla fine dell'ultimo segmento.
    pub size: u64,
    segments: [Segment<'a>; MAX_SEGMENTS],
    count: usize,
    relocations: &'a [u8],
    /// Indirizzo assegnato dal linker all'inizio del programma.
    base: u64,
    machine: Machine,
}

/// Processore a cui è destinato un programma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    X86_64,
    Arm64,
}

impl Machine {
    /// Quello per cui è compilato questo codice.
    pub const CURRENT: Self = if cfg!(target_arch = "aarch64") {
        Self::Arm64
    } else {
        Self::X86_64
    };

    const fn number(self) -> u16 {
        match self {
            Self::X86_64 => 62,
            Self::Arm64 => 183,
        }
    }

    /// Correzione che somma l'indirizzo di caricamento.
    const fn relative(self) -> u64 {
        match self {
            Self::X86_64 => 8,
            Self::Arm64 => 1027,
        }
    }
}

const PROGRAM_HEADER: usize = 56;
const RELOCATION: usize = 24;

impl<'a> Program<'a> {
    pub fn parse(file: &'a [u8]) -> Result<Self, ElfError> {
        Self::parse_linked_at(file, 0)
    }

    /// Come [`Self::parse`], per un programma che il linker ha collocato da `base` in poi, come il kernel. I
    /// valori restituiti restano relativi al suo inizio.
    pub fn parse_linked_at(file: &'a [u8], base: u64) -> Result<Self, ElfError> {
        Self::parse_for(file, base, Machine::CURRENT)
    }

    /// Come [`Self::parse_linked_at`], per un processore che può non essere quello in uso. Serve a chi prepara
    /// programmi per un altro computer.
    pub fn parse_for(file: &'a [u8], base: u64, machine: Machine) -> Result<Self, ElfError> {
        const IDENT: &[u8] = b"\x7fELF\x02\x01\x01";
        const POSITION_INDEPENDENT: u16 = 3;
        const LOAD: u32 = 1;
        const DYNAMIC: u32 = 2;
        const INTERPRETER: u32 = 3;

        if !file.starts_with(IDENT)
            || read_u16(file, 16)? != POSITION_INDEPENDENT
            || read_u16(file, 18)? != machine.number()
            || usize::from(read_u16(file, 54)?) != PROGRAM_HEADER
        {
            return Err(ElfError::Format);
        }
        let entry = read_u64(file, 24)?.wrapping_sub(base);
        let count = usize::from(read_u16(file, 56)?);
        let headers = slice(file, read_u64(file, 32)?, (count * PROGRAM_HEADER) as u64)?;

        let mut program = Self {
            entry,
            size: 0,
            segments: [Segment::default(); MAX_SEGMENTS],
            count: 0,
            relocations: &[],
            base,
            machine,
        };
        let mut dynamic = None;
        for header in headers.as_chunks::<PROGRAM_HEADER>().0 {
            match read_u32(header, 0)? {
                LOAD => program.add_segment(file, header)?,
                DYNAMIC => {
                    dynamic = Some(slice(file, read_u64(header, 8)?, read_u64(header, 32)?)?)
                }
                INTERPRETER => return Err(ElfError::Format),
                _ => {}
            }
        }
        if !program
            .segments()
            .any(|segment| segment.execute && range(segment).contains(&entry))
        {
            return Err(ElfError::Entry);
        }
        if let Some(dynamic) = dynamic {
            program.relocations = program.find_relocations(dynamic)?;
            for relocation in program.relocations.as_chunks::<RELOCATION>().0 {
                program.check_relocation(relocation)?;
            }
        }
        Ok(program)
    }

    pub fn segments(&self) -> impl Iterator<Item = &Segment<'a>> {
        self.segments[..self.count].iter()
    }

    /// Correzioni da applicare: alla posizione indicata va scritto, su 8 byte, l'indirizzo di
    /// caricamento più il secondo valore.
    pub fn relocations(&self) -> impl Iterator<Item = (u64, u64)> + use<'a> {
        let base = self.base;
        self.relocations
            .as_chunks::<RELOCATION>()
            .0
            .iter()
            .filter_map(move |entry| {
                let [target, value] = [read_u64(entry, 0).ok()?, read_u64(entry, 16).ok()?];
                Some((target.wrapping_sub(base), value.wrapping_sub(base)))
            })
    }

    fn add_segment(&mut self, file: &'a [u8], header: &[u8]) -> Result<(), ElfError> {
        const EXECUTE: u32 = 1;
        const WRITE: u32 = 2;

        let flags = read_u32(header, 4)?;
        let address = read_u64(header, 16)?;
        let address = address.checked_sub(self.base).ok_or(ElfError::Segments)?;
        let file_size = read_u64(header, 32)?;
        let memory_size = read_u64(header, 40)?;
        if memory_size == 0 {
            return Ok(());
        }
        let data = slice(file, read_u64(header, 8)?, file_size)?;
        let end = address
            .checked_add(memory_size)
            .filter(|end| *end <= MAX_SIZE)
            .ok_or(ElfError::Segments)?
            .next_multiple_of(PAGE_SIZE);
        if !address.is_multiple_of(PAGE_SIZE)
            || address < self.size
            || file_size > memory_size
            || self.count == MAX_SEGMENTS
        {
            return Err(ElfError::Segments);
        }
        let segment = Segment {
            address,
            data,
            size: end - address,
            write: flags & WRITE != 0,
            execute: flags & EXECUTE != 0,
        };
        if segment.write && segment.execute {
            return Err(ElfError::Permissions);
        }
        self.segments[self.count] = segment;
        self.count += 1;
        self.size = end;
        Ok(())
    }

    /// Trova la tabella delle correzioni tramite la sezione dinamica.
    fn find_relocations(&self, dynamic: &[u8]) -> Result<&'a [u8], ElfError> {
        const NEEDED: u64 = 1;
        const TABLE: u64 = 7;
        const TABLE_SIZE: u64 = 8;
        const ENTRY_SIZE: u64 = 9;
        const JUMP_TABLE_SIZE: u64 = 2;
        const OLD_TABLE: u64 = 17;
        const PACKED_TABLE: u64 = 36;

        let (mut address, mut size) = (0, 0);
        for entry in dynamic.as_chunks::<16>().0 {
            let value = read_u64(entry, 8)?;
            match read_u64(entry, 0)? {
                0 => break,
                TABLE => address = value.wrapping_sub(self.base),
                TABLE_SIZE => size = value,
                ENTRY_SIZE if value != RELOCATION as u64 => return Err(ElfError::Relocation),
                NEEDED | JUMP_TABLE_SIZE | OLD_TABLE | PACKED_TABLE => {
                    return Err(ElfError::Relocation);
                }
                _ => {}
            }
        }
        if size == 0 {
            return Ok(&[]);
        }
        if !size.is_multiple_of(RELOCATION as u64) {
            return Err(ElfError::Relocation);
        }
        self.segments()
            .find_map(|segment| {
                let offset = address.checked_sub(segment.address)?;
                slice(segment.data, offset, size).ok()
            })
            .ok_or(ElfError::Relocation)
    }

    fn check_relocation(&self, relocation: &[u8]) -> Result<(), ElfError> {
        let target = read_u64(relocation, 0)?.wrapping_sub(self.base);
        let inside = self.segments().any(|segment| {
            let range = range(segment);
            range.contains(&target) && range.end - target >= 8
        });
        // L'indirizzo risultante non è pericoloso in sé: il programma potrebbe calcolarlo da solo.
        if read_u64(relocation, 8)? != self.machine.relative() || !inside {
            return Err(ElfError::Relocation);
        }
        Ok(())
    }
}

fn range(segment: &Segment<'_>) -> Range<u64> {
    segment.address..segment.address + segment.size
}

fn slice(bytes: &[u8], start: u64, length: u64) -> Result<&[u8], ElfError> {
    let end = start.checked_add(length).ok_or(ElfError::Truncated)?;
    let start = usize::try_from(start).map_err(|_| ElfError::Truncated)?;
    let end = usize::try_from(end).map_err(|_| ElfError::Truncated)?;
    bytes.get(start..end).ok_or(ElfError::Truncated)
}

fn read<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N], ElfError> {
    bytes
        .get(offset..)
        .and_then(|bytes| bytes.first_chunk::<N>())
        .copied()
        .ok_or(ElfError::Truncated)
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, ElfError> {
    read(bytes, offset).map(u16::from_le_bytes)
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, ElfError> {
    read(bytes, offset).map(u32::from_le_bytes)
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, ElfError> {
    read(bytes, offset).map(u64::from_le_bytes)
}

#[cfg(test)]
mod tests;
