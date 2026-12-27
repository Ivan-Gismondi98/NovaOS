//! Lettura di un disco con settori guasti.

use alloc::collections::BTreeSet;
use core::cell::Cell;

use nova_vfs::{Disk, DiskError, SECTOR};

/// Letture non riuscite, dopo le quali il disco si considera guasto o scollegato.
const MAX_FAILURES: usize = 100_000;

/// Mette zeri al posto dei settori illeggibili, invece di fermarsi. Non prova a leggerli una seconda volta: un disco
/// guasto impiega anche alcuni secondi per ognuno, e può peggiorare. Non scrive mai.
pub(crate) struct Patient<'a, D> {
    disk: &'a mut D,
    /// Inizio di ogni gruppo illeggibile.
    failed: BTreeSet<u64>,
    /// Byte sostituiti, contati a ogni lettura.
    missing: &'a Cell<u64>,
}

impl<'a, D: Disk> Patient<'a, D> {
    pub(crate) const fn new(disk: &'a mut D, missing: &'a Cell<u64>) -> Self {
        Self {
            disk,
            failed: BTreeSet::new(),
            missing,
        }
    }
}

impl<D: Disk> Disk for Patient<'_, D> {
    fn sectors(&self) -> u64 {
        self.disk.sectors()
    }

    fn is_read_only(&self) -> bool {
        true
    }

    fn block(&self) -> u32 {
        self.disk.block()
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let step = u64::from(self.disk.block());
        let end = sector + (target.len() / SECTOR) as u64;
        // Fuori dal disco non è un guasto.
        if end > self.disk.sectors() {
            return Err(DiskError);
        }
        let first = sector / step * step;
        let is_known = self.failed.range(first..end).next().is_some();
        if !is_known && self.disk.read(sector, target).is_ok() {
            return Ok(());
        }
        let mut start = sector;
        let mut rest = target;
        while start < end {
            let group = start / step * step;
            let next = (group + step).min(end);
            let (part, others) = rest.split_at_mut((next - start) as usize * SECTOR);
            if self.failed.contains(&group) || self.disk.read(start, part).is_err() {
                part.fill(0);
                self.failed.insert(group);
                self.missing.set(self.missing.get() + part.len() as u64);
                if self.failed.len() > MAX_FAILURES {
                    return Err(DiskError);
                }
            }
            (start, rest) = (next, others);
        }
        Ok(())
    }

    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), DiskError> {
        Err(DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Faulty {
        block: u32,
        reads: usize,
    }

    impl Disk for Faulty {
        fn sectors(&self) -> u64 {
            64
        }

        fn is_read_only(&self) -> bool {
            false
        }

        fn block(&self) -> u32 {
            self.block
        }

        fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
            self.reads += 1;
            target.fill(7);
            let range = sector..sector + (target.len() / SECTOR) as u64;
            if range.contains(&19) {
                return Err(DiskError);
            }
            Ok(())
        }

        fn write(&mut self, _: u64, _: &[u8]) -> Result<(), DiskError> {
            panic!("scrittura su un disco danneggiato");
        }

        fn flush(&mut self) -> Result<(), DiskError> {
            Ok(())
        }
    }

    #[test]
    fn only_faulty_sectors_are_missing() {
        for (block, lost) in [(1, 19..20), (8, 16..24)] {
            let mut disk = Faulty { block, reads: 0 };
            let missing = Cell::new(0);
            let mut patient = Patient::new(&mut disk, &missing);
            let mut data = [1; 32 * SECTOR];
            patient.read(8, &mut data).unwrap();
            for (sector, part) in (8..).zip(data.as_chunks::<SECTOR>().0) {
                let expected = if lost.contains(&sector) { 0 } else { 7 };
                assert_eq!(*part, [expected; SECTOR], "{sector}");
            }
            assert_eq!(missing.get(), (lost.end - lost.start) * SECTOR as u64);
            // La seconda volta il settore guasto non si tocca.
            patient.read(19, &mut data[..SECTOR]).unwrap();
            let before = patient.disk.reads;
            patient.read(19, &mut data[..SECTOR]).unwrap();
            assert_eq!(patient.disk.reads, before);
            assert_eq!(patient.write(0, &[0; SECTOR]), Err(DiskError));
            assert_eq!(patient.read(63, &mut data[..2 * SECTOR]), Err(DiskError));
        }
    }
}
