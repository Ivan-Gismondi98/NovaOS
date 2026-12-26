use crate::ADDRESS;

const PAGE_SIZE: u64 = 4096;
const ENTRIES: u64 = 512;
const READ: u64 = 1;
const WRITE: u64 = 2;
/// La voce, al secondo livello, descrive direttamente 2 MiB.
const LARGE: u64 = 1 << 7;
const LARGE_PAGE_SIZE: u64 = PAGE_SIZE * ENTRIES;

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
    levels: u32,
    has_large_pages: bool,
}

impl Domain {
    /// Crea un dominio vuoto. `has_large_pages` indica se l'unità accetta pagine da 2 MiB.
    pub fn new(levels: u32, has_large_pages: bool, tables: &mut impl Tables) -> Result<Self, Full> {
        assert!(matches!(levels, 3 | 4), "livelli non previsti");
        let root = tables.allocate().ok_or(Full)?;
        Ok(Self {
            root,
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
        let access = if write { READ | WRITE } else { READ };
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
                if level == 2 && is_large && value & (READ | WRITE) == 0 {
                    tables.write(entry, page | LARGE | access);
                    page += LARGE_PAGE_SIZE;
                    continue 'pages;
                }
                table = if value & (READ | WRITE) == 0 {
                    let next = tables.allocate().ok_or(Full)?;
                    tables.write(entry, next | READ | WRITE);
                    next
                } else {
                    value & ADDRESS
                };
            }
            tables.write(entry(table, page, 1), page | access);
            page += PAGE_SIZE;
        }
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
                if value & (READ | WRITE) == 0 {
                    break;
                }
                if level == 1 || value & LARGE != 0 {
                    tables.write(entry, 0);
                    break;
                }
                table = value & ADDRESS;
            }
        }
    }

    /// Restituisce le tabelle. L'unità non deve più usarle.
    pub fn destroy(self, tables: &mut impl Tables) {
        release(self.root, self.levels, tables);
    }
}

fn release(table: u64, level: u32, tables: &mut impl Tables) {
    if level > 1 {
        for index in 0..ENTRIES {
            let value = tables.read(table + index * 8);
            if value & (READ | WRITE) != 0 && value & LARGE == 0 {
                release(value & ADDRESS, level - 1, tables);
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

    /// Percorre le tabelle come farebbe l'unità.
    fn reach(domain: &Domain, memory: &Memory, address: u64) -> Option<u64> {
        let mut table = domain.root;
        for level in (1..=domain.levels).rev() {
            let value = memory.read(entry(table, address, level));
            if value & (READ | WRITE) != READ | WRITE {
                return None;
            }
            if value & LARGE != 0 {
                assert_eq!(level, 2);
                return Some((value & ADDRESS) + address % LARGE_PAGE_SIZE);
            }
            table = value & ADDRESS;
        }
        Some(table)
    }

    #[test]
    fn only_allowed_pages_are_reachable() {
        for levels in [3, 4] {
            let mut memory = Memory {
                limit: 100,
                ..Memory::default()
            };
            let domain = Domain::new(levels, false, &mut memory).unwrap();
            // Attraversa il confine tra due tabelle dell'ultimo livello.
            domain.allow(0x3f_e000, 0x4000, true, &mut memory).unwrap();
            for page in [0x3f_e000, 0x3f_f000, 0x40_0000, 0x40_1000] {
                assert_eq!(reach(&domain, &memory, page), Some(page));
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
        let mut memory = Memory {
            limit: 100,
            ..Memory::default()
        };
        let domain = Domain::new(3, false, &mut memory).unwrap();
        domain.allow(0x1f_f000, 0x2000, true, &mut memory).unwrap();
        domain.allow(0x20_1000, 0x1000, false, &mut memory).unwrap();
        // Presente, ma senza scrittura.
        assert_eq!(reach(&domain, &memory, 0x20_1000), None);
        assert!(
            memory
                .words
                .values()
                .any(|value| *value == 0x20_1000 | READ)
        );

        // Comprende pagine mai consentite, anche senza tabelle.
        domain.deny(0x20_0000, 0x40_0000, &mut memory);
        assert_eq!(reach(&domain, &memory, 0x1f_f000), Some(0x1f_f000));
        assert_eq!(reach(&domain, &memory, 0x20_0000), None);
        assert!(
            !memory
                .words
                .values()
                .any(|value| *value == 0x20_1000 | READ)
        );
        domain.destroy(&mut memory);
        assert!(memory.pages.is_empty());
    }

    #[test]
    fn large_pages_replace_whole_tables() {
        let mut memory = Memory {
            limit: 100,
            ..Memory::default()
        };
        let domain = Domain::new(3, true, &mut memory).unwrap();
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

    #[test]
    fn wrong_ranges_and_missing_memory_are_refused() {
        let mut memory = Memory {
            limit: 2,
            ..Memory::default()
        };
        let domain = Domain::new(3, false, &mut memory).unwrap();
        for (start, length) in [(1, 4096), (0, 1), (1 << 39, 4096), (u64::MAX - 4095, 4096)] {
            assert_eq!(domain.allow(start, length, true, &mut memory), Err(Full));
        }
        assert_eq!(domain.allow(0, 4096, true, &mut memory), Err(Full));
        domain.destroy(&mut memory);
        assert!(memory.pages.is_empty());
    }
}
