//! Installazione di NOVA OS su un disco, secondo un [`Plan`] confermato dall'utente.
//!
//! L'ordine rende riconoscibile un'installazione interrotta: lo stato delle versioni, senza il quale il
//! computer non avvia NOVA OS, si cancella all'inizio e si scrive per ultimo. Prima di toccare il disco si
//! controlla che l'immagine sia firmata e che entri nelle partizioni.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec;
use core::cell::RefCell;

use nova_boot_slots::{COPIES, SECTORS as STATE_SECTORS, Sector, Slot, State, Version};
use nova_filesystem::{Disk, DiskError, Ext4FileSystem, Now};
use nova_install_plan::{Plan, Role};
use nova_package::PublicKey;
use nova_partition::{Partition, SECTOR};
use nova_system_image::{BLOCK, Image, ImageError, Refusal, Target, Updater};
use nova_vfs::{FileSystem, Kind, Name};

const SECTORS_PER_BLOCK: u64 = (BLOCK / SECTOR) as u64;

/// Ciò che si installa.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    /// Contenuto della partizione EFI: il programma di scelta della versione.
    pub efi: &'a [u8],
    /// Intestazione dell'immagine del sistema.
    pub head: &'a [u8],
    /// Chi deve averla firmata.
    pub key: &'a PublicKey,
}

impl Source<'_> {
    /// Controlla la firma e che tutto entri nelle partizioni: quella EFI e le due della versione.
    pub fn check(&self, efi: Partition, parts: [Partition; 2]) -> Result<Image, Error> {
        let image = Image::parse(self.head, self.key).map_err(Error::Image)?;
        let fits = parts
            .iter()
            .zip(image.parts)
            .all(|(partition, blocks)| u64::from(blocks) <= partition.sectors / SECTORS_PER_BLOCK);
        if fits && self.efi.len() as u64 <= efi.sectors * SECTOR as u64 {
            Ok(image)
        } else {
            Err(Error::Size)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// L'immagine non è quella attesa. Il disco non è cambiato.
    Image(ImageError),
    /// Il sistema non entra nelle partizioni previste. Il disco non è cambiato.
    Size,
    /// Il disco non è più quello mostrato all'utente. Non è cambiato.
    Changed,
    /// La tabella delle partizioni non si può scrivere. Il disco non è cambiato.
    Table,
    /// L'immagine è alterata o incompleta, oppure il disco non conserva ciò che si scrive.
    Content,
    /// L'immagine non si può leggere fino in fondo.
    Source,
    Disk,
    /// La partizione dei dati non si può preparare.
    Data(nova_vfs::Error),
}

impl From<DiskError> for Error {
    fn from(_: DiskError) -> Self {
        Self::Disk
    }
}

impl From<nova_vfs::Error> for Error {
    fn from(error: nova_vfs::Error) -> Self {
        Self::Data(error)
    }
}

impl From<nova_system_image::Error<DiskError>> for Error {
    fn from(error: nova_system_image::Error<DiskError>) -> Self {
        match error {
            nova_system_image::Error::Target(_) => Self::Disk,
            nova_system_image::Error::Refused(Refusal::Image(error)) => Self::Image(error),
            nova_system_image::Error::Refused(Refusal::Size) => Self::Size,
            _ => Self::Content,
        }
    }
}

/// Installa il sistema. **Da chiamare solo dopo la conferma del piano da parte dell'utente.**
///
/// `content` fornisce ciò che segue l'intestazione dell'immagine: riempie la memoria ricevuta, oppure
/// restituisce falso. `progress` riceve i byte installati e quelli totali. `folders` sono le cartelle da
/// creare tra i dati, ognuna dopo quella che la contiene.
pub fn install<D: Disk>(
    disk: &mut D,
    plan: &Plan,
    source: &Source<'_>,
    folders: &[&str],
    content: impl FnMut(&mut [u8]) -> bool,
    now: Now,
    progress: impl FnMut(u64, u64),
) -> Result<Version, Error> {
    let find = |role| plan.partitions().find(|(found, _)| *found == role);
    let partition = |role| {
        find(role)
            .map(|(_, partition)| partition)
            .ok_or(Error::Size)
    };
    let [efi, state, boot, system, data] = [
        partition(Role::Efi)?,
        partition(Role::State)?,
        partition(Role::Boot(Slot::A))?,
        partition(Role::System(Slot::A))?,
        partition(Role::Data)?,
    ];
    source.check(efi, [boot, system])?;

    let shared = RefCell::new(&mut *disk);
    let applied = plan.apply(
        |sector, target| shared.borrow_mut().read(sector, target),
        |sector, source| shared.borrow_mut().write(sector, source),
    );
    applied.map_err(|error| match error {
        nova_install_plan::Error::Disk(_) => Error::Disk,
        nova_install_plan::Error::Changed => Error::Changed,
        nova_install_plan::Error::Table => Error::Table,
    })?;
    // Lo stato di un'installazione precedente farebbe avviare un sistema incompleto.
    let empty = [0; STATE_SECTORS as usize * SECTOR];
    disk.write(state.first, &empty)?;
    disk.flush()?;

    write_checked(&mut Area::new(disk, efi), source.efi)?;
    let version = write_system(disk, [boot, system], source, content, progress)?;
    prepare_data(&mut Area::new(disk, data), folders, now)?;

    let mut state_area = &mut Area::new(disk, state);
    let mut state = plan.state(version);
    for _ in COPIES {
        let (sector, data) = state.next_copy();
        state_area.write(sector, &data)?;
        state_area.flush()?;
    }
    Ok(version)
}

/// Scrive dall'inizio della partizione, e controlla rileggendo.
pub fn write_checked<D: Disk>(mut area: &mut Area<'_, D>, content: &[u8]) -> Result<(), Error> {
    let mut block = vec![0; BLOCK];
    for (index, part) in (0..).zip(content.chunks(BLOCK)) {
        let sector = index * SECTORS_PER_BLOCK;
        let length = part.len().next_multiple_of(SECTOR);
        let data = &mut block[..length];
        data.fill(0);
        data[..part.len()].copy_from_slice(part);
        area.write(sector, data)?;
        data.fill(0);
        area.read(sector, data)?;
        if data[..part.len()] != *part {
            return Err(Error::Content);
        }
    }
    area.flush()?;
    Ok(())
}

/// Scrive una versione nelle sue due partizioni. Controlla l'impronta di ogni blocco e lo rilegge.
///
/// `content` e `progress` sono quelli di [`install`].
pub fn write_system<D: Disk>(
    disk: &mut D,
    parts: [Partition; 2],
    source: &Source<'_>,
    mut content: impl FnMut(&mut [u8]) -> bool,
    mut progress: impl FnMut(u64, u64),
) -> Result<Version, Error> {
    let image = Image::parse(source.head, source.key).map_err(Error::Image)?;
    let mut updater = Updater::new(NewSlot::new(disk, parts), *source.key);
    updater.begin(source.head)?;
    let total = image.content_length();
    let mut block = vec![0; BLOCK];
    let mut done = 0;
    while done < total {
        progress(done, total);
        if !content(&mut block) {
            return Err(Error::Source);
        }
        updater.receive(&block)?;
        done += BLOCK as u64;
    }
    let version = updater.commit()?;
    progress(done, total);
    Ok(version)
}

fn prepare_data<D: Disk>(area: &mut Area<'_, D>, folders: &[&str], now: Now) -> Result<(), Error> {
    let area = nova_filesystem::format(area, now)?;
    let mut volume = Ext4FileSystem::mount(area, now)?;
    for path in folders {
        let (parents, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut directory = volume.root();
        for parent in parents.split('/').filter(|name| !name.is_empty()) {
            directory = volume.find(directory, Name::new(parent.as_bytes())?)?.node;
        }
        volume.create(directory, Name::new(name.as_bytes())?, Kind::Directory)?;
    }
    volume.unmount()?;
    Ok(())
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

/// Posto in cui installare la prima versione, con le stesse regole di un aggiornamento.
///
/// Lo stato resta in memoria e descrive una versione precedente inesistente: quello vero si scrive solo
/// quando tutto il resto è pronto.
struct NewSlot<'a, D> {
    disk: &'a mut D,
    parts: [Partition; 2],
    state: [Sector; COPIES.len()],
}

impl<'a, D: Disk> NewSlot<'a, D> {
    fn new(disk: &'a mut D, parts: [Partition; 2]) -> Self {
        let ids = parts.map(|partition| partition.id);
        let none = (ids[0], ids[1]);
        let mut state = State::new([none; 2], [0; 3], ids[1]);
        Self {
            disk,
            parts,
            state: COPIES.map(|_| state.next_copy().1),
        }
    }

    fn area(&mut self, part: usize) -> Area<'_, D> {
        Area::new(self.disk, self.parts[part])
    }
}

impl<D: Disk> Target for NewSlot<'_, D> {
    type Error = DiskError;

    fn read_state(&mut self, sector: u64, data: &mut Sector) -> Result<(), DiskError> {
        let copy = COPIES.iter().position(|copy| *copy == sector);
        *data = self.state[copy.ok_or(DiskError)?];
        Ok(())
    }

    fn write_state(&mut self, sector: u64, data: &Sector) -> Result<(), DiskError> {
        let copy = COPIES.iter().position(|copy| *copy == sector);
        self.state[copy.ok_or(DiskError)?] = *data;
        Ok(())
    }

    fn blocks(&self, part: usize) -> u32 {
        let blocks = self.parts[part].sectors / SECTORS_PER_BLOCK;
        u32::try_from(blocks).unwrap_or(u32::MAX)
    }

    fn read(&mut self, part: usize, block: u32, data: &mut [u8]) -> Result<(), DiskError> {
        (&mut self.area(part)).read(u64::from(block) * SECTORS_PER_BLOCK, data)
    }

    fn write(&mut self, part: usize, block: u32, data: &[u8]) -> Result<(), DiskError> {
        (&mut self.area(part)).write(u64::from(block) * SECTORS_PER_BLOCK, data)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.disk.flush()
    }
}

#[cfg(test)]
mod tests;
