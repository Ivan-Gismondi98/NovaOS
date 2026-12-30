//! I dati, decifrati mentre si leggono.

use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::{Disk, DiskError, SECTOR};
use zeroize::Zeroizing;

use crate::Error;
use crate::header::Header;
use crate::keys::{Cipher, VolumeKey};

/// Settori cifrati e scritti insieme, 64 KiB.
const BATCH: usize = 128;

/// Il contenuto di un volume cifrato.
pub struct EncryptedDisk<D> {
    disk: D,
    cipher: Cipher,
    /// Primo settore dei dati.
    start: u64,
    sectors: u64,
    /// Numero che la cifratura dà al primo settore.
    first: u64,
    /// Settori cifrati insieme.
    group: usize,
    buffer: Zeroizing<Vec<u8>>,
}

impl<D: Disk> EncryptedDisk<D> {
    /// `key` viene da [`Header::unlock`].
    pub fn new(disk: D, header: &Header, key: &VolumeKey) -> Result<Self, Error> {
        let segment = header.metadata.segment;
        let group = u64::from(segment.block) / SECTOR as u64;
        let start = segment.offset / SECTOR as u64;
        let rest = disk.sectors().checked_sub(start).ok_or(Error::TooSmall)?;
        let sectors = segment.length.map_or(rest, |length| length / SECTOR as u64);
        let sectors = sectors / group * group;
        // Il conto non deve ricominciare: due settori avrebbero la stessa cifratura.
        if sectors == 0 || sectors > rest || segment.first.checked_add(sectors).is_none() {
            return Err(Error::TooSmall);
        }
        Ok(Self {
            disk,
            cipher: Cipher::new(&key.0),
            start,
            sectors,
            first: segment.first,
            group: group as usize,
            buffer: Zeroizing::new(vec![0; BATCH * SECTOR]),
        })
    }

    /// Il disco con i dati cifrati.
    pub fn into_inner(self) -> D {
        self.disk
    }

    fn check(&self, sector: u64, length: usize) -> Result<(), DiskError> {
        let end = sector.checked_add((length / SECTOR) as u64);
        let is_valid = length.is_multiple_of(SECTOR) && end.is_some_and(|end| end <= self.sectors);
        is_valid.then_some(()).ok_or(DiskError)
    }

    /// Prefisso di `length` settori, da `sector`, che si può trattare in una volta: gruppi interi, o una parte di uno
    /// solo. Nel secondo caso il gruppo va letto tutto: ne restituisce anche il primo settore.
    fn part(&self, sector: u64, length: usize) -> (usize, Option<u64>) {
        let before = (sector % self.group as u64) as usize;
        let whole = length.min(BATCH) / self.group * self.group;
        if before == 0 && whole > 0 {
            (whole, None)
        } else {
            let length = length.min(self.group - before);
            (length, Some(sector - before as u64))
        }
    }

    /// Cifra o decifra settori vicini. `data` è fatto di gruppi interi.
    fn transform(&self, sector: u64, data: &mut [u8], encrypts: bool) {
        for (index, group) in data.chunks_exact_mut(self.group * SECTOR).enumerate() {
            // Linux conta sempre settori da 512 byte, anche quando ne cifra di più insieme.
            let number = self.first + sector + (index * self.group) as u64;
            if encrypts {
                self.cipher.encrypt(number, group);
            } else {
                self.cipher.decrypt(number, group);
            }
        }
    }

    /// Un gruppo decifrato, dal suo primo settore.
    fn load(&mut self, first: u64) -> Result<Zeroizing<Vec<u8>>, DiskError> {
        let mut group = Zeroizing::new(vec![0; self.group * SECTOR]);
        self.disk.read(self.start + first, &mut group)?;
        self.transform(first, &mut group, false);
        Ok(group)
    }

    fn store(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        let mut buffer = core::mem::take(&mut self.buffer);
        let data = &mut buffer[..source.len()];
        data.copy_from_slice(source);
        self.transform(sector, data, true);
        let result = self.disk.write(self.start + sector, data);
        self.buffer = buffer;
        result
    }
}

impl<D: Disk> Disk for EncryptedDisk<D> {
    fn sectors(&self) -> u64 {
        self.sectors
    }

    fn is_read_only(&self) -> bool {
        self.disk.is_read_only()
    }

    fn block(&self) -> u32 {
        self.disk.block().max(self.group as u32)
    }

    fn read(&mut self, mut sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.check(sector, target.len())?;
        let mut rest = target;
        while !rest.is_empty() {
            let (count, group) = self.part(sector, rest.len() / SECTOR);
            let (part, next) = rest.split_at_mut(count * SECTOR);
            if let Some(first) = group {
                let group = self.load(first)?;
                let offset = (sector - first) as usize * SECTOR;
                part.copy_from_slice(&group[offset..][..part.len()]);
            } else {
                self.disk.read(self.start + sector, part)?;
                self.transform(sector, part, false);
            }
            rest = next;
            sector += count as u64;
        }
        Ok(())
    }

    fn write(&mut self, mut sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.check(sector, source.len())?;
        let mut rest = source;
        while !rest.is_empty() {
            let (count, group) = self.part(sector, rest.len() / SECTOR);
            let (part, next) = rest.split_at(count * SECTOR);
            if let Some(first) = group {
                let mut group = self.load(first)?;
                let offset = (sector - first) as usize * SECTOR;
                group[offset..][..part.len()].copy_from_slice(part);
                self.store(first, &group)?;
            } else {
                self.store(sector, part)?;
            }
            rest = next;
            sector += count as u64;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.disk.flush()
    }
}
