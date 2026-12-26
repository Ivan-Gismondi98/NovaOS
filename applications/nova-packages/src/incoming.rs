//! Pacchetto in arrivo.

use alloc::string::String;

use nova_app_manifest::{FILE, SEAL};
use nova_package::{Fingerprint, Package};

use crate::{NEW, Storage, join};

pub(crate) struct Incoming {
    package: Package,
    /// File che si sta ricevendo.
    file: usize,
    /// Byte già ricevuti di quel file.
    received: u64,
    fingerprint: Fingerprint,
}

impl Incoming {
    pub(crate) fn start<S: Storage>(
        storage: &mut S,
        package: Package,
        head: &[u8],
    ) -> Result<Self, S::Error> {
        storage.remove(NEW)?;
        storage.create_directory(NEW)?;
        storage.append(&join(NEW, FILE), package.manifest_text.as_bytes())?;
        storage.append(&join(NEW, SEAL), head)?;
        let mut previous = "";
        for file in &package.files {
            // L'elenco è in ordine: basta confrontare con il file precedente.
            for (at, _) in file.path.match_indices('/') {
                let folder = &file.path[..=at];
                if !previous.starts_with(folder) {
                    storage.create_directory(&join(NEW, &file.path[..at]))?;
                }
            }
            previous = &file.path;
            if file.length == 0 {
                storage.append(&join(NEW, &file.path), &[])?;
            }
        }
        Ok(Self {
            package,
            file: 0,
            received: 0,
            fingerprint: Fingerprint::default(),
        })
    }

    pub(crate) fn package(&self) -> &Package {
        &self.package
    }

    /// Falso se i dati non corrispondono all'elenco, o sono troppi.
    pub(crate) fn receive<S: Storage>(
        &mut self,
        storage: &mut S,
        mut data: &[u8],
    ) -> Result<bool, S::Error> {
        while let Some(file) = self.package.files.get(self.file) {
            let missing = file.length - self.received;
            let length =
                usize::try_from(missing).map_or(data.len(), |missing| missing.min(data.len()));
            let (part, rest) = data.split_at(length);
            if !part.is_empty() {
                self.fingerprint.update(part);
                let path: String = join(NEW, &file.path);
                storage.append(&path, part)?;
                self.received += length as u64;
                data = rest;
            }
            if self.received < file.length {
                return Ok(true);
            }
            if core::mem::take(&mut self.fingerprint).finish() != file.fingerprint {
                return Ok(false);
            }
            self.file += 1;
            self.received = 0;
        }
        Ok(data.is_empty())
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.file == self.package.files.len()
    }
}
