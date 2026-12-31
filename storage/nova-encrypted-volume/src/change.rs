//! Cambio di una frase, o della chiave di recupero, di un volume in uso. I dati non si riscrivono.

use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::{Disk, DiskError, SECTOR};
use zeroize::Zeroizing;

use crate::Error;
use crate::header::{
    AREA, BINARY, CHECKSUM, EPOCH_AT, Header, LENGTH, SMALLEST, epoch, write_copy,
};
use crate::keys::{Cost, Derivation, SALT, VolumeKey, lock, split_area, unlock};
use crate::metadata::Slot;

/// Quali segreti smettono di aprire il volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replaced {
    /// Quello con cui si chiede il cambio.
    Same,
    /// Tutti gli altri: per chi ha dimenticato la frase ma ha la chiave di recupero, o il contrario.
    Others,
}

impl Header {
    /// Aggiunge `new` e toglie i segreti indicati da `replaced`. `current` deve aprire il volume. Restituisce la chiave dei
    /// dati, che non cambia.
    ///
    /// Fino all'ultimo resta valido ciò che valeva prima: chi si interrompe trova un volume che si apre con i segreti di
    /// prima, oppure con quelli di dopo. Riguarda solo i volumi creati da [`crate::format`]: di quelli preparati da altri
    /// si potrebbe perdere qualcosa.
    ///
    /// Provare `new` costerà quanto provare `current`: al massimo `max_memory` KiB.
    pub fn replace<D: Disk>(
        &mut self,
        disk: &mut D,
        current: &[u8],
        new: &[u8],
        replaced: Replaced,
        max_memory: u32,
        mut random: impl FnMut(&mut [u8]) -> Result<(), DiskError>,
    ) -> Result<VolumeKey, Error> {
        if disk.is_read_only() {
            return Err(Error::ReadOnly);
        }
        if new.is_empty() || !self.is_own() {
            return Err(Error::Unsupported);
        }
        let (current, key) = self.open_slot(disk, current, max_memory)?;
        let mut opened = self.metadata.slots.iter();
        let opened = opened.find(|slot| slot.number == current);
        let Some(Derivation::Argon2 { cost, .. }) = opened.map(|slot| &slot.derivation) else {
            return Err(Error::Unsupported);
        };
        let cost = *cost;
        if self.needs_repair() {
            self.repair(disk, &mut random)?;
        }

        let slot = self.free_slot(cost, &mut random)?;
        let with = slot.derivation.derive(new, max_memory)?;
        let mut split = Zeroizing::new(split_area());
        random(&mut split)?;
        lock(&key.0, &with, &mut split);
        let start = slot.offset / SECTOR as u64;
        disk.write(start, &split)?;
        disk.flush()?;
        // Se il disco non ha scritto davvero, i segreti di prima sono ancora gli unici.
        split.fill(0);
        disk.read(start, &mut split)?;
        if unlock(&mut split, &with)[..] != key.0[..] {
            return Err(Error::Device);
        }

        let mut changed = self.clone();
        let is_kept = |slot: &Slot| (slot.number == current) == (replaced == Replaced::Others);
        let (mut kept, removed): (Vec<_>, Vec<_>) =
            self.metadata.slots.iter().cloned().partition(is_kept);
        kept.push(slot);
        kept.sort_by_key(|slot| slot.number);
        changed.metadata.slots = kept;
        let text = changed.metadata.text();
        let place = changed.data[BINARY..].get_mut(..text.len());
        place
            .ok_or(Error::Unsupported)?
            .copy_from_slice(text.as_bytes());
        changed.data[BINARY + text.len()..].fill(0);
        let next = epoch(&self.data).checked_add(1).ok_or(Error::Damaged)?;
        changed.data[EPOCH_AT..][..8].copy_from_slice(&next.to_be_bytes());
        for is_second in [true, false] {
            let mut salt = [0; CHECKSUM];
            random(&mut salt)?;
            write_copy(disk, &mut changed.data, is_second, &salt)?;
            disk.flush()?;
        }
        *self = changed;

        // Le chiavi tolte si aprirebbero ancora con il segreto di prima, se qualcuno rimettesse l'intestazione vecchia.
        let mut noise = split_area();
        for slot in removed {
            random(&mut noise)?;
            disk.write(slot.offset / SECTOR as u64, &noise)?;
        }
        disk.flush()?;
        Ok(key)
    }

    /// Vero se l'intestazione contiene solo ciò che scrive [`crate::format`].
    fn is_own(&self) -> bool {
        let text = self.metadata.text();
        self.data.len() == SMALLEST
            && self.metadata.segment.offset == LENGTH
            && self.metadata.slots.iter().all(|slot| slot.length == AREA)
            && self.data[BINARY..].starts_with(text.as_bytes())
            && self.data[BINARY + text.len()..]
                .iter()
                .all(|byte| *byte == 0)
    }

    /// Un numero e un posto che nessuna chiave usa.
    fn free_slot(
        &self,
        cost: Cost,
        random: &mut impl FnMut(&mut [u8]) -> Result<(), DiskError>,
    ) -> Result<Slot, Error> {
        let slots = &self.metadata.slots;
        let number = (0..).find(|number| slots.iter().all(|slot| slot.number != *number));
        let mut places = (2 * SMALLEST as u64..=LENGTH - AREA).step_by(AREA as usize);
        let is_free = |offset: &u64| {
            slots
                .iter()
                .all(|slot| offset + AREA <= slot.offset || slot.offset + slot.length <= *offset)
        };
        let mut salt = vec![0; SALT];
        random(&mut salt)?;
        Ok(Slot {
            number: number.ok_or(Error::Unsupported)?,
            offset: places.find(is_free).ok_or(Error::Unsupported)?,
            length: AREA,
            derivation: Derivation::argon2(cost, salt),
        })
    }
}
