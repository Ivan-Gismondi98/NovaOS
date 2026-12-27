//! Nome di un volume, da mostrare all'utente prima di aprirlo.
//!
//! Il disco può essere danneggiato o preparato da altri: si leggono pochi settori, e il nome non può contenere
//! caratteri che cambiano l'aspetto del testo vicino.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;

use nova_vfs::{Disk, DiskError};

/// Settori letti al massimo, così un disco alterato non fa attendere chi gestisce anche gli altri.
const MAX_SECTORS: u64 = 256;

/// Legge il nome di un volume di `sectors` settori. È vuoto se manca, se il formato è sconosciuto o se il disco dà
/// errore, e occupa al massimo `limit` byte.
pub fn volume_name<E>(
    sectors: u64,
    limit: usize,
    read: impl FnMut(u64, &mut [u8]) -> Result<(), E>,
) -> String {
    let mut volume = Volume {
        sectors,
        left: MAX_SECTORS,
        read,
    };
    let disk = &mut volume;
    let name = if let Ok(Some(name)) = nova_filesystem::volume_name(&mut &mut *disk) {
        let name = name.split(|byte| *byte == 0).next().unwrap_or_default();
        String::from_utf8_lossy(name).into_owned()
    } else if nova_ntfs::is_present(&mut &mut *disk) == Ok(true) {
        nova_ntfs::volume_name(disk).unwrap_or_default()
    } else {
        nova_fat::volume_name(disk).unwrap_or_default()
    };
    clean(&name, limit)
}

/// Toglie ciò che non si deve mostrare.
fn clean(name: &str, limit: usize) -> String {
    let mut clean = String::new();
    for character in name
        .trim()
        .chars()
        .filter(|character| is_visible(*character))
    {
        if clean.len() + character.len_utf8() > limit {
            break;
        }
        clean.push(character);
    }
    clean.truncate(clean.trim_end().len());
    clean
}

/// Falso per i caratteri di controllo e per quelli che invertono la direzione del testo o non si vedono.
fn is_visible(character: char) -> bool {
    !character.is_control()
        && !matches!(
            character,
            '\u{ad}'
                | '\u{61c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
        )
}

struct Volume<R> {
    sectors: u64,
    /// Settori che si possono ancora leggere.
    left: u64,
    read: R,
}

impl<E, R: FnMut(u64, &mut [u8]) -> Result<(), E>> Disk for &mut Volume<R> {
    fn sectors(&self) -> u64 {
        self.sectors
    }

    fn is_read_only(&self) -> bool {
        true
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let count = target.len().div_ceil(nova_vfs::SECTOR) as u64;
        let end = sector.checked_add(count);
        self.left = self.left.checked_sub(count).ok_or(DiskError)?;
        if end.is_none_or(|end| end > self.sectors) {
            return Err(DiskError);
        }
        (self.read)(sector, target).map_err(|_| DiskError)
    }

    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), DiskError> {
        Err(DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
