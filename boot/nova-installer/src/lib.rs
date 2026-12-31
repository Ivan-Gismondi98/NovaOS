//! Installazione di NOVA OS su un disco, secondo un [`Plan`] confermato dall'utente.
//!
//! L'ordine rende riconoscibile un'installazione interrotta: lo stato delle versioni, senza il quale il
//! computer non avvia NOVA OS, si cancella all'inizio e si scrive per ultimo. Prima di toccare il disco si
//! controlla che l'immagine sia firmata e che entri nelle partizioni.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod old_start;

use alloc::vec;
use core::cell::RefCell;

use nova_boot_slots::{COPIES, SECTORS as STATE_SECTORS, Sector, Slot, State, Version};
pub use nova_disk_format::Area;
use nova_encrypted_volume::{Cost, EncryptedDisk, Error as VolumeError, Header};
use nova_filesystem::{Disk, DiskError, Ext4FileSystem, Now};
use nova_install_plan::{Mode, Plan, Role};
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
    /// Programma del primo settore, vedere [`old_start`]. Presente se il computer non ha il firmware UEFI.
    pub old_start: Option<&'a [u8]>,
}

impl Source<'_> {
    /// Controlla la firma e che tutto entri nelle partizioni: quella EFI e le due della versione.
    pub fn check(&self, efi: Partition, parts: [Partition; 2]) -> Result<Image, Error> {
        let image = Image::parse(self.head, self.key).map_err(Error::Image)?;
        let fits = parts
            .iter()
            .zip(image.parts)
            .all(|(partition, blocks)| u64::from(blocks) <= partition.sectors / SECTORS_PER_BLOCK);
        let program = self.old_start.unwrap_or(&[0; SECTOR]);
        let has_room = old_start::merge(&[0; SECTOR], program).is_some();
        if fits && has_room && self.efi.len() as u64 <= efi.sectors * SECTOR as u64 {
            Ok(image)
        } else {
            Err(Error::Size)
        }
    }
}

/// Come preparare la partizione dei dati.
pub struct Data<'a> {
    /// Cartelle da creare, ognuna dopo quella che la contiene.
    pub folders: &'a [&'a str],
    /// Assente se i dati restano in chiaro.
    pub encryption: Option<Encryption<'a>>,
}

/// Con che cosa si apriranno i dati cifrati.
pub struct Encryption<'a> {
    pub phrase: &'a [u8],
    /// Chiave di recupero, che apre gli stessi dati.
    pub recovery: &'a [u8],
    pub cost: Cost,
    /// Fornisce byte imprevedibili.
    pub random: &'a mut dyn FnMut(&mut [u8]) -> Result<(), DiskError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// L'immagine non è quella attesa. Il disco non è cambiato.
    Image(ImageError),
    /// Il sistema non entra nelle partizioni previste. Il disco non è cambiato.
    Size,
    /// Senza firmware UEFI serve tutto il disco: il programma di avvio prenderebbe il posto di quello di un altro sistema.
    /// Il disco non è cambiato.
    Shared,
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
    /// I dati non si possono cifrare.
    Encryption(VolumeError),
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

impl From<VolumeError> for Error {
    fn from(error: VolumeError) -> Self {
        match error {
            VolumeError::Device => Self::Disk,
            error => Self::Encryption(error),
        }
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
/// restituisce falso. `progress` riceve i byte installati e quelli totali.
pub fn install<D: Disk>(
    disk: &mut D,
    plan: &Plan,
    source: &Source<'_>,
    data: Data<'_>,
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
    let [efi, state, boot, system, documents] = [
        partition(Role::Efi)?,
        partition(Role::State)?,
        partition(Role::Boot(Slot::A))?,
        partition(Role::System(Slot::A))?,
        partition(Role::Data)?,
    ];
    source.check(efi, [boot, system])?;
    if source.old_start.is_some() && plan.mode() != Mode::WholeDisk {
        return Err(Error::Shared);
    }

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
    prepare_data(&mut Area::new(disk, documents), data, now)?;

    let mut state_area = &mut Area::new(disk, state);
    let mut state = plan.state(version);
    for _ in COPIES {
        let (sector, data) = state.next_copy();
        state_area.write(sector, &data)?;
        state_area.flush()?;
    }
    if let Some(program) = source.old_start {
        // Per ultimo: questi computer partono senza guardare lo stato.
        old_start::write(disk, program)?;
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
    let mut updater = Updater::new(NewSlot::new(disk, parts), *source.key, image.processor);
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

fn prepare_data<D: Disk>(
    mut area: &mut Area<'_, D>,
    data: Data<'_>,
    now: Now,
) -> Result<(), Error> {
    let Some(encryption) = data.encryption else {
        return create_folders(area, data.folders, now);
    };
    let secrets = [encryption.phrase, encryption.recovery];
    nova_encrypted_volume::format(&mut area, &secrets, encryption.cost, encryption.random)?;
    // Si rilegge tutto, e si prova anche la chiave di recupero: domani sarebbe tardi per scoprire che non apre nulla.
    let header = Header::read(&mut area)?;
    let mut key = None;
    for secret in secrets {
        key = Some(header.unlock(&mut area, secret, encryption.cost.memory)?);
    }
    let key = key.ok_or(Error::Content)?;
    create_folders(EncryptedDisk::new(area, &header, &key)?, data.folders, now)
}

fn create_folders<D: Disk>(area: D, folders: &[&str], now: Now) -> Result<(), Error> {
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
