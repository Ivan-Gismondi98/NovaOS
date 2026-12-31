//! I dati di un disco, anche se sono cifrati.

use alloc::boxed::Box;

use nova_encrypted_volume::{EncryptedDisk, Error as VolumeError, Header};
use nova_filesystem::{Disk, DiskError, Ext4FileSystem};
use nova_installer::Area;

use crate::{Error, Report};

impl From<VolumeError> for Error {
    fn from(error: VolumeError) -> Self {
        match error {
            VolumeError::WrongSecret => Self::WrongSecret,
            VolumeError::Memory => Self::Memory,
            VolumeError::Device => Self::Disk,
            VolumeError::Damaged | VolumeError::TooSmall => Self::Missing,
            VolumeError::NotEncrypted | VolumeError::Unsupported | VolumeError::ReadOnly => {
                Self::NotAllowed
            }
        }
    }
}

/// Apre i dati cifrati con la frase o con la chiave di recupero, scritta anche in minuscolo o senza trattini. Il disco non
/// cambia. Il calcolo usa al massimo `max_memory` KiB.
///
/// Da qui in poi le altre funzioni leggono e correggono i dati con questo `report`. Il volume resta cifrato.
pub fn unlock<D: Disk>(
    disk: &mut D,
    report: &mut Report,
    secret: &[u8],
    max_memory: u32,
) -> Result<(), Error> {
    if !report.is_encrypted {
        return Err(Error::NotAllowed);
    }
    let mut area = Area::read_only(disk, report.parts.data);
    let header = Header::read(&mut &mut area)?;
    let key = header.unlock_typed(&mut &mut area, secret, max_memory)?;
    report.set_key(disk, key)
}

impl Report {
    /// Dopo una correzione il disco si esamina di nuovo: i dati già aperti con `old` restano aperti, se sono gli stessi.
    pub fn keep_open<D: Disk>(&mut self, disk: &mut D, old: &Self) {
        if let Some(key) = old.key.clone().filter(|_| self.is_encrypted) {
            // Altrimenti serve di nuovo la frase.
            let _ = self.set_key(disk, key);
        }
    }

    fn set_key<D: Disk>(
        &mut self,
        disk: &mut D,
        key: nova_encrypted_volume::VolumeKey,
    ) -> Result<(), Error> {
        let old = self.key.replace(key);
        let mut area = Area::read_only(disk, self.parts.data);
        match self.open_data(&mut area) {
            Ok(data) => {
                // In sola lettura l'ora non serve.
                self.has_data = Ext4FileSystem::mount(data, || 0).is_ok();
                Ok(())
            }
            Err(error) => {
                self.key = old;
                Err(error)
            }
        }
    }

    /// Il contenuto della partizione dei dati. Su una cifrata e chiusa una riparazione cancellerebbe tutto.
    pub(crate) fn open_data<D: Disk>(&self, mut partition: D) -> Result<Contents<D>, Error> {
        if !self.is_encrypted {
            return Ok(Contents::Plain(partition));
        }
        let key = self.key.as_ref().ok_or(Error::Encrypted)?;
        let header = Header::read(&mut partition)?;
        if !header.accepts(key)? {
            return Err(Error::Changed);
        }
        let disk = EncryptedDisk::new(partition, &header, key)?;
        Ok(Contents::Encrypted(Box::new(disk)))
    }
}

/// Chi controlla e corregge i dati vede sempre un disco in chiaro.
pub(crate) enum Contents<D> {
    Plain(D),
    Encrypted(Box<EncryptedDisk<D>>),
}

impl<D: Disk> Disk for Contents<D> {
    fn sectors(&self) -> u64 {
        match self {
            Self::Plain(disk) => disk.sectors(),
            Self::Encrypted(disk) => disk.sectors(),
        }
    }

    fn is_read_only(&self) -> bool {
        match self {
            Self::Plain(disk) => disk.is_read_only(),
            Self::Encrypted(disk) => disk.is_read_only(),
        }
    }

    fn block(&self) -> u32 {
        match self {
            Self::Plain(disk) => disk.block(),
            Self::Encrypted(disk) => disk.block(),
        }
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        match self {
            Self::Plain(disk) => disk.read(sector, target),
            Self::Encrypted(disk) => disk.read(sector, target),
        }
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        match self {
            Self::Plain(disk) => disk.write(sector, source),
            Self::Encrypted(disk) => disk.write(sector, source),
        }
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        match self {
            Self::Plain(disk) => disk.flush(),
            Self::Encrypted(disk) => disk.flush(),
        }
    }
}
