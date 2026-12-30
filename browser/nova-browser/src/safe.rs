//! Ciò che il browser conserva cifrato, con una chiave che sta tra i segreti dell'utente: senza la sua password non si legge,
//! e ogni modifica si riconosce.

use std::path::{Path, PathBuf};
use std::{fs, io};

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use nova_engine_client::{MAX_COOKIES, MAX_PROGRAMS};
use zeroize::Zeroizing;

pub const KEY: usize = 32;
const NONCE: usize = 24;
/// Byte che la cifratura aggiunge in fondo.
const TAG: usize = 16;

/// Un file cifrato.
pub(crate) struct Kind {
    name: &'static str,
    /// Autenticato con il contenuto: un file non può prendere il posto di un altro.
    context: &'static [u8],
    /// Byte del contenuto.
    most: usize,
}

pub(crate) const COOKIES: Kind = Kind {
    name: "cookie",
    context: b"nova-browser cookie 1",
    most: MAX_COOKIES,
};
pub(crate) const PROGRAMS: Kind = Kind {
    name: "programmi",
    context: b"nova-browser programmi 1",
    most: MAX_PROGRAMS,
};

/// Byte della cronologia.
pub(crate) const MAX_HISTORY: usize = 2 << 20;
pub(crate) const HISTORY: Kind = Kind {
    name: "cronologia",
    context: b"nova-browser cronologia 1",
    most: MAX_HISTORY,
};

/// Riempie di byte casuali.
pub type Random = Box<dyn FnMut(&mut [u8]) -> io::Result<()>>;

/// La cartella del browser e ciò che serve per cifrare.
pub struct Safe {
    pub folder: PathBuf,
    pub key: Zeroizing<[u8; KEY]>,
    pub random: Random,
}

impl Safe {
    /// Assente se non c'è, è alterato o ha un'altra chiave.
    pub(crate) fn read(&self, kind: &Kind) -> Option<Vec<u8>> {
        let file = self.folder.join(kind.name);
        let most = (NONCE + kind.most + TAG) as u64;
        let is_short = fs::metadata(&file).is_ok_and(|data| data.len() <= most);
        let data = is_short.then(|| fs::read(&file).ok()).flatten()?;
        let (nonce, msg) = data.split_first_chunk::<NONCE>()?;
        let aad = kind.context;
        let payload = Payload { msg, aad };
        self.cipher().decrypt(&XNonce::from(*nonce), payload).ok()
    }

    /// Un'interruzione lascia il contenuto di prima o quello nuovo, mai metà.
    pub(crate) fn write(&mut self, kind: &Kind, content: &[u8]) -> io::Result<()> {
        if content.is_empty() {
            return self.remove(kind);
        }
        let mut nonce = [0; NONCE];
        (self.random)(&mut nonce)?;
        let payload = Payload {
            msg: content,
            aad: kind.context,
        };
        let encrypted = self.cipher().encrypt(&XNonce::from(nonce), payload);
        let mut data = nonce.to_vec();
        data.extend(encrypted.map_err(|_| io::ErrorKind::InvalidInput)?);
        let file = self.folder.join(kind.name);
        let new: &Path = &file.with_extension("nuovo");
        fs::write(new, data)?;
        fs::rename(new, &file)
    }

    pub(crate) fn remove(&self, kind: &Kind) -> io::Result<()> {
        // Resta se la scrittura si è interrotta a metà.
        let file = self.folder.join(kind.name);
        let _ = fs::remove_file(file.with_extension("nuovo"));
        match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&*self.key).into())
    }
}
