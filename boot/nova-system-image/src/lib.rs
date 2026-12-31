//! Immagine firmata di una versione del sistema.
//!
//! | Byte | Contenuto |
//! |---|---|
//! | 8 | Inizio diverso per ogni processore, che comprende la versione del formato |
//! | 12 | Versione del sistema |
//! | 4 + 4 | Blocchi della partizione di avvio e di quella dei programmi |
//! | 32 per blocco | Impronta SHA-256, zero se il blocco è vuoto |
//! | 64 | Firma Ed25519 di tutto ciò che precede |
//! | | I blocchi non vuoti, in ordine |

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod announcement;
mod updater;

use alloc::vec::Vec;

use nova_boot_slots::Version;
use nova_package::{Fingerprint, PublicKey, SIGNATURE, SecretKey};

pub use nova_app_manifest::Processor;

pub use announcement::{Announcement, AnnouncementError};
pub use updater::{Error, Refusal, Target, Updater};

/// Inizio di ogni immagine. L'ultimo byte è la versione del formato. Le versioni precedenti di NOVA OS non riconoscono
/// quello di un altro processore, e la rifiutano.
const fn magic(processor: Processor) -> [u8; 8] {
    match processor {
        Processor::X86_64 => *b"NOVASYS\x01",
        Processor::Arm64 => *b"NOVASYA\x01",
    }
}

/// Distingue i processori in base all'inizio di un file.
fn split_magic(data: &[u8], magic: impl Fn(Processor) -> [u8; 8]) -> Option<(Processor, &[u8])> {
    [Processor::X86_64, Processor::Arm64]
        .into_iter()
        .find_map(|processor| Some((processor, data.strip_prefix(&magic(processor))?)))
}

/// Byte di un blocco, controllato e scritto per intero.
pub const BLOCK: usize = 1 << 20;
/// Blocchi delle due partizioni insieme.
pub const MAX_BLOCKS: usize = 16 << 10;
/// Byte che bastano a conoscere la lunghezza dell'intestazione.
pub const PREFIX: usize = 28;
/// Byte dell'intestazione più lunga.
pub const MAX_HEAD: usize = PREFIX + MAX_BLOCKS * 32 + SIGNATURE;

const EMPTY: [u8; 32] = [0; 32];

/// Perché un'immagine non si può usare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// Non è un'immagine, è incompleta o il formato è più recente di questo programma.
    Format,
    /// Non è firmata dalla chiave attesa.
    Signature,
}

/// Intestazione già controllata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Processore per cui sono compilati i programmi.
    pub processor: Processor,
    pub version: Version,
    /// Blocchi della partizione di avvio e di quella dei programmi.
    pub parts: [u32; 2],
    fingerprints: Vec<[u8; 32]>,
}

/// Byte dell'intestazione che inizia con `prefix`.
pub fn head_length(prefix: &[u8; PREFIX]) -> Result<usize, ImageError> {
    let (_, _, parts) = read_prefix(prefix).ok_or(ImageError::Format)?;
    let blocks = parts.iter().map(|count| *count as usize).sum::<usize>();
    if parts.contains(&0) || blocks > MAX_BLOCKS {
        return Err(ImageError::Format);
    }
    Ok(PREFIX + blocks * 32 + SIGNATURE)
}

/// Versione dichiarata dall'intestazione che inizia con `prefix`, prima di controllarne la firma.
pub fn declared_version(prefix: &[u8; PREFIX]) -> Result<Version, ImageError> {
    read_prefix(prefix)
        .map(|(_, version, _)| version)
        .ok_or(ImageError::Format)
}

fn read_prefix(prefix: &[u8; PREFIX]) -> Option<(Processor, Version, [u32; 2])> {
    let (processor, numbers) = split_magic(prefix, magic)?;
    let numbers = numbers.as_chunks().0;
    let [major, minor, patch, boot, volume] = *numbers else {
        return None;
    };
    let read = u32::from_le_bytes;
    Some((
        processor,
        [read(major), read(minor), read(patch)],
        [read(boot), read(volume)],
    ))
}

impl Image {
    /// Legge un'intestazione completa, firmata da `key`.
    pub fn parse(head: &[u8], key: &PublicKey) -> Result<Self, ImageError> {
        let prefix = head.first_chunk().ok_or(ImageError::Format)?;
        if head.len() != head_length(prefix)? {
            return Err(ImageError::Format);
        }
        let (processor, version, parts) = read_prefix(prefix).ok_or(ImageError::Format)?;
        let (content, signature) = head.split_last_chunk().ok_or(ImageError::Format)?;
        if !key.verify(content, signature) {
            return Err(ImageError::Signature);
        }
        Ok(Self {
            processor,
            version,
            parts,
            fingerprints: content[PREFIX..].as_chunks().0.to_vec(),
        })
    }

    /// Vero se il blocco `index` di una partizione, 0 per l'avvio e 1 per i programmi, è quello firmato.
    #[must_use]
    pub fn matches(&self, part: usize, index: u32, block: &[u8]) -> bool {
        let before = if part == 0 { 0 } else { self.parts[0] };
        if index >= self.parts[part] {
            return false;
        }
        let expected = self.fingerprints[(before + index) as usize];
        if expected == EMPTY {
            is_empty(block)
        } else {
            fingerprint(block) == expected
        }
    }

    /// Byte che seguono l'intestazione.
    #[must_use]
    pub fn content_length(&self) -> u64 {
        let full = self.fingerprints.iter().filter(|block| **block != EMPTY);
        full.count() as u64 * BLOCK as u64
    }
}

/// Crea un'immagine dal contenuto delle due partizioni, che si completano con zeri.
pub fn build(
    version: Version,
    processor: Processor,
    parts: [&[u8]; 2],
    key: &SecretKey,
) -> Result<Vec<u8>, ImageError> {
    let blocks = || parts.iter().flat_map(|part| part.chunks(BLOCK));
    if parts.iter().any(|part| part.is_empty()) || blocks().count() > MAX_BLOCKS {
        return Err(ImageError::Format);
    }
    let mut data = Vec::from(magic(processor));
    let counts = parts.map(|part| part.len().div_ceil(BLOCK) as u32);
    for number in version.into_iter().chain(counts) {
        data.extend(number.to_le_bytes());
    }
    let padding = |block: &[u8]| core::iter::repeat_n(0, BLOCK - block.len());
    for block in blocks() {
        let mut block = block.to_vec();
        block.extend(padding(&block));
        data.extend(if is_empty(&block) {
            EMPTY
        } else {
            fingerprint(&block)
        });
    }
    data.extend(key.sign(&data));
    for block in blocks().filter(|block| !is_empty(block)) {
        data.extend(block);
        data.extend(padding(block));
    }
    Ok(data)
}

fn is_empty(block: &[u8]) -> bool {
    let (words, rest) = block.as_chunks();
    words.iter().all(|word| u64::from_ne_bytes(*word) == 0) && rest.iter().all(|byte| *byte == 0)
}

fn fingerprint(block: &[u8]) -> [u8; 32] {
    let mut fingerprint = Fingerprint::default();
    fingerprint.update(block);
    fingerprint.finish()
}

#[cfg(test)]
mod tests;
