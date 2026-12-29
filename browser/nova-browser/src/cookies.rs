//! I cookie dei siti tra una finestra e l'altra. Vivono nel motore; qui se ne conserva una copia, che nessuno interpreta.
//!
//! Sul disco va solo la parte con una scadenza, cifrata con una chiave che sta tra i segreti dell'utente: senza la sua
//! password non si legge. Senza chiave non si scrive niente.

use std::path::{Path, PathBuf};
use std::{fs, io, mem};

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use nova_engine_client::MAX_COOKIES;
use zeroize::{Zeroize, Zeroizing};

pub const KEY: usize = 32;
const NONCE: usize = 24;
/// Byte che la cifratura aggiunge in fondo.
const TAG: usize = 16;
/// Autenticato con il contenuto: un file di un altro formato non si apre.
const CONTEXT: &[u8] = b"nova-browser cookie 1";

/// Riempie di byte casuali.
pub type Random = Box<dyn FnMut(&mut [u8]) -> io::Result<()>>;

/// Dove si conservano.
pub struct Safe {
    pub file: PathBuf,
    pub key: Zeroizing<[u8; KEY]>,
    pub random: Random,
}

impl Safe {
    /// Assente se non c'è, è alterato o ha un'altra chiave.
    fn read(&self) -> Option<String> {
        let most = (NONCE + MAX_COOKIES + TAG) as u64;
        let is_short = fs::metadata(&self.file).is_ok_and(|data| data.len() <= most);
        let data = is_short.then(|| fs::read(&self.file).ok()).flatten()?;
        let (nonce, msg) = data.split_first_chunk::<NONCE>()?;
        let payload = Payload { msg, aad: CONTEXT };
        let content = self.cipher().decrypt(&XNonce::from(*nonce), payload).ok()?;
        String::from_utf8(content).ok()
    }

    /// Un'interruzione lascia i cookie di prima o quelli nuovi, mai metà.
    fn write(&mut self, content: &str) -> io::Result<()> {
        if content.is_empty() {
            return self.remove();
        }
        let mut nonce = [0; NONCE];
        (self.random)(&mut nonce)?;
        let payload = Payload {
            msg: content.as_bytes(),
            aad: CONTEXT,
        };
        let encrypted = self.cipher().encrypt(&XNonce::from(nonce), payload);
        let mut data = nonce.to_vec();
        data.extend(encrypted.map_err(|_| io::ErrorKind::InvalidInput)?);
        let new: &Path = &self.file.with_extension("nuovo");
        fs::write(new, data)?;
        fs::rename(new, &self.file)
    }

    fn remove(&self) -> io::Result<()> {
        // Resta se la scrittura si è interrotta a metà.
        let _ = fs::remove_file(self.file.with_extension("nuovo"));
        match fs::remove_file(&self.file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&*self.key).into())
    }
}

#[derive(Default)]
pub(crate) struct Cookies {
    safe: Option<Safe>,
    /// Gli ultimi ricevuti, da ridare a un motore nuovo.
    lasting: String,
    passing: String,
}

impl Cookies {
    /// Quelli dell'ultima volta. Se l'utente non li vuole, si elimina ciò che resta.
    pub(crate) fn open(safe: Safe, is_wanted: bool) -> Self {
        let lasting = if is_wanted {
            safe.read().unwrap_or_default()
        } else {
            if let Err(error) = safe.remove() {
                eprintln!("cookie non eliminati: {error}");
            }
            String::new()
        };
        Self {
            safe: Some(safe),
            lasting,
            passing: String::new(),
        }
    }

    pub(crate) fn can_last(&self) -> bool {
        self.safe.is_some()
    }

    /// Da ridare a un motore appena avviato.
    pub(crate) fn groups(&self) -> impl Iterator<Item = String> {
        let groups = [&self.lasting, &self.passing].into_iter();
        groups.filter(|group| !group.is_empty()).cloned()
    }

    pub(crate) fn update(
        &mut self,
        lasting: String,
        passing: String,
        is_wanted: bool,
    ) -> io::Result<()> {
        self.passing.zeroize();
        self.passing = passing;
        let mut old = mem::replace(&mut self.lasting, lasting);
        let is_new = old != self.lasting;
        old.zeroize();
        if is_new && is_wanted {
            self.save()
        } else {
            Ok(())
        }
    }

    pub(crate) fn save(&mut self) -> io::Result<()> {
        let content = &self.lasting;
        self.safe
            .as_mut()
            .map_or(Ok(()), |safe| safe.write(content))
    }

    /// Dal disco soltanto: la finestra aperta li tiene.
    pub(crate) fn erase(&self) -> io::Result<()> {
        self.safe.as_ref().map_or(Ok(()), Safe::remove)
    }

    pub(crate) fn clear(&mut self) -> io::Result<()> {
        self.lasting.zeroize();
        self.passing.zeroize();
        self.erase()
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
mod tests {
    use super::*;

    fn safe(file: &Path, key: u8) -> Safe {
        let mut next = key;
        Safe {
            file: file.into(),
            key: Zeroizing::new([key; KEY]),
            random: Box::new(move |data| {
                next = next.wrapping_add(1);
                data.fill(next);
                Ok(())
            }),
        }
    }

    fn found(file: &Path, key: u8) -> Vec<String> {
        Cookies::open(safe(file, key), true).groups().collect()
    }

    #[test]
    fn only_lasting_cookies_reach_the_disk_and_never_readable() {
        let folder = std::env::temp_dir().join(format!("nova-cookie-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("cookie");
        let mut cookies = Cookies::open(safe(&file, 1), true);
        cookies
            .update("durevole".into(), "passeggero".into(), true)
            .unwrap();
        // A un motore nuovo della stessa finestra si ridanno tutti.
        assert_eq!(cookies.groups().count(), 2);
        let data = fs::read(&file).unwrap();
        assert!(
            !data
                .windows(4)
                .any(|part| part == b"dure" || part == b"pass")
        );
        assert_eq!(found(&file, 1), ["durevole"]);

        // Un'altra chiave o un byte alterato: come se non ci fossero.
        assert!(found(&file, 2).is_empty());
        for index in 0..data.len() {
            let mut altered = data.clone();
            altered[index] ^= 1;
            fs::write(&file, altered).unwrap();
            assert!(found(&file, 1).is_empty());
        }
        fs::write(&file, &data[..NONCE - 1]).unwrap();
        assert!(found(&file, 1).is_empty());

        cookies.save().unwrap();
        assert_ne!(fs::read(&file).unwrap(), data);
        cookies.clear().unwrap();
        assert!(!file.exists() && cookies.groups().next().is_none());

        // Chi non li vuole conservare non ne lascia.
        cookies.update("a".into(), String::new(), false).unwrap();
        assert!(!file.exists());
        cookies.save().unwrap();
        assert!(
            Cookies::open(safe(&file, 1), false)
                .groups()
                .next()
                .is_none()
        );
        assert!(!file.exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
