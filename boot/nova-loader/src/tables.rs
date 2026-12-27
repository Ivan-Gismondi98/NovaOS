//! Tabelle di pagina con cui parte il kernel, a quattro livelli.

use crate::PAGE_SIZE;

const PRESENT: u64 = 1 << 0;
const WRITABLE: u64 = 1 << 1;
const NOT_CACHED: u64 = 1 << 3 | 1 << 4;
const LARGE: u64 = 1 << 7;
const NOT_EXECUTABLE: u64 = 1 << 63;
const ADDRESS: u64 = 0x000f_ffff_ffff_f000;
const LARGE_PAGE: u64 = 2 * 1024 * 1024;
const ENTRIES: u64 = 512;

/// Permessi di un'area. Tutte si possono leggere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub write: bool,
    pub execute: bool,
    /// Memoria di un dispositivo.
    pub is_device: bool,
}

/// Memoria che contiene le tabelle.
pub trait Pages {
    /// Indirizzo fisico di una nuova pagina azzerata.
    fn allocate(&mut self) -> Option<u64>;
    /// Legge una voce, da 0 a 511, della tabella nella pagina indicata.
    fn read(&self, page: u64, entry: u64) -> u64;
    fn write(&mut self, page: u64, entry: u64, value: u64);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableError {
    Memory,
    /// Indirizzi non allineati o oltre i limiti.
    Address,
}

pub struct Tables<P> {
    pages: P,
    root: u64,
}

impl<P: Pages> Tables<P> {
    /// Tabelle che nella metà inferiore coincidono con quelle in uso, `current`: il codice che le attiva
    /// deve restare dov'è.
    pub fn new(mut pages: P, current: u64) -> Result<Self, TableError> {
        let root = pages.allocate().ok_or(TableError::Memory)?;
        for entry in 0..ENTRIES / 2 {
            let value = pages.read(current & ADDRESS, entry);
            pages.write(root, entry, value);
        }
        Ok(Self { pages, root })
    }

    /// Indirizzo fisico della tabella principale.
    #[must_use]
    pub fn root(&self) -> u64 {
        self.root
    }

    #[cfg(test)]
    pub(crate) fn pages(&self) -> &P {
        &self.pages
    }

    /// Rende accessibile un'area della metà superiore. Ciò che lo è già non cambia: le aree del firmware
    /// possono avere una pagina in comune.
    pub fn map(
        &mut self,
        mut address: u64,
        mut physical: u64,
        length: u64,
        access: Access,
    ) -> Result<(), TableError> {
        let end = address.checked_add(length).ok_or(TableError::Address)?;
        let is_aligned = |value: u64| value.is_multiple_of(PAGE_SIZE);
        if !(is_aligned(address) && is_aligned(physical) && is_aligned(length))
            || address >> 47 != 0x1_ffff
            || physical.checked_add(length).is_none_or(|end| end > ADDRESS)
        {
            return Err(TableError::Address);
        }
        let mut flags = PRESENT;
        if access.write {
            flags |= WRITABLE;
        }
        if !access.execute {
            flags |= NOT_EXECUTABLE;
        }
        if access.is_device {
            flags |= NOT_CACHED;
        }
        while address < end {
            let directory = self.next(self.root, address >> 39)?;
            let directory = self.next(directory, address >> 30)?;
            let entry = address >> 21 & (ENTRIES - 1);
            let current = self.pages.read(directory, entry);
            let is_whole = address.is_multiple_of(LARGE_PAGE)
                && physical.is_multiple_of(LARGE_PAGE)
                && end - address >= LARGE_PAGE;
            let step = if current & LARGE != 0 {
                (LARGE_PAGE - address % LARGE_PAGE).min(end - address)
            } else if is_whole && current == 0 {
                self.pages.write(directory, entry, physical | flags | LARGE);
                LARGE_PAGE
            } else {
                let table = self.next(directory, address >> 21)?;
                let entry = address >> 12 & (ENTRIES - 1);
                if self.pages.read(table, entry) == 0 {
                    self.pages.write(table, entry, physical | flags);
                }
                PAGE_SIZE
            };
            address += step;
            physical += step;
        }
        Ok(())
    }

    /// Tabella del livello successivo, creata se manca.
    fn next(&mut self, table: u64, entry: u64) -> Result<u64, TableError> {
        let entry = entry & (ENTRIES - 1);
        let value = self.pages.read(table, entry);
        if value != 0 {
            return Ok(value & ADDRESS);
        }
        let page = self.pages.allocate().ok_or(TableError::Memory)?;
        self.pages.write(table, entry, page | PRESENT | WRITABLE);
        Ok(page)
    }
}
