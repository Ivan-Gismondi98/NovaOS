//! Parti del disco usate di recente, tenute in memoria.
//!
//! I programmi rileggono spesso le stesse: ogni processo di un'applicazione apre le stesse librerie. Le scritture arrivano
//! subito al disco, quindi qui non c'è mai qualcosa da salvare.

use alloc::vec::Vec;

use nova_vfs::{Disk, DiskError, SECTOR};

/// Byte di una parte: è la misura dei blocchi dei filesystem più comuni.
const BLOCK: usize = 4096;
const BLOCK_SECTORS: u64 = (BLOCK / SECTOR) as u64;
/// Una parte può stare solo in uno di questi gruppi, secondo la sua posizione sul disco.
const GROUPS: usize = 128;
const GROUP: usize = 8;
/// Le letture più lunghe toglierebbero posto a tutte le altre, e il disco le esegue già bene.
const LONGEST: usize = 128 * 1024;

/// Memoria occupata, al massimo.
pub const MEMORY: usize = GROUPS * GROUP * BLOCK;

struct Block {
    number: u64,
    /// Quando è servita l'ultima volta.
    used: u64,
    data: Vec<u8>,
}

/// Un disco che ricorda ciò che ha letto. Nessun altro deve scrivervi.
pub struct RecentDisk<D> {
    disk: D,
    groups: [Vec<Block>; GROUPS],
    clock: u64,
}

/// Blocchi toccati, se la parte ne comprende solo di interi.
fn blocks(sector: u64, length: usize) -> Option<core::ops::Range<u64>> {
    let start = sector / BLOCK_SECTORS;
    (sector.is_multiple_of(BLOCK_SECTORS) && length.is_multiple_of(BLOCK))
        .then(|| start..start.saturating_add((length / BLOCK) as u64))
}

impl<D: Disk> RecentDisk<D> {
    pub const fn new(disk: D) -> Self {
        Self {
            disk,
            groups: [const { Vec::new() }; GROUPS],
            clock: 0,
        }
    }

    fn group(&mut self, number: u64) -> &mut Vec<Block> {
        &mut self.groups[(number % GROUPS as u64) as usize]
    }

    fn find(&mut self, number: u64) -> Option<&mut Block> {
        let mut blocks = self.group(number).iter_mut();
        blocks.find(|block| block.number == number)
    }

    /// Copia un blocco, se c'è.
    fn copy(&mut self, number: u64, target: &mut [u8]) -> bool {
        self.clock += 1;
        let clock = self.clock;
        self.find(number).is_some_and(|block| {
            block.used = clock;
            target.copy_from_slice(&block.data);
            true
        })
    }

    /// Ricorda un blocco appena letto. Se manca la memoria non fa nulla.
    fn keep(&mut self, number: u64, content: &[u8]) {
        self.clock += 1;
        let clock = self.clock;
        if let Some(block) = self.find(number) {
            block.used = clock;
            block.data.copy_from_slice(content);
            return;
        }
        let group = self.group(number);
        if group.len() == GROUP {
            if let Some(oldest) = group.iter_mut().min_by_key(|block| block.used) {
                oldest.number = number;
                oldest.used = clock;
                oldest.data.copy_from_slice(content);
            }
            return;
        }
        let mut data = Vec::new();
        if group.try_reserve(1).is_ok() && data.try_reserve_exact(BLOCK).is_ok() {
            data.extend_from_slice(content);
            group.push(Block {
                number,
                used: clock,
                data,
            });
        }
    }

    /// Dimentica tutti i blocchi toccati, anche in parte.
    fn forget(&mut self, sector: u64, length: usize) {
        let end = sector.saturating_add(length.div_ceil(SECTOR) as u64);
        for number in sector / BLOCK_SECTORS..end.div_ceil(BLOCK_SECTORS) {
            self.group(number).retain(|block| block.number != number);
        }
    }
}

impl<D: Disk> Disk for RecentDisk<D> {
    fn sectors(&self) -> u64 {
        self.disk.sectors()
    }

    fn is_read_only(&self) -> bool {
        self.disk.is_read_only()
    }

    fn block(&self) -> u32 {
        self.disk.block()
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let Some(numbers) = blocks(sector, target.len()).filter(|_| target.len() <= LONGEST) else {
            return self.disk.read(sector, target);
        };
        let parts = target.as_chunks_mut::<BLOCK>().0;
        if numbers
            .clone()
            .zip(parts)
            .all(|(number, part)| self.copy(number, part))
        {
            return Ok(());
        }
        self.disk.read(sector, target)?;
        for (number, part) in numbers.zip(target.as_chunks::<BLOCK>().0) {
            self.keep(number, part);
        }
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        let result = self.disk.write(sector, source);
        match blocks(sector, source.len()).filter(|_| result.is_ok()) {
            Some(numbers) => {
                for (number, part) in numbers.zip(source.as_chunks::<BLOCK>().0) {
                    if let Some(block) = self.find(number) {
                        block.data.copy_from_slice(part);
                    }
                }
            }
            // Dopo un errore non si sa che cosa contenga il disco.
            None => self.forget(sector, source.len()),
        }
        result
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.disk.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use core::cell::Cell;

    struct Fake<'a> {
        content: Vec<u8>,
        reads: &'a Cell<usize>,
        fails: &'a Cell<bool>,
    }

    impl Disk for Fake<'_> {
        fn sectors(&self) -> u64 {
            (self.content.len() / SECTOR) as u64
        }

        fn is_read_only(&self) -> bool {
            false
        }

        fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
            self.reads.set(self.reads.get() + 1);
            let start = sector as usize * SECTOR;
            let part = self.content.get(start..start + target.len());
            target.copy_from_slice(part.ok_or(DiskError)?);
            Ok(())
        }

        fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
            let start = sector as usize * SECTOR;
            // Un errore può arrivare dopo aver scritto una parte.
            let length = if self.fails.get() {
                source.len() / 2
            } else {
                source.len()
            };
            self.content[start..start + length].copy_from_slice(&source[..length]);
            if self.fails.get() {
                Err(DiskError)
            } else {
                Ok(())
            }
        }

        fn flush(&mut self) -> Result<(), DiskError> {
            Ok(())
        }
    }

    const SIZE: usize = 2 * MEMORY;

    fn run(test: impl FnOnce(RecentDisk<Fake<'_>>, &Cell<usize>, &Cell<bool>)) {
        let (reads, fails) = (Cell::new(0), Cell::new(false));
        let disk = Fake {
            content: (0..SIZE).map(|index| (index / SECTOR) as u8).collect(),
            reads: &reads,
            fails: &fails,
        };
        test(RecentDisk::new(disk), &reads, &fails);
    }

    #[test]
    fn a_repeated_read_does_not_reach_the_disk() {
        run(|mut disk, reads, _| {
            let mut data = vec![0; 3 * BLOCK];
            disk.read(8, &mut data).unwrap();
            let first = data.clone();
            data.fill(0);
            disk.read(8, &mut data).unwrap();
            // Anche una sua parte.
            let mut part = vec![0; BLOCK];
            disk.read(16, &mut part).unwrap();
            assert_eq!(data, first);
            assert_eq!(part, first[BLOCK..2 * BLOCK]);
            assert_eq!(reads.get(), 1);
        });
    }

    #[test]
    fn long_reads_leave_the_others_in_memory() {
        run(|mut disk, reads, _| {
            let mut data = vec![0; BLOCK];
            disk.read(0, &mut data).unwrap();
            disk.read(0, &mut vec![0; SIZE]).unwrap();
            disk.read(0, &mut data).unwrap();
            assert_eq!(reads.get(), 2);
        });
    }

    #[test]
    fn a_failed_read_is_not_kept() {
        run(|mut disk, reads, _| {
            let end = disk.sectors();
            let mut data = vec![0; BLOCK];
            assert!(disk.read(end, &mut data).is_err());
            assert!(disk.read(end, &mut data).is_err());
            assert_eq!(reads.get(), 2);
        });
    }

    #[test]
    fn memory_has_a_limit() {
        run(|mut disk, _, _| {
            for sector in (0..disk.sectors()).step_by(8) {
                disk.read(sector, &mut vec![0; BLOCK]).unwrap();
            }
            let blocks: usize = disk.groups.iter().map(Vec::len).sum();
            assert_eq!(blocks * BLOCK, MEMORY);
        });
    }

    /// Letture e scritture di ogni lunghezza, anche non riuscite: si legge sempre ciò che è sul disco.
    #[test]
    fn content_is_always_the_one_on_the_disk() {
        run(|mut disk, reads, fails| {
            let mut seed = 1_u64;
            let mut random = |limit: u64| {
                seed = seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
                (seed >> 33) % limit
            };
            let mut total = 0;
            for step in 0..20_000 {
                // Pochi settori, così le parti si sovrappongono, ma in più gruppi e con più candidati per ognuno.
                let base = random(12) * GROUPS as u64 * BLOCK_SECTORS;
                let is_whole = random(4) != 0;
                let unit = if is_whole { BLOCK_SECTORS } else { 1 };
                let sector = base + random(4) * unit;
                let length = (1 + random(5)) as usize * unit as usize * SECTOR;
                if random(3) == 0 {
                    fails.set(random(8) == 0);
                    let _ = disk.write(sector, &vec![step as u8; length]);
                } else {
                    total += 1;
                    let mut data = vec![0; length];
                    disk.read(sector, &mut data).unwrap();
                    let start = sector as usize * SECTOR;
                    assert!(data == disk.disk.content[start..start + length]);
                }
            }
            assert!(reads.get() < total);
        });
    }
}
