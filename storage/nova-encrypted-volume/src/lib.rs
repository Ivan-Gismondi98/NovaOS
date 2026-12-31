//! Volumi cifrati nel formato LUKS2, lo stesso di Linux: `cryptsetup` apre quelli creati qui, e viceversa.
//!
//! All'inizio del volume ci sono due copie dell'intestazione, poi la chiave dei dati, cifrata una volta per ogni frase
//! che la apre. Chi conosce una frase ottiene la [`VolumeKey`], e con quella legge i dati con [`EncryptedDisk`].
//!
//! Il formato è descritto in [LUKS2 On-Disk Format Specification](https://gitlab.com/cryptsetup/LUKS2-docs). Di tutte le
//! possibilità si accettano quelle che `cryptsetup` sceglie da solo: AES-256-XTS per i dati e per le chiavi, Argon2 o
//! PBKDF2 per le frasi, SHA-256 per il resto.
//!
//! **I dati cifrati non sono autenticati.** Chi modifica il disco non può leggerlo, ma può rovinarne parti o rimettere
//! quelle di prima senza che ci se ne accorga.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod change;
mod disk;
mod header;
mod keys;
mod metadata;
mod recovery;

use nova_vfs::DiskError;

pub use change::Replaced;
pub use disk::EncryptedDisk;
pub use header::{Header, LENGTH, format, is_encrypted, looks_encrypted};
pub use keys::{Cost, KEY as KEY_LENGTH, VolumeKey};
pub use recovery::{
    WeakPhrase, check_phrase, is_recovery_key, new_recovery_key, read_recovery_key,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Non c'è un volume LUKS2.
    NotEncrypted,
    /// Nessuna delle due intestazioni è intera.
    Damaged,
    /// Il volume usa una possibilità che qui non c'è.
    Unsupported,
    /// Nessuna chiave si apre con questa frase.
    WrongSecret,
    /// Il calcolo richiede più memoria di quella concessa, o la memoria è finita.
    Memory,
    /// Il disco non contiene nemmeno le chiavi.
    TooSmall,
    ReadOnly,
    Device,
}

impl From<DiskError> for Error {
    fn from(_: DiskError) -> Self {
        Self::Device
    }
}
