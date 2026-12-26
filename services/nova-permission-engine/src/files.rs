//! File con le scelte permanenti.

use alloc::vec;

use nova_permissions::Choices;
use nova_program::files::{Error, FileError, Folder, Refusal};
use nova_rt::ipc::{Channel, Handle};

const FILE: &[u8] = b"scelte.txt";
/// Copia completa che sostituisce il file in un solo passo.
const NEW: &[u8] = b"scelte.nuovo";
/// File alterato, conservato per capire che cosa è successo.
const DAMAGED: &[u8] = b"scelte.alterato";
/// Supera quella di un file con il numero massimo di scelte.
const MAX_LENGTH: usize = 1 << 20;
const TRANSFER: usize = 64 << 10;

pub(crate) struct Files(Folder);

impl Files {
    pub(crate) fn open(folder: Handle) -> Result<Self, Error> {
        Folder::new(Channel(folder), TRANSFER).map(Self)
    }

    /// Scelte salvate, nessuna se il file non esiste. `None` indica un file alterato.
    pub(crate) fn load(&mut self) -> Result<Option<Choices>, Error> {
        let mut content = vec![0; MAX_LENGTH];
        match self.0.read_whole(FILE, &mut content) {
            Ok(Some(length)) => {
                let text = str::from_utf8(&content[..length]).ok();
                Ok(text.and_then(Choices::parse))
            }
            Ok(None) => Ok(Some(Choices::default())),
            Err(Error::Refused(Refusal::File(FileError::Damaged))) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn save(&mut self, content: &str) -> Result<(), Error> {
        self.0.replace(FILE, NEW, content.as_bytes())
    }

    /// Conserva il file alterato con un altro nome.
    pub(crate) fn set_aside(&mut self) -> Result<(), Error> {
        self.0.rename(FILE, DAMAGED)?;
        self.0.sync()
    }
}
