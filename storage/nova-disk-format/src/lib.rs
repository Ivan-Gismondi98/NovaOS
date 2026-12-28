//! Preparazione di un disco esterno: tabella delle partizioni nuova, con un solo volume vuoto. Oppure un volume in una
//! partizione nuova.
//!
//! **Cancella tutto ciò che trova**: chi usa [`prepare`] o [`format`] deve prima avere la conferma dell'utente.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec;

use nova_filesystem::Now;
use nova_partition::{Guid, LINUX_DATA, Partition, Size, WINDOWS_DATA};
use nova_vfs::{Disk, DiskError, Error, SECTOR};
pub use nova_volumes::Label;
pub use nova_volumes::external::Format;

/// Byte imprevedibili da cui dipendono gli identificatori di disco, partizione e volume.
pub type Seed = [u8; 36];

/// Settori prima e dopo la partizione, 1 MiB: la tabella ne usa solo una parte, e così il volume inizia con un
/// gruppo di quelli che le memorie flash scrivono insieme.
const MARGIN: u64 = (1 << 20) / SECTOR as u64;

/// Cancella il disco e vi crea un volume vuoto.
///
/// La tabella delle partizioni si scrive per ultima: se ci si interrompe prima il disco risulta vuoto, e si può
/// ripetere tutto.
pub fn prepare<D: Disk>(
    disk: &mut D,
    format: Format,
    label: &Label,
    seed: &Seed,
    now: Now,
) -> Result<(), Error> {
    if disk.is_read_only() {
        return Err(Error::ReadOnly);
    }
    let block = disk.block();
    // Il disco finisce con un blocco intero.
    let sectors = disk.sectors() / u64::from(block) * u64::from(block);
    if sectors < format.minimum() {
        return Err(Error::Unsupported);
    }
    // Un numero intero di gruppi.
    let length = (sectors - 2 * MARGIN) / MARGIN * MARGIN;
    let partition = Partition {
        kind: kind(format),
        id: identifier(seed),
        first: MARGIN,
        sectors: length,
    };

    let empty = vec![0; MARGIN as usize * SECTOR];
    for first in [0, sectors - MARGIN] {
        disk.write(first, &empty).map_err(|_| Error::Device)?;
    }
    disk.flush().map_err(|_| Error::Device)?;

    self::format(&mut Area::new(disk, partition), format, label, seed, now)?;

    let write = |sector, data: &[u8; SECTOR]| disk.write(sector, data);
    let table = nova_partition::create(Size { sectors, block }, guid(seed, 0), &[partition], write);
    table.map_err(|error| match error {
        nova_partition::Error::Disk(_) => Error::Device,
        _ => Error::Unsupported,
    })?;
    disk.flush().map_err(|_| Error::Device)
}

/// Crea un volume vuoto in una partizione, usata come un disco a sé. La tabella spetta a chi chiama, dopo.
pub fn format(
    mut disk: impl Disk,
    format: Format,
    label: &Label,
    seed: &Seed,
    now: Now,
) -> Result<(), Error> {
    if disk.is_read_only() {
        return Err(Error::ReadOnly);
    }
    if disk.sectors() < format.smallest_volume() {
        return Err(Error::Unsupported);
    }
    // All'inizio potrebbe restare la descrizione di un altro filesystem.
    let empty = vec![0; MARGIN as usize * SECTOR];
    disk.write(0, &empty).map_err(|_| Error::Device)?;
    disk.flush().map_err(|_| Error::Device)?;
    match format {
        Format::ExFat => {
            let [.., a, b, c, d] = *seed;
            nova_fat::format_exfat(disk, u32::from_le_bytes([a, b, c, d]), label.as_str())?.flush()
        }
        Format::Ext4 => nova_filesystem::format_named(disk, label.as_str(), now)?.flush(),
    }
    .map_err(|_| Error::Device)
}

/// Tipo della partizione che contiene questo formato.
#[must_use]
pub fn kind(format: Format) -> Guid {
    match format {
        Format::ExFat => WINDOWS_DATA,
        Format::Ext4 => LINUX_DATA,
    }
}

/// Identificatore di una partizione nuova.
#[must_use]
pub fn identifier(seed: &Seed) -> Guid {
    guid(seed, 16)
}

/// Identificatore casuale, versione 4.
fn guid(seed: &Seed, offset: usize) -> Guid {
    let mut id = [0; 16];
    id.copy_from_slice(&seed[offset..offset + 16]);
    id[7] = id[7] & 0x0f | 0x40;
    id[8] = id[8] & 0x3f | 0x80;
    Guid(id)
}

/// Una partizione, usata come un disco a sé.
pub struct Area<'a, D> {
    disk: &'a mut D,
    partition: Partition,
    is_read_only: bool,
}

impl<'a, D: Disk> Area<'a, D> {
    pub fn new(disk: &'a mut D, partition: Partition) -> Self {
        Self {
            disk,
            partition,
            is_read_only: false,
        }
    }

    /// Rifiuta ogni scrittura.
    pub fn read_only(disk: &'a mut D, partition: Partition) -> Self {
        Self {
            is_read_only: true,
            ..Self::new(disk, partition)
        }
    }

    fn position(&self, sector: u64, length: usize) -> Result<u64, DiskError> {
        let end = sector.checked_add(length.div_ceil(SECTOR) as u64);
        if end.is_some_and(|end| end <= self.partition.sectors) {
            Ok(self.partition.first + sector)
        } else {
            Err(DiskError)
        }
    }
}

impl<D: Disk> Disk for &mut Area<'_, D> {
    fn sectors(&self) -> u64 {
        self.partition.sectors
    }

    fn is_read_only(&self) -> bool {
        self.is_read_only || self.disk.is_read_only()
    }

    fn block(&self) -> u32 {
        self.disk.block()
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let position = self.position(sector, target.len())?;
        self.disk.read(position, target)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        if self.is_read_only {
            return Err(DiskError);
        }
        let position = self.position(sector, source.len())?;
        self.disk.write(position, source)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.disk.flush()
    }
}

#[cfg(test)]
mod tests;
