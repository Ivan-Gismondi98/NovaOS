//! Annuncio della versione più recente del sistema, pubblicato accanto alla sua immagine.
//!
//! | Byte | Contenuto |
//! |---|---|
//! | 8 | Inizio diverso per ogni processore, che comprende la versione del formato |
//! | 12 | Versione del sistema |
//! | 8 | Scadenza, in secondi dal 1970 |
//! | 8 | Byte dell'immagine |
//! | 64 | Firma Ed25519 di tutto ciò che precede, con la stessa chiave dell'immagine |
//!
//! La scadenza impedisce a chi controlla la rete di nascondere a lungo una versione nuova.

use alloc::format;
use alloc::string::String;

use nova_app_manifest::Processor;
use nova_boot_slots::Version;
use nova_package::{PublicKey, SIGNATURE, SecretKey};

use crate::split_magic;

/// Inizio di ogni annuncio. L'ultimo byte è la versione del formato.
const fn magic(processor: Processor) -> [u8; 8] {
    match processor {
        Processor::X86_64 => *b"NOVANEW\x01",
        Processor::Arm64 => *b"NOVANEA\x01",
    }
}

/// Parte dei nomi dei file che distingue i processori: le versioni di tutti stanno nella stessa cartella.
const fn suffix(processor: Processor) -> &'static str {
    match processor {
        Processor::X86_64 => "",
        Processor::Arm64 => "-arm64",
    }
}

const CONTENT: usize = 36;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnouncementError {
    /// Non è un annuncio, o il formato è più recente di questo programma.
    Format,
    /// Non è firmato dalla chiave attesa.
    Signature,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Announcement {
    pub processor: Processor,
    pub version: Version,
    /// Secondi dal 1970.
    pub expires: u64,
    /// Byte dell'immagine.
    pub length: u64,
}

impl Announcement {
    pub const LENGTH: usize = CONTENT + SIGNATURE;

    /// Nome del file.
    #[must_use]
    pub fn file(processor: Processor) -> String {
        format!("versione{}.nova", suffix(processor))
    }

    /// Nome del file con l'immagine, nella stessa cartella.
    #[must_use]
    pub fn image(&self) -> String {
        let [major, minor, patch] = self.version;
        let suffix = suffix(self.processor);
        format!("sistema-{major}.{minor}.{patch}{suffix}.nova")
    }

    #[must_use]
    pub fn build(&self, key: &SecretKey) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        let mut position = 0;
        let mut put = |bytes: &[u8]| {
            data[position..position + bytes.len()].copy_from_slice(bytes);
            position += bytes.len();
        };
        put(&magic(self.processor));
        for number in self.version {
            put(&number.to_le_bytes());
        }
        put(&self.expires.to_le_bytes());
        put(&self.length.to_le_bytes());
        let signature = key.sign(&data[..CONTENT]);
        data[CONTENT..].copy_from_slice(&signature);
        data
    }

    /// `now` è l'ora in secondi dal 1970.
    pub fn parse(
        data: &[u8; Self::LENGTH],
        key: &PublicKey,
        now: u64,
    ) -> Result<Self, AnnouncementError> {
        let (content, signature) = data
            .split_first_chunk::<CONTENT>()
            .ok_or(AnnouncementError::Format)?;
        let signature = signature
            .try_into()
            .map_err(|_| AnnouncementError::Format)?;
        let (processor, numbers) = split_magic(content, magic).ok_or(AnnouncementError::Format)?;
        if !key.verify(content, signature) {
            return Err(AnnouncementError::Signature);
        }
        let (version, rest) = numbers.split_at(12);
        let [major, minor, patch] = [0, 1, 2].map(|index| {
            let bytes = version.as_chunks().0[index];
            u32::from_le_bytes(bytes)
        });
        let [expires, length] = [0, 1].map(|index| u64::from_le_bytes(rest.as_chunks().0[index]));
        if expires <= now {
            return Err(AnnouncementError::Expired);
        }
        Ok(Self {
            processor,
            version: [major, minor, patch],
            expires,
            length,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_current_and_signed_announcement_is_accepted() {
        let key = SecretKey::new(&[1; 32]);
        let mut announcement = Announcement {
            processor: Processor::X86_64,
            version: [1, 20, 300],
            expires: 1000,
            length: 1 << 33,
        };
        assert_eq!(announcement.image(), "sistema-1.20.300.nova");
        let data = announcement.build(&key);
        let read =
            |data: [u8; Announcement::LENGTH]| Announcement::parse(&data, &key.public(), 999);
        assert_eq!(read(data), Ok(announcement));
        let expired = Announcement::parse(&data, &key.public(), 1000);
        assert_eq!(expired, Err(AnnouncementError::Expired));
        let other = SecretKey::new(&[2; 32]).public();
        assert_eq!(
            Announcement::parse(&data, &other, 0),
            Err(AnnouncementError::Signature)
        );
        for bit in 0..data.len() * 8 {
            let mut altered = data;
            altered[bit / 8] ^= 1 << (bit % 8);
            assert!(read(altered).is_err(), "bit {bit}");
        }
        announcement.processor = Processor::Arm64;
        assert_eq!(announcement.image(), "sistema-1.20.300-arm64.nova");
        assert_eq!(read(announcement.build(&key)), Ok(announcement));
    }
}
