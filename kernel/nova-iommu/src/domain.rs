use crate::ADDRESS;

const PAGE_SIZE: u64 = 4096;
const ENTRIES: u64 = 512;
const LARGE_PAGE_SIZE: u64 = PAGE_SIZE * ENTRIES;

/// Come l'unità legge le voci delle tabelle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Intel,
    Amd,
    /// Tabelle del primo stadio, uguali a quelle dei processori ARM64.
    Arm,
}

impl Format {
    const INTEL_READ: u64 = 1;
    const INTEL_WRITE: u64 = 2;
    /// La voce, al secondo livello, descrive direttamente 2 MiB.
    const INTEL_LARGE: u64 = 1 << 7;
    const AMD_PRESENT: u64 = 1;
    /// Livello della tabella successiva. Zero se la voce descrive una pagina.
    const AMD_NEXT: u32 = 9;
    /// Il dispositivo vede sempre la cache del processore.
    const AMD_COHERENT: u64 = 1 << 60;
    const AMD_READ: u64 = 1 << 61;
    const AMD_WRITE: u64 = 1 << 62;
    const ARM_PRESENT: u64 = 1;
    /// Tabella, oppure pagina all'ultimo livello. Senza, la voce descrive direttamente 2 MiB.
    const ARM_TABLE_OR_PAGE: u64 = 1 << 1;
    /// Registri di un dispositivo invece di memoria: vedere [`crate::smmu::ATTRIBUTES`].
    const ARM_REGISTERS: u64 = 1 << 2;
    const ARM_READ_ONLY: u64 = 1 << 7;
    /// Accesso consentito ai dispositivi, che non hanno i privilegi del kernel; memoria condivisa con la cache dei
    /// processori; voce già usata; nessuna istruzione eseguibile.
    const ARM_PAGE: u64 = 1 << 6 | 0b11 << 8 | 1 << 10 | 1 << 53 | 1 << 54;

    /// Voce che indica una tabella del livello indicato.
    fn table(self, address: u64, level: u32) -> u64 {
        address
            | match self {
                Self::Intel => Self::INTEL_READ | Self::INTEL_WRITE,
                Self::Amd => {
                    let next = u64::from(level) << Self::AMD_NEXT;
                    Self::AMD_PRESENT | next | Self::AMD_READ | Self::AMD_WRITE
                }
                Self::Arm => Self::ARM_PRESENT | Self::ARM_TABLE_OR_PAGE,
            }
    }

    /// Voce che descrive una pagina: da 2 MiB al secondo livello, da 4 KiB al primo.
    fn page(self, address: u64, level: u32, write: bool) -> u64 {
        if self == Self::Arm {
            let is_page = if level == 1 {
                Self::ARM_TABLE_OR_PAGE
            } else {
                0
            };
            let access = if write { 0 } else { Self::ARM_READ_ONLY };
            return address | Self::ARM_PRESENT | is_page | Self::ARM_PAGE | access;
        }
        let [read_bit, write_bit, others] = match self {
            Self::Intel if level > 1 => [Self::INTEL_READ, Self::INTEL_WRITE, Self::INTEL_LARGE],
            Self::Intel => [Self::INTEL_READ, Self::INTEL_WRITE, 0],
            _ => {
                let others = Self::AMD_PRESENT | Self::AMD_COHERENT;
                [Self::AMD_READ, Self::AMD_WRITE, others]
            }
        };
        address | others | read_bit | if write { write_bit } else { 0 }
    }

    fn is_present(self, value: u64) -> bool {
        let mask = match self {
            Self::Intel => Self::INTEL_READ | Self::INTEL_WRITE,
            Self::Amd => Self::AMD_PRESENT,
            Self::Arm => Self::ARM_PRESENT,
        };
        value & mask != 0
    }

    /// Vero se una voce presente descrive una pagina, e non una tabella.
    fn is_page(self, value: u64, level: u32) -> bool {
        level == 1
            || match self {
                Self::Intel => value & Self::INTEL_LARGE != 0,
                Self::Amd => value >> Self::AMD_NEXT & 7 == 0,
                Self::Arm => value & Self::ARM_TABLE_OR_PAGE == 0,
            }
    }
}

/// Memoria in cui stanno le tabelle, indicata con indirizzi fisici.
pub trait Tables {
    /// Pagina azzerata, o `None` se la memoria è esaurita.
    fn allocate(&mut self) -> Option<u64>;
    fn release(&mut self, page: u64);
    fn read(&self, address: u64) -> u64;
    /// La scrittura deve essere visibile anche all'unità.
    fn write(&mut self, address: u64, value: u64);
}

/// La memoria per le tabelle è esaurita, oppure l'indirizzo non è rappresentabile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

/// Memoria che un dispositivo può raggiungere. Gli indirizzi del dispositivo coincidono con quelli
/// fisici, ma solo quelli aggiunti con [`Self::allow`] sono validi.
#[derive(Debug)]
pub struct Domain {
    root: u64,
    format: Format,
    levels: u32,
    has_large_pages: bool,
}

impl Domain {
    /// Crea un dominio vuoto. `has_large_pages` indica se l'unità accetta pagine da 2 MiB.
    pub fn new(
        format: Format,
        levels: u32,
        has_large_pages: bool,
        tables: &mut impl Tables,
    ) -> Result<Self, Full> {
        assert!(matches!(levels, 3 | 4), "livelli non previsti");
        let root = tables.allocate().ok_or(Full)?;
        Ok(Self {
            root,
            format,
            levels,
            has_large_pages,
        })
    }

    #[must_use]
    pub fn root(&self) -> u64 {
        self.root
    }

    #[must_use]
    pub fn levels(&self) -> u32 {
        self.levels
    }

    /// Consente la lettura di `length` byte e, con `write`, anche la scrittura. Inizio e lunghezza sono multipli di una pagina.
    ///
    /// In caso di errore una parte può restare accessibile: il chiamante deve eliminare il dominio
    /// prima di riutilizzare quella memoria.
    pub fn allow(
        &self,
        start: u64,
        length: u64,
        write: bool,
        tables: &mut impl Tables,
    ) -> Result<(), Full> {
        let format = self.format;
        let limit = 1 << (12 + 9 * self.levels);
        let end = start.checked_add(length).ok_or(Full)?;
        if end > limit || !(start | length).is_multiple_of(PAGE_SIZE) {
            return Err(Full);
        }
        let mut page = start;
        'pages: while page < end {
            let is_large = self.has_large_pages
                && page.is_multiple_of(LARGE_PAGE_SIZE)
                && end - page >= LARGE_PAGE_SIZE;
            let mut table = self.root;
            for level in (2..=self.levels).rev() {
                let entry = entry(table, page, level);
                let value = tables.read(entry);
                // Una tabella rimasta da pagine piccole si continua a usare.
                if level == 2 && is_large && !format.is_present(value) {
                    tables.write(entry, format.page(page, level, write));
                    page += LARGE_PAGE_SIZE;
                    continue 'pages;
                }
                table = if format.is_present(value) {
                    value & ADDRESS
                } else {
                    let next = tables.allocate().ok_or(Full)?;
                    tables.write(entry, format.table(next, level - 1));
                    next
                };
            }
            tables.write(entry(table, page, 1), format.page(page, 1, write));
            page += PAGE_SIZE;
        }
        Ok(())
    }

    /// Consente di scrivere in una pagina di registri, dove i dispositivi inviano gli interrupt.
    ///
    /// # Panics
    ///
    /// Se il formato non è [`Format::Arm`]: le altre unità trattano gli interrupt a parte.
    pub fn allow_registers(&self, page: u64, tables: &mut impl Tables) -> Result<(), Full> {
        assert!(self.format == Format::Arm, "formato senza registri");
        self.allow(page, PAGE_SIZE, true, tables)?;
        let mut table = self.root;
        for level in (2..=self.levels).rev() {
            table = tables.read(entry(table, page, level)) & ADDRESS;
        }
        let entry = entry(table, page, 1);
        tables.write(entry, tables.read(entry) | Format::ARM_REGISTERS);
        Ok(())
    }

    /// Vieta di nuovo pagine consentite con [`Self::allow`], tutte quelle aggiunte insieme. Le tabelle
    /// restano assegnate.
    pub fn deny(&self, start: u64, length: u64, tables: &mut impl Tables) {
        for page in (start..start + length).step_by(PAGE_SIZE as usize) {
            let mut table = self.root;
            for level in (1..=self.levels).rev() {
                let entry = entry(table, page, level);
                let value = tables.read(entry);
                if !self.format.is_present(value) {
                    break;
                }
                if self.format.is_page(value, level) {
                    tables.write(entry, 0);
                    break;
                }
                table = value & ADDRESS;
            }
        }
    }

    /// Restituisce le tabelle. L'unità non deve più usarle.
    pub fn destroy(self, tables: &mut impl Tables) {
        release(self.format, self.root, self.levels, tables);
    }
}

fn release(format: Format, table: u64, level: u32, tables: &mut impl Tables) {
    if level > 1 {
        for index in 0..ENTRIES {
            let value = tables.read(table + index * 8);
            if format.is_present(value) && !format.is_page(value, level) {
                release(format, value & ADDRESS, level - 1, tables);
            }
        }
    }
    tables.release(table);
}

fn entry(table: u64, address: u64, level: u32) -> u64 {
    table + (address >> (12 + 9 * (level - 1))) % ENTRIES * 8
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    #[derive(Default)]
    struct Memory {
        words: BTreeMap<u64, u64>,
        pages: BTreeSet<u64>,
        next: u64,
        limit: usize,
    }

    impl Tables for Memory {
        fn allocate(&mut self) -> Option<u64> {
            if self.pages.len() == self.limit {
                return None;
            }
            self.next += PAGE_SIZE;
            self.pages.insert(self.next);
            Some(self.next)
        }

        fn release(&mut self, page: u64) {
            assert!(self.pages.remove(&page));
        }

        fn read(&self, address: u64) -> u64 {
            assert!(self.pages.contains(&(address & ADDRESS)));
            self.words.get(&address).copied().unwrap_or(0)
        }

        fn write(&mut self, address: u64, value: u64) {
            assert!(self.pages.contains(&(address & ADDRESS)));
            self.words.insert(address, value);
        }
    }

    const FORMATS: [Format; 3] = [Format::Intel, Format::Amd, Format::Arm];

    /// Lettura e scrittura consentite da una voce, e livello della tabella che indica: zero se descrive una pagina.
    fn decode(format: Format, value: u64, level: u32) -> (bool, bool, u32) {
        let bit = |number: u32| value >> number & 1 != 0;
        match format {
            Format::Intel => {
                let is_page = level == 1 || bit(7);
                (bit(0), bit(1), if is_page { 0 } else { level - 1 })
            }
            Format::Amd if bit(0) => (bit(61), bit(62), (value >> 9 & 7) as u32),
            Format::Amd => (false, false, 0),
            Format::Arm => {
                let is_page = if level == 1 { bit(1) } else { !bit(1) };
                assert!(!bit(0) || level > 1 || is_page, "voce riservata");
                // Le tabelle non limitano ciò che contengono.
                let read = bit(0) && (!is_page || bit(6) && bit(10));
                let next = if is_page { 0 } else { level - 1 };
                (read, read && !(is_page && bit(7)), next)
            }
        }
    }

    /// Percorre le tabelle come farebbe l'unità, per un accesso in lettura e scrittura.
    fn reach(domain: &Domain, memory: &Memory, address: u64) -> Option<u64> {
        let mut table = domain.root;
        let mut level = domain.levels;
        loop {
            let value = memory.read(entry(table, address, level));
            let (read, write, next) = decode(domain.format, value, level);
            if !read || !write {
                return None;
            }
            if next == 0 {
                let size = PAGE_SIZE << (9 * (level - 1));
                assert!(level <= 2 && (value & ADDRESS).is_multiple_of(size));
                return Some((value & ADDRESS) + address % size);
            }
            assert_eq!(next, level - 1);
            (table, level) = (value & ADDRESS, next);
        }
    }

    /// Pagine consentite in sola lettura, tra tutte le voci.
    fn has_read_only(memory: &Memory, format: Format, page: u64) -> bool {
        let is_same =
            |value: &u64| value & ADDRESS == page && decode(format, *value, 1) == (true, false, 0);
        memory.words.values().any(is_same)
    }

    #[test]
    fn only_allowed_pages_are_reachable() {
        for (format, levels) in FORMATS
            .into_iter()
            .flat_map(|format| [(format, 3), (format, 4)])
        {
            let mut memory = Memory {
                limit: 100,
                ..Memory::default()
            };
            let domain = Domain::new(format, levels, false, &mut memory).unwrap();
            // Attraversa il confine tra due tabelle dell'ultimo livello.
            domain.allow(0x3f_e000, 0x4000, true, &mut memory).unwrap();
            for page in [0x3f_e000, 0x3f_f000, 0x40_0000, 0x40_1000] {
                assert_eq!(reach(&domain, &memory, page + 8), Some(page + 8));
            }
            for page in [0, 0x3f_d000, 0x40_2000, 0x7f_e000, 0x4000_0000] {
                assert_eq!(reach(&domain, &memory, page), None);
            }
            assert_eq!(memory.pages.len() as u32, levels + 1);
            domain.destroy(&mut memory);
            assert!(memory.pages.is_empty());
        }
    }

    #[test]
    fn access_can_be_limited_and_removed() {
        for format in FORMATS {
            let mut memory = Memory {
                limit: 100,
                ..Memory::default()
            };
            let domain = Domain::new(format, 3, false, &mut memory).unwrap();
            domain.allow(0x1f_f000, 0x2000, true, &mut memory).unwrap();
            domain.allow(0x20_1000, 0x1000, false, &mut memory).unwrap();
            // Presente, ma senza scrittura.
            assert_eq!(reach(&domain, &memory, 0x20_1000), None);
            assert!(has_read_only(&memory, format, 0x20_1000));

            // Comprende pagine mai consentite, anche senza tabelle.
            domain.deny(0x20_0000, 0x40_0000, &mut memory);
            assert_eq!(reach(&domain, &memory, 0x1f_f000), Some(0x1f_f000));
            assert_eq!(reach(&domain, &memory, 0x20_0000), None);
            assert!(!has_read_only(&memory, format, 0x20_1000));
            domain.destroy(&mut memory);
            assert!(memory.pages.is_empty());
        }
    }

    #[test]
    fn large_pages_replace_whole_tables() {
        for format in FORMATS {
            let mut memory = Memory {
                limit: 100,
                ..Memory::default()
            };
            let domain = Domain::new(format, 3, true, &mut memory).unwrap();
            // Una pagina piccola lascia una tabella, che resta in uso.
            domain.allow(0x40_0000, 0x1000, true, &mut memory).unwrap();
            domain.deny(0x40_0000, 0x1000, &mut memory);
            domain
                .allow(0x20_0000, 0x60_1000, true, &mut memory)
                .unwrap();
            for address in [0x20_0000, 0x3f_f000, 0x40_0000, 0x7f_f000, 0x80_0000] {
                assert_eq!(reach(&domain, &memory, address), Some(address));
            }
            for address in [0x1f_f000, 0x80_1000] {
                assert_eq!(reach(&domain, &memory, address), None);
            }
            // Radice, livello intermedio e le tabelle delle pagine da 4 KiB.
            assert_eq!(memory.pages.len(), 4);
            domain.deny(0x20_0000, 0x60_1000, &mut memory);
            for address in [0x20_0000, 0x40_0000, 0x7f_f000, 0x80_0000] {
                assert_eq!(reach(&domain, &memory, address), None);
            }
            domain
                .allow(0x20_0000, 0x20_0000, true, &mut memory)
                .unwrap();
            domain.destroy(&mut memory);
            assert!(memory.pages.is_empty());
        }
    }

    #[test]
    fn interrupts_are_written_to_registers() {
        let mut memory = Memory {
            limit: 4,
            ..Memory::default()
        };
        let domain = Domain::new(Format::Arm, 4, true, &mut memory).unwrap();
        domain.allow_registers(0x809_0000, &mut memory).unwrap();
        assert_eq!(reach(&domain, &memory, 0x809_0040), Some(0x809_0040));
        assert_eq!(reach(&domain, &memory, 0x809_1000), None);
        let mut words = memory.words.values();
        assert!(words.any(|value| *value == 0x0060_0000_0809_0747));
        domain.destroy(&mut memory);
        assert!(memory.pages.is_empty());
    }

    #[test]
    fn wrong_ranges_and_missing_memory_are_refused() {
        let mut memory = Memory {
            limit: 2,
            ..Memory::default()
        };
        let domain = Domain::new(Format::Intel, 3, false, &mut memory).unwrap();
        for (start, length) in [(1, 4096), (0, 1), (1 << 39, 4096), (u64::MAX - 4095, 4096)] {
            assert_eq!(domain.allow(start, length, true, &mut memory), Err(Full));
        }
        assert_eq!(domain.allow(0, 4096, true, &mut memory), Err(Full));
        domain.destroy(&mut memory);
        assert!(memory.pages.is_empty());
    }
}
