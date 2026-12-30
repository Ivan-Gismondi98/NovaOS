//! Le due copie dell'intestazione, all'inizio del volume.

use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::{Disk, DiskError, SECTOR};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::Error;
use crate::keys::{
    Cost, Derivation, HASH, KEY, SALT, SPLIT, VolumeKey, is_same, lock, split_area, stretch, unlock,
};
use crate::metadata::{Fingerprint, Metadata, Segment, Slot, identifier};
use crate::recovery::read_recovery_key;

const FIRST: [u8; 6] = *b"LUKS\xba\xbe";
const SECOND: [u8; 6] = *b"SKUL\xba\xbe";
const VERSION: u16 = 2;
/// Parte binaria. Segue quella in JSON.
pub(crate) const BINARY: usize = 4096;
/// Lunghezze ammesse di una copia: potenze di due tra queste.
pub(crate) const SMALLEST: usize = 16 << 10;
const LARGEST: usize = 4 << 20;
/// Settore della seconda copia, se ha la lunghezza che usano questo programma e `cryptsetup`.
const SECOND_AT: u64 = (SMALLEST / SECTOR) as u64;

// Posti nella parte binaria.
const LENGTH_AT: usize = 8;
pub(crate) const EPOCH_AT: usize = 16;
const ALGORITHM_AT: usize = 72;
const SALT_AT: usize = 104;
const IDENTIFIER_AT: usize = 168;
const OFFSET_AT: usize = 256;
const CHECKSUM_AT: usize = 448;
pub(crate) const CHECKSUM: usize = 64;

/// Byte che precedono i dati in un volume creato qui. È lo spazio che riserva anche `cryptsetup`.
pub const LENGTH: u64 = 16 << 20;
/// Spazio di una chiave: la misura di [`SPLIT`], a blocchi interi.
pub(crate) const AREA: u64 = (SPLIT as u64).next_multiple_of(4096);
const MAX_SECRETS: usize = 32;
/// La chiave dei dati è casuale: per riconoscerla basta il minimo di `cryptsetup`.
const ITERATIONS: u32 = 1000;

/// Intestazione di un volume cifrato. Non contiene segreti.
#[derive(Clone, Debug)]
pub struct Header {
    /// La copia intera, con il testo.
    pub(crate) data: Vec<u8>,
    pub(crate) metadata: Metadata,
    /// Copie da riscrivere: la prima e la seconda.
    is_missing: [bool; 2],
}

/// Vero se il disco è un volume cifrato, anche se poi non si potesse aprire.
pub fn is_encrypted<D: Disk>(disk: &mut D) -> Result<bool, DiskError> {
    if disk.sectors() <= SECOND_AT {
        return Ok(false);
    }
    looks_encrypted(|sector, data| disk.read(sector, data))
}

/// Come [`is_encrypted`], per chi legge solo una parte di un disco, lunga almeno 32 KiB.
///
/// Conta anche la seconda intestazione, se all'inizio non c'è altro: un volume con la prima rovinata non deve sembrare
/// un filesystem da riparare.
pub fn looks_encrypted<E>(
    mut read: impl FnMut(u64, &mut [u8]) -> Result<(), E>,
) -> Result<bool, E> {
    let mut start = [0; 3 * SECTOR];
    read(0, &mut start)?;
    if start.starts_with(&FIRST) {
        return Ok(true);
    }
    // Un volume creato dopo sopra a questo: ext4 si riconosce nel terzo settore, gli altri alla fine del primo.
    if start[2 * SECTOR + 56..].starts_with(&[0x53, 0xef])
        || start[..SECTOR].ends_with(&[0x55, 0xaa])
    {
        return Ok(false);
    }
    let mut second = [0; SECTOR];
    read(SECOND_AT, &mut second)?;
    Ok(second.starts_with(&SECOND))
}

impl Header {
    /// Legge la più recente delle copie intere.
    pub fn read<D: Disk>(disk: &mut D) -> Result<Self, Error> {
        let first = read_copy(disk, 0)?;
        let second = match &first {
            Some(first) => read_copy(disk, first.len())?,
            // La prima non dice più quanto è lunga.
            None => {
                let mut found = None;
                let mut offset = SMALLEST;
                while found.is_none() && offset <= LARGEST {
                    found = read_copy(disk, offset)?;
                    offset *= 2;
                }
                found
            }
        };
        let epoch = |copy: &Option<Vec<u8>>| copy.as_deref().map(epoch);
        let newest = epoch(&first).max(epoch(&second));
        // Una scrittura interrotta lascia due copie intere ma diverse.
        let is_missing = [epoch(&first) != newest, epoch(&second) != newest];
        let data = if is_missing[0] { second } else { first };
        let Some(data) = data else {
            return Err(if is_encrypted(disk)? {
                Error::Damaged
            } else {
                Error::NotEncrypted
            });
        };
        let text = &data[BINARY..];
        let end = text.iter().position(|byte| *byte == 0);
        let metadata = Metadata::parse(&text[..end.unwrap_or(text.len())])?;

        let start = 2 * data.len() as u64;
        let is_inside = metadata.slots.iter().all(|slot| {
            let end = slot.offset.checked_add(slot.length);
            slot.offset >= start && end.is_some_and(|end| end <= metadata.segment.offset)
        });
        if !is_inside {
            return Err(Error::Damaged);
        }
        Ok(Self {
            data,
            metadata,
            is_missing,
        })
    }

    /// Vero se manca una delle due copie, o è vecchia: va riscritta con [`Self::repair`].
    #[must_use]
    pub fn needs_repair(&self) -> bool {
        self.is_missing.contains(&true)
    }

    /// Riscrive la copia rovinata a partire dall'altra.
    pub fn repair<D: Disk>(
        &mut self,
        disk: &mut D,
        mut random: impl FnMut(&mut [u8]) -> Result<(), DiskError>,
    ) -> Result<(), Error> {
        for is_second in [false, true] {
            let is_missing = &mut self.is_missing[usize::from(is_second)];
            if *is_missing {
                let mut salt = [0; CHECKSUM];
                random(&mut salt)?;
                write_copy(disk, &mut self.data.clone(), is_second, &salt)?;
                disk.flush()?;
                *is_missing = false;
            }
        }
        Ok(())
    }

    /// Prova la frase con ogni chiave. Il calcolo usa al massimo `max_memory` KiB.
    pub fn unlock<D: Disk>(
        &self,
        disk: &mut D,
        secret: &[u8],
        max_memory: u32,
    ) -> Result<VolumeKey, Error> {
        self.open_slot(disk, secret, max_memory).map(|(_, key)| key)
    }

    /// Come [`Self::unlock`], con ciò che ha scritto una persona: una chiave di recupero può essere anche in minuscolo o
    /// senza trattini.
    pub fn unlock_typed<D: Disk>(
        &self,
        disk: &mut D,
        secret: &[u8],
        max_memory: u32,
    ) -> Result<VolumeKey, Error> {
        let recovery = str::from_utf8(secret).ok().and_then(read_recovery_key);
        match (self.unlock(disk, secret, max_memory), recovery) {
            (Err(Error::WrongSecret), Some(recovery)) if recovery.as_bytes() != secret => {
                self.unlock(disk, recovery.as_bytes(), max_memory)
            }
            (result, _) => result,
        }
    }

    /// Come [`Self::unlock`], con il numero della chiave che si apre.
    pub(crate) fn open_slot<D: Disk>(
        &self,
        disk: &mut D,
        secret: &[u8],
        max_memory: u32,
    ) -> Result<(u32, VolumeKey), Error> {
        let mut result = Error::WrongSecret;
        for slot in &self.metadata.slots {
            let with = match slot.derivation.derive(secret, max_memory) {
                Ok(with) => with,
                // Un'altra chiave può richiederne di meno.
                Err(error) => {
                    result = error;
                    continue;
                }
            };
            let mut split = split_area();
            disk.read(slot.offset / SECTOR as u64, &mut split)?;
            let key = VolumeKey(unlock(&mut split, &with));
            if self.accepts(&key)? {
                return Ok((slot.number, key));
            }
        }
        Err(result)
    }

    /// Vero se `key` è la chiave di questo volume. Serve quando un disco torna dopo essere sparito.
    pub fn accepts(&self, key: &VolumeKey) -> Result<bool, Error> {
        let expected = &self.metadata.fingerprint;
        let mut hash = [0; HASH];
        stretch(&*key.0, &expected.salt, expected.iterations, &mut hash)?;
        Ok(is_same(&hash, &expected.hash))
    }
}

/// Crea un volume cifrato, che ogni frase di `secrets` apre. **Tutto ciò che il disco conteneva si perde.**
///
/// `random` deve fornire byte imprevedibili. La prima copia dell'intestazione si scrive per ultima: se ci si interrompe
/// prima, il disco risulta vuoto.
pub fn format<D: Disk>(
    disk: &mut D,
    secrets: &[&[u8]],
    cost: Cost,
    mut random: impl FnMut(&mut [u8]) -> Result<(), DiskError>,
) -> Result<(), Error> {
    if disk.is_read_only() {
        return Err(Error::ReadOnly);
    }
    if disk.sectors() <= LENGTH / SECTOR as u64 {
        return Err(Error::TooSmall);
    }
    if !(1..=MAX_SECRETS).contains(&secrets.len()) || secrets.contains(&&[][..]) {
        return Err(Error::Unsupported);
    }
    // Restavano le chiavi e l'intestazione di prima.
    let empty = vec![0; 1 << 20];
    let step = (empty.len() / SECTOR) as u64;
    for sector in (0..LENGTH / SECTOR as u64).step_by(step as usize) {
        disk.write(sector, &empty)?;
    }
    disk.flush()?;

    let mut key = VolumeKey(Zeroizing::new([0; KEY]));
    random(&mut *key.0)?;
    let mut slots = Vec::new();
    for (number, secret) in secrets.iter().enumerate() {
        let mut salt = vec![0; SALT];
        random(&mut salt)?;
        let derivation = Derivation::argon2(cost, salt);
        let with = derivation.derive(secret, cost.memory)?;
        let mut split = Zeroizing::new(split_area());
        random(&mut split)?;
        lock(&key.0, &with, &mut split);
        let slot = Slot {
            number: number as u32,
            offset: 2 * SMALLEST as u64 + number as u64 * AREA,
            length: AREA,
            derivation,
        };
        disk.write(slot.offset / SECTOR as u64, &split)?;
        slots.push(slot);
    }

    let mut salt = vec![0; SALT];
    random(&mut salt)?;
    let mut hash = vec![0; HASH];
    stretch(&*key.0, &salt, ITERATIONS, &mut hash)?;
    let metadata = Metadata {
        slots,
        fingerprint: Fingerprint {
            iterations: ITERATIONS,
            salt,
            hash,
        },
        segment: Segment {
            offset: LENGTH,
            length: None,
            first: 0,
            block: SECTOR as u32,
        },
    };
    let text = metadata.text();
    let mut data = vec![0; SMALLEST];
    let place = data[BINARY..].get_mut(..text.len());
    place
        .ok_or(Error::Unsupported)?
        .copy_from_slice(text.as_bytes());
    data[6..LENGTH_AT].copy_from_slice(&VERSION.to_be_bytes());
    data[LENGTH_AT..EPOCH_AT].copy_from_slice(&(SMALLEST as u64).to_be_bytes());
    data[EPOCH_AT..][..8].copy_from_slice(&1_u64.to_be_bytes());
    data[ALGORITHM_AT..][..6].copy_from_slice(b"sha256");
    let mut own = [0; 16];
    random(&mut own)?;
    let own = identifier(own);
    data[IDENTIFIER_AT..][..own.len()].copy_from_slice(own.as_bytes());

    for is_second in [true, false] {
        let mut salt = [0; CHECKSUM];
        random(&mut salt)?;
        write_copy(disk, &mut data, is_second, &salt)?;
        disk.flush()?;
    }
    Ok(())
}

/// La copia che comincia a `offset`, se è intera.
fn read_copy<D: Disk>(disk: &mut D, offset: usize) -> Result<Option<Vec<u8>>, Error> {
    let start = (offset / SECTOR) as u64;
    let sectors = disk.sectors();
    let has_room = |length: usize| start + (length / SECTOR) as u64 <= sectors;
    if !has_room(BINARY) {
        return Ok(None);
    }
    let mut data = vec![0; BINARY];
    disk.read(start, &mut data)?;
    let magic = if offset == 0 { FIRST } else { SECOND };
    let length = number(&data, LENGTH_AT);
    let is_length = |length: &usize| {
        length.is_power_of_two() && (SMALLEST..=LARGEST).contains(length) && has_room(*length)
    };
    let length = usize::try_from(length).ok().filter(is_length);
    let is_expected = data.starts_with(&magic)
        && data[6..LENGTH_AT] == VERSION.to_be_bytes()
        && number(&data, OFFSET_AT) == offset as u64
        && data[ALGORITHM_AT..].starts_with(b"sha256\0");
    let Some(length) = length.filter(|_| is_expected) else {
        return Ok(None);
    };
    data.resize(length, 0);
    disk.read(start + (BINARY / SECTOR) as u64, &mut data[BINARY..])?;
    let expected: [u8; HASH] = checksum(&data);
    Ok((data[CHECKSUM_AT..][..HASH] == expected).then_some(data))
}

pub(crate) fn write_copy<D: Disk>(
    disk: &mut D,
    data: &mut [u8],
    is_second: bool,
    salt: &[u8; CHECKSUM],
) -> Result<(), Error> {
    let offset = if is_second { data.len() } else { 0 };
    let magic = if is_second { SECOND } else { FIRST };
    data[..magic.len()].copy_from_slice(&magic);
    data[OFFSET_AT..][..8].copy_from_slice(&(offset as u64).to_be_bytes());
    data[SALT_AT..][..CHECKSUM].copy_from_slice(salt);
    data[CHECKSUM_AT..][..CHECKSUM].fill(0);
    let sum = checksum(data);
    data[CHECKSUM_AT..][..HASH].copy_from_slice(&sum);
    disk.write((offset / SECTOR) as u64, data)?;
    Ok(())
}

/// Si calcola con il proprio posto a zero.
fn checksum(data: &[u8]) -> [u8; HASH] {
    Sha256::new()
        .chain_update(&data[..CHECKSUM_AT])
        .chain_update([0; CHECKSUM])
        .chain_update(&data[CHECKSUM_AT + CHECKSUM..])
        .finalize()
        .into()
}

/// Cresce a ogni modifica.
pub(crate) fn epoch(data: &[u8]) -> u64 {
    number(data, EPOCH_AT)
}

fn number(data: &[u8], place: usize) -> u64 {
    data[place..]
        .first_chunk()
        .map_or(0, |bytes| u64::from_be_bytes(*bytes))
}
