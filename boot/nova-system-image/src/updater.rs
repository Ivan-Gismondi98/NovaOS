//! Scrittura di una nuova versione nel posto che non si usa.

use alloc::vec;
use alloc::vec::Vec;

use nova_boot_slots::{Sector, State, Version};
use nova_package::PublicKey;

use crate::{BLOCK, EMPTY, Image, ImageError, Processor, fingerprint, is_empty};

/// Partizioni che l'installazione può raggiungere.
pub trait Target {
    type Error;

    fn read_state(&mut self, sector: u64, data: &mut Sector) -> Result<(), Self::Error>;
    /// Scrive una copia dello stato e la rende permanente.
    fn write_state(&mut self, sector: u64, data: &Sector) -> Result<(), Self::Error>;
    /// Blocchi interi della partizione di avvio (0) o di quella dei programmi (1) nel posto libero.
    fn blocks(&self, part: usize) -> u32;
    fn read(&mut self, part: usize, block: u32, data: &mut [u8]) -> Result<(), Self::Error>;
    fn write(&mut self, part: usize, block: u32, data: &[u8]) -> Result<(), Self::Error>;
    /// Rende permanente ciò che è stato scritto nelle due partizioni.
    fn flush(&mut self) -> Result<(), Self::Error>;
}

/// Motivo per cui una richiesta non ha avuto effetto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Image(ImageError),
    /// È per i computer con quest'altro processore.
    Processor(Processor),
    /// Un blocco non corrisponde alla sua impronta. L'operazione è annullata.
    Content,
    /// Non è successiva a questa, in uso.
    Older(Version),
    /// Non entra nelle partizioni.
    Size,
    /// La versione in esecuzione non è ancora confermata.
    Trial,
    /// Non c'è un'operazione in corso, oppure non è completa.
    Order,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    Target(E),
    /// Lo stato delle versioni non si può leggere.
    State,
    Refused(Refusal),
}

impl<E> From<E> for Error<E> {
    fn from(error: E) -> Self {
        Self::Target(error)
    }
}

struct Progress {
    image: Image,
    /// Prossimo blocco, contando quelli di entrambe le partizioni.
    next: usize,
    /// Parte già arrivata di quel blocco.
    block: Vec<u8>,
}

/// Finché l'immagine non è completa e controllata, il posto risulta vuoto e non si può avviare.
pub struct Updater<T> {
    pub(crate) target: T,
    key: PublicKey,
    processor: Processor,
    progress: Option<Progress>,
}

impl<T: Target> Updater<T> {
    /// `key` firma le versioni accettate, che devono essere per `processor`.
    pub fn new(target: T, key: PublicKey, processor: Processor) -> Self {
        Self {
            target,
            key,
            processor,
            progress: None,
        }
    }

    pub fn state(&mut self) -> Result<State, Error<T::Error>> {
        let target = &mut self.target;
        State::read(|sector, data: &mut Sector| target.read_state(sector, data)).map_err(|error| {
            match error {
                nova_boot_slots::Error::Disk(error) => Error::Target(error),
                nova_boot_slots::Error::Damaged => Error::State,
            }
        })
    }

    fn save(&mut self, mut state: State) -> Result<(), Error<T::Error>> {
        let (sector, data) = state.next_copy();
        Ok(self.target.write_state(sector, &data)?)
    }

    /// Controlla l'intestazione e libera il posto. Restituisce la nuova versione.
    pub fn begin(&mut self, head: &[u8]) -> Result<Version, Error<T::Error>> {
        self.progress = None;
        let refuse = |refusal| Err(Error::Refused(refusal));
        let image = match Image::parse(head, &self.key) {
            Ok(image) => image,
            Err(error) => return refuse(Refusal::Image(error)),
        };
        if image.processor != self.processor {
            return refuse(Refusal::Processor(image.processor));
        }
        let mut state = self.state()?;
        let current = state.system(state.active()).version;
        if image.version <= current {
            return refuse(Refusal::Older(current));
        }
        if (0..2).any(|part| image.parts[part] > self.target.blocks(part)) {
            return refuse(Refusal::Size);
        }
        if state.begin_update().is_err() {
            return refuse(Refusal::Trial);
        }
        self.save(state)?;
        let version = image.version;
        self.progress = Some(Progress {
            image,
            next: 0,
            block: Vec::with_capacity(BLOCK),
        });
        self.skip_empty()?;
        Ok(version)
    }

    /// Riceve la parte successiva del contenuto. Scrive un blocco solo quando è completo e corretto.
    pub fn receive(&mut self, mut data: &[u8]) -> Result<(), Error<T::Error>> {
        while !data.is_empty() {
            let Some(progress) = &mut self.progress else {
                return Err(Error::Refused(Refusal::Order));
            };
            let Some(expected) = progress.image.fingerprints.get(progress.next).copied() else {
                return self.abandon();
            };
            let count = data.len().min(BLOCK - progress.block.len());
            let (part, rest) = data.split_at(count);
            progress.block.extend_from_slice(part);
            data = rest;
            if progress.block.len() < BLOCK {
                return Ok(());
            }
            if fingerprint(&progress.block) != expected {
                return self.abandon();
            }
            let mut block = core::mem::take(&mut progress.block);
            self.write_next(&mut block, expected)?;
            block.clear();
            if let Some(progress) = &mut self.progress {
                progress.block = block;
            }
            self.skip_empty()?;
        }
        Ok(())
    }

    /// I blocchi vuoti non arrivano, ma vanno scritti: il posto contiene ancora una versione precedente.
    fn skip_empty(&mut self) -> Result<(), Error<T::Error>> {
        let mut block = Vec::new();
        while let Some(progress) = &self.progress
            && progress.image.fingerprints.get(progress.next) == Some(&EMPTY)
        {
            if block.is_empty() {
                block = vec![0; BLOCK];
            }
            self.write_next(&mut block, EMPTY)?;
        }
        Ok(())
    }

    /// Scrive il prossimo blocco e lo rilegge. Uno già vuoto non si riscrive: di solito sono la maggior
    /// parte.
    fn write_next(&mut self, block: &mut [u8], expected: [u8; 32]) -> Result<(), Error<T::Error>> {
        let Some(progress) = &mut self.progress else {
            return Err(Error::Refused(Refusal::Order));
        };
        let index = progress.next as u32;
        let (part, position) = match index.checked_sub(progress.image.parts[0]) {
            Some(position) => (1, position),
            None => (0, index),
        };
        progress.next += 1;
        if expected == EMPTY {
            self.target.read(part, position, block)?;
            if is_empty(block) {
                return Ok(());
            }
            block.fill(0);
        }
        self.target.write(part, position, block)?;
        self.target.read(part, position, block)?;
        let is_same = if expected == EMPTY {
            is_empty(block)
        } else {
            fingerprint(block) == expected
        };
        if is_same { Ok(()) } else { self.abandon() }
    }

    fn abandon(&mut self) -> Result<(), Error<T::Error>> {
        self.cancel();
        Err(Error::Refused(Refusal::Content))
    }

    /// Completa l'installazione: il prossimo avvio proverà la nuova versione, che viene restituita.
    pub fn commit(&mut self) -> Result<Version, Error<T::Error>> {
        let is_complete = |progress: &Progress| {
            progress.next == progress.image.fingerprints.len() && progress.block.is_empty()
        };
        let Some(progress) = self.progress.take_if(|progress| is_complete(progress)) else {
            return Err(Error::Refused(Refusal::Order));
        };
        let version = progress.image.version;
        self.target.flush()?;
        let mut state = self.state()?;
        if state.finish_update(version).is_err() {
            return Err(Error::Refused(Refusal::Order));
        }
        self.save(state)?;
        Ok(version)
    }

    /// Abbandona ciò che è arrivato: il posto resta vuoto.
    pub fn cancel(&mut self) {
        self.progress = None;
    }
}
