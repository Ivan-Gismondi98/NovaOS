//! Handle e permessi.
//!
//! Una [`Capability`] unisce un oggetto del kernel e i diritti su di esso. I programmi non la vedono
//! mai: ne conoscono solo l'handle, un numero che vale soltanto nella [`HandleTable`] del loro
//! processo.
//!
//! Da una capability se ne possono derivare altre, con diritti uguali o minori. Chi possiede
//! l'originale può revocarle tutte insieme, ovunque siano finite.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use nova_abi::{CallError, Rights};
use nova_speculation::confine;

/// Numero massimo di derivazioni successive.
const MAX_DEPTH: u8 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityError {
    /// L'handle non esiste, o non esiste più.
    Invalid,
    /// La capability da cui deriva è stata revocata.
    Revoked,
    /// Mancano i diritti richiesti.
    Rights,
    /// Tabella piena, memoria esaurita o troppe derivazioni.
    Limit,
}

impl From<CapabilityError> for CallError {
    fn from(error: CapabilityError) -> Self {
        match error {
            CapabilityError::Invalid => Self::Handle,
            CapabilityError::Revoked => Self::Revoked,
            CapabilityError::Rights => Self::Rights,
            CapabilityError::Limit => Self::Limit,
        }
    }
}

/// Punto di revoca. Una capability derivata vale finché nessuno dei suoi antenati ha cambiato
/// epoca.
struct Grant {
    parent: Option<(Arc<Grant>, u64)>,
    epoch: AtomicU64,
    depth: u8,
}

impl Grant {
    fn is_valid(&self) -> bool {
        let mut grant = self;
        while let Some((parent, epoch)) = &grant.parent {
            if parent.epoch.load(Ordering::SeqCst) != *epoch {
                return false;
            }
            grant = parent;
        }
        true
    }
}

pub struct Capability<T> {
    object: T,
    rights: Rights,
    grant: Arc<Grant>,
}

impl<T> Capability<T> {
    pub fn new(object: T, rights: Rights) -> Self {
        Self {
            object,
            rights,
            grant: Arc::new(Grant {
                parent: None,
                epoch: AtomicU64::new(0),
                depth: 0,
            }),
        }
    }

    pub fn rights(&self) -> Rights {
        self.rights
    }

    /// L'oggetto, senza controlli: serve al kernel per gestire la capability, non per usarla.
    pub fn object(&self) -> &T {
        &self.object
    }

    /// L'oggetto, se la capability è valida e ha i diritti richiesti.
    pub fn check(&self, rights: Rights) -> Result<&T, CapabilityError> {
        if !self.grant.is_valid() {
            Err(CapabilityError::Revoked)
        } else if !self.rights.contains(rights) {
            Err(CapabilityError::Rights)
        } else {
            Ok(&self.object)
        }
    }

    /// Crea una capability revocabile con [`Self::revoke_derived`]. I diritti non possono
    /// aumentare.
    pub fn derive(&self, rights: Rights) -> Result<Self, CapabilityError>
    where
        T: Clone,
    {
        // L'epoca si legge prima del controllo: una revoca nel mezzo vale anche per la nuova.
        let epoch = self.grant.epoch.load(Ordering::SeqCst);
        self.check(rights | Rights::DUPLICATE)?;
        if self.grant.depth == MAX_DEPTH {
            return Err(CapabilityError::Limit);
        }
        Ok(Self {
            object: self.object.clone(),
            rights,
            grant: Arc::new(Grant {
                parent: Some((Arc::clone(&self.grant), epoch)),
                epoch: AtomicU64::new(0),
                depth: self.grant.depth + 1,
            }),
        })
    }

    /// Toglie valore a tutte le capability derivate da questa, anche indirettamente.
    pub fn revoke_derived(&self) {
        self.grant.epoch.fetch_add(1, Ordering::SeqCst);
    }
}

struct Slot<T> {
    /// Cambia a ogni riutilizzo, così un handle chiuso non ne indica mai uno nuovo.
    generation: u32,
    capability: Option<Capability<T>>,
}

/// Handle di un processo.
pub struct HandleTable<T> {
    slots: Vec<Slot<T>>,
    limit: usize,
    used: usize,
}

const SLOT_BITS: u32 = 16;

impl<T> HandleTable<T> {
    /// # Panics
    ///
    /// Se il limite supera 65536.
    #[must_use]
    pub const fn new(limit: usize) -> Self {
        assert!(limit <= 1 << SLOT_BITS, "limite troppo alto");
        Self {
            slots: Vec::new(),
            limit,
            used: 0,
        }
    }

    /// Posti ancora liberi.
    #[must_use]
    pub fn available(&self) -> usize {
        self.limit - self.used
    }

    /// Tutti gli oggetti, senza controlli.
    pub fn objects(&self) -> impl Iterator<Item = &T> {
        let capabilities = self
            .slots
            .iter()
            .filter_map(|slot| slot.capability.as_ref());
        capabilities.map(Capability::object)
    }

    /// Toglie le capability il cui oggetto non soddisfa `keep`. Chi chiama le elimina fuori dal proprio blocco.
    pub fn remove_unless(
        &mut self,
        keep: impl Fn(&T) -> bool,
    ) -> Result<Vec<Capability<T>>, CapabilityError> {
        let mut removed = Vec::new();
        // Prima lo spazio: da qui in poi non può fallire.
        let count = self.objects().filter(|object| !keep(object)).count();
        removed
            .try_reserve_exact(count)
            .map_err(|_| CapabilityError::Limit)?;
        for slot in &mut self.slots {
            let taken = slot
                .capability
                .take_if(|capability| !keep(&capability.object));
            if let Some(capability) = taken {
                slot.generation = slot.generation.checked_add(1).unwrap_or(1);
                self.used -= 1;
                removed.push(capability);
            }
        }
        Ok(removed)
    }

    /// Aggiunge una capability e restituisce il suo handle, mai zero. Se non c'è posto la elimina.
    pub fn insert(&mut self, capability: Capability<T>) -> Result<u64, CapabilityError> {
        if self.used == self.limit {
            return Err(CapabilityError::Limit);
        }
        let free = self.slots.iter().position(|slot| slot.capability.is_none());
        let index = match free {
            Some(index) => index,
            None => {
                self.slots
                    .try_reserve(1)
                    .map_err(|_| CapabilityError::Limit)?;
                self.slots.push(Slot {
                    generation: 1,
                    capability: None,
                });
                self.slots.len() - 1
            }
        };
        let slot = &mut self.slots[index];
        slot.capability = Some(capability);
        self.used += 1;
        Ok(u64::from(slot.generation) << SLOT_BITS | index as u64)
    }

    fn find(&self, handle: u64) -> Result<usize, CapabilityError> {
        let index = (handle & ((1 << SLOT_BITS) - 1)) as usize;
        if index >= self.slots.len() {
            return Err(CapabilityError::Invalid);
        }
        // Il numero viene da un programma.
        let index = confine(index, self.slots.len());
        self.slots
            .get(index)
            .filter(|slot| u64::from(slot.generation) == handle >> SLOT_BITS)
            .filter(|slot| slot.capability.is_some())
            .map(|_| index)
            .ok_or(CapabilityError::Invalid)
    }

    /// Trova una capability senza controllarne validità e diritti: vedere [`Capability::check`].
    pub fn get(&self, handle: u64) -> Result<&Capability<T>, CapabilityError> {
        self.slots[self.find(handle)?]
            .capability
            .as_ref()
            .ok_or(CapabilityError::Invalid)
    }

    /// Toglie una capability: da qui in poi il suo handle non vale più.
    pub fn remove(&mut self, handle: u64) -> Result<Capability<T>, CapabilityError> {
        let index = self.find(handle)?;
        let slot = &mut self.slots[index];
        let capability = slot.capability.take().ok_or(CapabilityError::Invalid)?;
        // Dopo 2^32 riutilizzi dello stesso posto un vecchio numero tornerebbe valido. Zero resta
        // escluso, perché nessun handle deve valere zero.
        slot.generation = slot.generation.checked_add(1).unwrap_or(1);
        self.used -= 1;
        Ok(capability)
    }
}

#[cfg(test)]
mod tests;
