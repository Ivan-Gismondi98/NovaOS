//! Supporto da cui si installa e si ripara NOVA OS.
//!
//! Una partizione di tipo [`MEDIUM_PARTITION`] contiene una descrizione in forma di testo, il programma di
//! scelta della versione e un'immagine firmata del sistema, ognuno all'inizio di un MiB.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;

use nova_filesystem::{Disk, DiskError};
use nova_package::{Fingerprint, PublicKey};
use nova_partition::{Guid, SECTOR};

pub const MEDIUM_PARTITION: Guid = Guid::new(0x6b1f_3c52_9a0e_4d77_8f25_4e4f_5641_0003);

const TITLE: &str = "NOVA OS, supporto di installazione 1";
/// Byte riservati alla descrizione.
const DESCRIPTION: usize = 16 << 10;
const MIB: u64 = 1 << 20;
/// Byte del programma di scelta, che si legge tutto insieme.
const MAX_SELECTOR: u64 = 32 * MIB;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Disk,
    /// La descrizione manca o non è valida.
    Format,
    /// Il programma di scelta è alterato.
    Damaged,
}

impl From<DiskError> for Error {
    fn from(_: DiskError) -> Self {
        Self::Disk
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Medium {
    /// Chi firma l'immagine del sistema.
    pub key: PublicKey,
    /// Cartelle da creare tra i dati, ognuna dopo quella che la contiene.
    pub folders: Vec<String>,
    /// Byte e impronta del programma di scelta.
    selector: (u64, [u8; 32]),
    /// Byte dell'immagine del sistema.
    system: u64,
}

/// Crea il contenuto della partizione. `None` se le cartelle hanno nomi non ammessi o sono troppe.
#[must_use]
pub fn build(key: PublicKey, folders: &[&str], selector: &[u8], system: &[u8]) -> Option<Vec<u8>> {
    let medium = Medium {
        key,
        folders: folders.iter().map(|folder| (*folder).into()).collect(),
        selector: (selector.len() as u64, fingerprint(selector)),
        system: system.len() as u64,
    };
    let mut content = medium.describe().into_bytes();
    if content.len() >= DESCRIPTION || Medium::parse(&content)? != medium {
        return None;
    }
    content.resize(MIB as usize, 0);
    content.extend(selector);
    content.resize(usize::try_from(medium.system_start()).ok()?, 0);
    content.extend(system);
    Some(content)
}

impl Medium {
    pub fn read<D: Disk>(disk: &mut D) -> Result<Self, Error> {
        let mut text = vec![0; DESCRIPTION];
        disk.read(0, &mut text)?;
        let length = text.iter().position(|byte| *byte == 0);
        Self::parse(&text[..length.ok_or(Error::Format)?]).ok_or(Error::Format)
    }

    /// Legge il programma di scelta e lo confronta con la descrizione.
    pub fn read_selector<D: Disk>(&self, disk: &mut D) -> Result<Vec<u8>, Error> {
        let (length, expected) = self.selector;
        let length = usize::try_from(length).map_err(|_| Error::Format)?;
        let mut content = vec![0; length.next_multiple_of(SECTOR)];
        disk.read(MIB / SECTOR as u64, &mut content)?;
        content.truncate(length);
        if fingerprint(&content) == expected {
            Ok(content)
        } else {
            Err(Error::Damaged)
        }
    }

    /// Legge l'immagine del sistema dall'inizio.
    pub fn open_system<'a, D: Disk>(&self, disk: &'a mut D) -> Reader<'a, D> {
        Reader {
            disk,
            next: self.system_start() / SECTOR as u64,
            left: self.system,
            block: Vec::new(),
            used: 0,
        }
    }

    fn system_start(&self) -> u64 {
        MIB + self.selector.0.next_multiple_of(MIB)
    }

    fn describe(&self) -> String {
        let mut text = String::new();
        let (length, fingerprint) = &self.selector;
        // Scrivere in una stringa non fallisce.
        let _ = writeln!(text, "{TITLE}\nchiave = {}\nscelta = {length}", self.key);
        let _ = write!(text, "impronta = ");
        for byte in fingerprint {
            let _ = write!(text, "{byte:02x}");
        }
        let _ = writeln!(text, "\nsistema = {}", self.system);
        for folder in &self.folders {
            let _ = writeln!(text, "cartella = {folder}");
        }
        text
    }

    fn parse(text: &[u8]) -> Option<Self> {
        let mut lines = str::from_utf8(text).ok()?.lines();
        if lines.next()? != TITLE {
            return None;
        }
        let mut value = |name: &str| lines.next()?.strip_prefix(name)?.strip_prefix(" = ");
        let key = PublicKey::parse(value("chiave")?)?;
        let selector = value("scelta")?.parse().ok()?;
        let fingerprint = value("impronta")?;
        let system = value("sistema")?.parse().ok()?;
        if selector > MAX_SELECTOR || fingerprint.len() != 64 || !fingerprint.is_ascii() {
            return None;
        }
        let digits = |index: usize| u8::from_str_radix(&fingerprint[2 * index..][..2], 16).ok();
        let mut bytes = [0; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = digits(index)?;
        }
        let folders = lines.map(|line| {
            let folder = line.strip_prefix("cartella = ")?;
            let is_valid = |name: &str| !matches!(name, "" | "." | "..") && !name.contains('\0');
            folder.split('/').all(is_valid).then(|| folder.into())
        });
        Some(Self {
            key,
            folders: folders.collect::<Option<_>>()?,
            selector: (selector, bytes),
            system,
        })
    }
}

fn fingerprint(content: &[u8]) -> [u8; 32] {
    let mut fingerprint = Fingerprint::default();
    fingerprint.update(content);
    fingerprint.finish()
}

/// Lettura in ordine dell'immagine del sistema.
pub struct Reader<'a, D> {
    disk: &'a mut D,
    /// Primo settore da leggere.
    next: u64,
    /// Byte non ancora letti dal disco.
    left: u64,
    block: Vec<u8>,
    /// Byte di `block` già consegnati.
    used: usize,
}

impl<D: Disk> Reader<'_, D> {
    /// Riempie `target` con i byte successivi. Falso se non ce ne sono abbastanza o il disco non risponde.
    pub fn fill(&mut self, mut target: &mut [u8]) -> bool {
        while !target.is_empty() {
            if self.used == self.block.len() && !self.read_block() {
                return false;
            }
            let available = &self.block[self.used..];
            let count = available.len().min(target.len());
            let (part, rest) = target.split_at_mut(count);
            part.copy_from_slice(&available[..count]);
            self.used += count;
            target = rest;
        }
        true
    }

    fn read_block(&mut self) -> bool {
        let length = self.left.min(MIB) as usize;
        self.block.resize(length.next_multiple_of(SECTOR), 0);
        if length == 0 || self.disk.read(self.next, &mut self.block).is_err() {
            self.block.clear();
            self.used = 0;
            return false;
        }
        self.next += (self.block.len() / SECTOR) as u64;
        self.left -= length as u64;
        self.block.truncate(length);
        self.used = 0;
        true
    }
}

#[cfg(test)]
mod tests;
