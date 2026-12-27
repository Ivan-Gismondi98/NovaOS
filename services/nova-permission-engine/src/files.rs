//! File con le scelte permanenti e con le regole del firewall.

use alloc::vec;

use nova_program::files::{Error, FileError, Folder, Refusal};
use nova_rt::ipc::{Channel, Handle};

/// Nomi di un file.
pub(crate) struct Names {
    current: &'static [u8],
    /// Copia completa che sostituisce il file in un solo passo.
    new: &'static [u8],
    /// File alterato, conservato per capire che cosa è successo.
    damaged: &'static [u8],
}

pub(crate) const CHOICES: Names = Names {
    current: b"scelte.txt",
    new: b"scelte.nuovo",
    damaged: b"scelte.alterato",
};
pub(crate) const FIREWALL: Names = Names {
    current: b"firewall.txt",
    new: b"firewall.nuovo",
    damaged: b"firewall.alterato",
};
/// Supera quella di un file con il numero massimo di scelte.
const MAX_LENGTH: usize = 1 << 20;
const TRANSFER: usize = 64 << 10;

pub(crate) struct Files(Folder);

impl Files {
    pub(crate) fn open(folder: Handle) -> Result<Self, Error> {
        Folder::new(Channel(folder), TRANSFER).map(Self)
    }

    /// Contenuto del file, vuoto se non esiste. `None` indica un file alterato.
    pub(crate) fn load<T: Default>(
        &mut self,
        names: &Names,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> Result<Option<T>, Error> {
        let mut content = vec![0; MAX_LENGTH];
        match self.0.read_whole(names.current, &mut content) {
            Ok(Some(length)) => {
                let text = str::from_utf8(&content[..length]).ok();
                Ok(text.and_then(parse))
            }
            Ok(None) => Ok(Some(T::default())),
            Err(Error::Refused(Refusal::File(FileError::Damaged))) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn save(&mut self, names: &Names, content: &str) -> Result<(), Error> {
        self.0.replace(names.current, names.new, content.as_bytes())
    }

    /// Conserva il file alterato con un altro nome.
    pub(crate) fn set_aside(&mut self, names: &Names) -> Result<(), Error> {
        self.0.rename(names.current, names.damaged)?;
        self.0.sync()
    }
}
