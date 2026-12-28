//! Archivio cifrato di RustyVault.
//!
//! Il file, con i numeri dal byte meno significativo, contiene:
//!
//! ```text
//! "nova-vault 1\n"
//! numero casuale dell'archivio               16 byte
//! memoria in KiB e passaggi di Argon2id      4 + 4
//! sale                                       16
//! chiave del contenuto, per la password      72
//! chiave del contenuto, per il recupero      72
//! contenuto
//! ```
//!
//! Il contenuto ha una chiave casuale, cifrata due volte: con quella ricavata dalla password principale e con quella di
//! recupero. Ogni parte cifrata con XChaCha20-Poly1305 inizia con il proprio numero casuale di 24 byte ed è legata
//! all'archivio e al proprio uso, così due parti non si possono scambiare.
//!
//! Chi ha il file ne vede solo le dimensioni, arrotondate. Può però rimetterne al suo posto una versione precedente:
//! dal file non si può capire.
//!
//! **La cifratura attende la revisione di un esperto**, richiesta dalla specifica.

#![forbid(unsafe_code)]

mod content;
mod crypto;

use std::fmt;

pub use content::{Entry, MAX_ENTRIES, MAX_TEXT, Text};
pub use nova_backup::{Random, RecoveryKey};

use crypto::{Cost, Key, Purpose, WRAPPED};

/// Caratteri di una nuova password principale, almeno. Protegge tutte le altre, anche se il file viene copiato.
pub const MIN_PASSWORD: usize = 12;
/// Byte del file, al massimo.
pub const MAX_FILE: usize = 8 << 20;

const HEADER: &[u8] = b"nova-vault 1\n";
const ID: usize = 16;
const SALT: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// La password o la chiave di recupero non è quella giusta.
    Key,
    /// Una password principale nuova è troppo breve.
    Short,
    /// Il file è alterato, incompleto o di una versione sconosciuta.
    Damaged,
    /// Troppe voci, o un testo troppo lungo.
    Limit,
    /// Mancano i numeri casuali.
    Random,
    /// La memoria è esaurita.
    Memory,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Key => "password o chiave di recupero errata",
            Self::Short => "password principale troppo breve",
            Self::Damaged => "archivio alterato o non riconosciuto",
            Self::Limit => "troppe voci o testo troppo lungo",
            Self::Random => "numeri casuali non disponibili",
            Self::Memory => "memoria esaurita",
        })
    }
}

impl std::error::Error for Error {}

/// Chi apre un archivio.
#[derive(Clone, Copy, Debug)]
pub enum Opener<'a> {
    Password(&'a str),
    Recovery(&'a RecoveryKey),
}

/// Archivio aperto: le password sono in chiaro in memoria, che si azzera quando questo valore viene eliminato.
pub struct Archive {
    id: [u8; ID],
    cost: Cost,
    salt: [u8; SALT],
    /// Chiave del contenuto, cifrata per la password e per il recupero.
    wrapped: [[u8; WRAPPED]; 2],
    key: Key,
    pub entries: Vec<Entry>,
}

impl fmt::Debug for Archive {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Archive({})", self.entries.len())
    }
}

impl Archive {
    /// Archivio nuovo e vuoto.
    pub fn create(
        password: &str,
        recovery: &RecoveryKey,
        random: Random<'_>,
    ) -> Result<Self, Error> {
        Self::with_cost(password, recovery, random, Cost::NEW)
    }

    fn with_cost(
        password: &str,
        recovery: &RecoveryKey,
        random: Random<'_>,
        cost: Cost,
    ) -> Result<Self, Error> {
        let mut archive = Self {
            id: [0; ID],
            cost,
            salt: [0; SALT],
            wrapped: [[0; WRAPPED]; 2],
            key: Key::default(),
            entries: Vec::new(),
        };
        random(&mut archive.id).map_err(|_| Error::Random)?;
        archive.change_keys(password, recovery, random)?;
        Ok(archive)
    }

    /// Sostituisce insieme password principale, chiave di recupero e chiave del contenuto.
    ///
    /// Cambiarne una sola non basterebbe: chi conosce la password vecchia e ha una copia vecchia del file ne ricava la
    /// chiave del contenuto, e con quella leggerebbe anche il file nuovo. Le copie già fatte si aprono come prima.
    pub fn change_keys(
        &mut self,
        password: &str,
        recovery: &RecoveryKey,
        random: Random<'_>,
    ) -> Result<(), Error> {
        if password.chars().count() < MIN_PASSWORD {
            return Err(Error::Short);
        }
        let mut salt = [0; SALT];
        let mut key = Key::default();
        random(&mut salt).map_err(|_| Error::Random)?;
        random(&mut *key).map_err(|_| Error::Random)?;
        let password = crypto::from_password(password, &salt, self.cost)?;
        let by_password = self.wrap(&password, Purpose::Password, &key, random)?;
        let by_recovery = self.wrap(&recovery_key(recovery), Purpose::Recovery, &key, random)?;
        self.salt = salt;
        self.key = key;
        self.wrapped = [by_password, by_recovery];
        Ok(())
    }

    fn wrap(
        &self,
        by: &Key,
        purpose: Purpose,
        key: &Key,
        random: Random<'_>,
    ) -> Result<[u8; WRAPPED], Error> {
        let data = crypto::encrypt(by, &self.context(purpose), &**key, random)?;
        data.try_into().map_err(|_| Error::Damaged)
    }

    /// Lega una parte cifrata alla versione del formato, all'archivio e al suo uso.
    fn context(&self, purpose: Purpose) -> Vec<u8> {
        [HEADER, &self.id, &[purpose as u8]].concat()
    }

    pub fn open(file: &[u8], opener: Opener<'_>) -> Result<Self, Error> {
        let (mut archive, content) = Self::parse(file).ok_or(Error::Damaged)?;
        let (key, purpose, wrapped) = match opener {
            Opener::Password(password) => (
                crypto::from_password(password, &archive.salt, archive.cost)?,
                Purpose::Password,
                &archive.wrapped[0],
            ),
            Opener::Recovery(recovery) => (
                recovery_key(recovery),
                Purpose::Recovery,
                &archive.wrapped[1],
            ),
        };
        let key = crypto::decrypt(&key, &archive.context(purpose), wrapped).ok_or(Error::Key)?;
        archive.key.copy_from_slice(&key);
        let context = archive.context(Purpose::Content);
        let content = crypto::decrypt(&archive.key, &context, content).ok_or(Error::Damaged)?;
        archive.entries = content::decode(&content).ok_or(Error::Damaged)?;
        Ok(archive)
    }

    /// La parte leggibile da tutti, ancora senza voci, e il contenuto cifrato.
    fn parse(file: &[u8]) -> Option<(Self, &[u8])> {
        if file.len() > MAX_FILE {
            return None;
        }
        let rest = file.strip_prefix(HEADER)?;
        let (id, rest) = rest.split_first_chunk()?;
        let (memory, rest) = rest.split_first_chunk()?;
        let (passes, rest) = rest.split_first_chunk()?;
        let (salt, rest) = rest.split_first_chunk()?;
        let (by_password, rest) = rest.split_first_chunk()?;
        let (by_recovery, content) = rest.split_first_chunk()?;
        let cost = Cost {
            memory: u32::from_le_bytes(*memory),
            passes: u32::from_le_bytes(*passes),
        };
        let archive = Self {
            id: *id,
            cost,
            salt: *salt,
            wrapped: [*by_password, *by_recovery],
            key: Key::default(),
            entries: Vec::new(),
        };
        cost.is_acceptable().then_some((archive, content))
    }

    /// Il file da conservare.
    pub fn write(&self, random: Random<'_>) -> Result<Vec<u8>, Error> {
        let content = content::encode(&self.entries).ok_or(Error::Limit)?;
        let content =
            crypto::encrypt(&self.key, &self.context(Purpose::Content), &content, random)?;
        let file = [
            HEADER,
            &self.id,
            &self.cost.memory.to_le_bytes(),
            &self.cost.passes.to_le_bytes(),
            &self.salt,
            &self.wrapped[0],
            &self.wrapped[1],
            &content,
        ]
        .concat();
        (file.len() <= MAX_FILE).then_some(file).ok_or(Error::Limit)
    }
}

fn recovery_key(recovery: &RecoveryKey) -> Key {
    recovery.derive(b"rustyvault")
}

#[cfg(test)]
mod tests;
