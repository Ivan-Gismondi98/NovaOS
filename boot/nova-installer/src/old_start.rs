//! Avvio dai computer senza firmware UEFI, che eseguono il primo settore del disco.
//!
//! Il programma di Limine occupa quel settore e lo spazio tra la tabella delle partizioni e la prima di esse. Da lì trova
//! `limine-bios.sys` e la sua configurazione, nella prima partizione che li contiene: il volume di avvio del primo posto.

use core::ops::Range;

use nova_filesystem::Disk;
use nova_install_plan::ALIGNMENT;
use nova_partition::SECTOR;

use crate::Error;

/// Primo settore libero: la tabella delle partizioni ne occupa 34.
pub const POSITION: u64 = 34;

/// Byte del primo settore che contengono il programma. Seguono l'identificatore del disco e le partizioni.
const CODE: usize = 440;

/// Nuovo primo settore, con le partizioni di quello attuale, e ciò che va scritto da [`POSITION`]. `None` se il programma
/// non entra prima della prima partizione.
#[must_use]
pub fn merge<'a>(sector: &[u8; SECTOR], program: &'a [u8]) -> Option<([u8; SECTOR], &'a [u8])> {
    /// Dove il primo settore indica la posizione del resto.
    const REST: usize = 0x1a4;
    /// Data scritta da alcuni sistemi, identificatore del disco e partizioni.
    const KEPT: [Range<usize>; 2] = [218..224, CODE..510];
    let (first, rest) = program.split_first_chunk()?;
    if rest.len() as u64 > (ALIGNMENT - POSITION) * SECTOR as u64 {
        return None;
    }
    let mut new: [u8; SECTOR] = *first;
    let position = POSITION * SECTOR as u64;
    new[REST..][..8].copy_from_slice(&position.to_le_bytes());
    for part in KEPT {
        new[part.clone()].copy_from_slice(&sector[part]);
    }
    Some((new, rest))
}

/// Rende il disco avviabile. Il primo settore si scrive per ultimo: prima, il disco non parte. **Sostituisce il programma di
/// avvio che c'era.**
pub fn write<D: Disk>(disk: &mut D, program: &[u8]) -> Result<(), Error> {
    let mut sector = [0; SECTOR];
    disk.read(0, &mut sector)?;
    let (new, rest) = merge(&sector, program).ok_or(Error::Size)?;
    for (position, part) in (POSITION..).zip(rest.chunks(SECTOR)) {
        let mut data = [0; SECTOR];
        data[..part.len()].copy_from_slice(part);
        write_sector(disk, position, &data)?;
    }
    disk.flush()?;
    write_sector(disk, 0, &new)?;
    Ok(disk.flush()?)
}

/// Vero se nel primo settore non c'è un programma di avvio, di NOVA OS o di un altro sistema.
pub fn is_absent<D: Disk>(disk: &mut D) -> Result<bool, Error> {
    let mut sector = [0; SECTOR];
    disk.read(0, &mut sector)?;
    Ok(sector[..CODE].iter().all(|byte| *byte == 0))
}

/// Vero se il primo settore contiene già questo programma.
pub fn is_present<D: Disk>(disk: &mut D, program: &[u8]) -> Result<bool, Error> {
    let mut sector = [0; SECTOR];
    disk.read(0, &mut sector)?;
    Ok(merge(&sector, program).is_some_and(|(new, _)| new == sector))
}

/// Il disco non parte più da qui, finché non si chiama [`write`]. Le partizioni restano.
pub fn clear<D: Disk>(disk: &mut D) -> Result<(), Error> {
    let mut sector = [0; SECTOR];
    disk.read(0, &mut sector)?;
    sector[..CODE].fill(0);
    write_sector(disk, 0, &sector)?;
    Ok(disk.flush()?)
}

/// Scrive e controlla rileggendo.
fn write_sector<D: Disk>(disk: &mut D, position: u64, data: &[u8; SECTOR]) -> Result<(), Error> {
    disk.write(position, data)?;
    let mut found = [0; SECTOR];
    disk.read(position, &mut found)?;
    if found == *data {
        Ok(())
    } else {
        Err(Error::Content)
    }
}
