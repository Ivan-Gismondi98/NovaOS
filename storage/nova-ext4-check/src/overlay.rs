//! Modifiche provvisorie a un disco.

use alloc::collections::BTreeMap;

use nova_vfs::{Disk, DiskError, SECTOR};

/// Settori modificabili al massimo: 256 MiB. Bastano per il registro più grande che si usa di solito.
const MAX_SECTORS: usize = 512 * 1024;

/// Conserva in memoria ciò che si scrive. Il disco sotto non cambia mai.
pub struct Overlay<'a, D> {
    disk: &'a mut D,
    changed: BTreeMap<u64, [u8; SECTOR]>,
}

impl<'a, D: Disk> Overlay<'a, D> {
    pub const fn new(disk: &'a mut D) -> Self {
        Self {
            disk,
            changed: BTreeMap::new(),
        }
    }

    /// Torna al contenuto del disco.
    pub(crate) fn discard(&mut self) {
        self.changed.clear();
    }
}

impl<D: Disk> Disk for Overlay<'_, D> {
    fn sectors(&self) -> u64 {
        self.disk.sectors()
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn block(&self) -> u32 {
        self.disk.block()
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.disk.read(sector, target)?;
        let end = sector + (target.len() / SECTOR) as u64;
        for (changed, data) in self.changed.range(sector..end) {
            let at = (changed - sector) as usize * SECTOR;
            target[at..at + SECTOR].copy_from_slice(data);
        }
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        let (sectors, rest) = source.as_chunks::<SECTOR>();
        let end = sector.checked_add(sectors.len() as u64);
        if !rest.is_empty() || end.is_none_or(|end| end > self.disk.sectors()) {
            return Err(DiskError);
        }
        for (sector, data) in (sector..).zip(sectors) {
            self.changed.insert(sector, *data);
        }
        if self.changed.len() > MAX_SECTORS {
            return Err(DiskError);
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}
