//! Chiavi di chi ha pubblicato ogni applicazione, anche di quelle rimosse.

use alloc::collections::BTreeMap;
use alloc::string::String;
use core::fmt::Write;

use nova_package::PublicKey;
use nova_permissions::is_valid_name;

use crate::{MAX_APPLICATIONS, PUBLISHERS, Storage};

const MAX_LENGTH: usize = MAX_APPLICATIONS * 128;

#[derive(Debug, Default)]
pub(crate) struct Publishers {
    keys: BTreeMap<String, PublicKey>,
    is_changed: bool,
}

impl Publishers {
    /// Le righe errate si ignorano: per le applicazioni installate la chiave è anche nel loro pacchetto.
    pub(crate) fn load<S: Storage>(storage: &mut S) -> Result<Self, S::Error> {
        let content = storage.read(PUBLISHERS, MAX_LENGTH)?.unwrap_or_default();
        let text = String::from_utf8(content).unwrap_or_default();
        Ok(Self {
            keys: text.lines().filter_map(parse).collect(),
            is_changed: false,
        })
    }

    pub(crate) fn get(&self, name: &str) -> Option<PublicKey> {
        self.keys.get(name).copied()
    }

    pub(crate) fn is_full(&self) -> bool {
        self.keys.len() >= MAX_APPLICATIONS
    }

    pub(crate) fn remember(&mut self, name: &str, key: PublicKey) {
        self.is_changed |= self.keys.insert(name.into(), key) != Some(key);
    }

    pub(crate) fn save<S: Storage>(&mut self, storage: &mut S) -> Result<(), S::Error> {
        if self.is_changed {
            let mut text = String::new();
            for (name, key) in &self.keys {
                // Scrivere in una stringa riesce sempre.
                let _ = writeln!(text, "{name} {key}");
            }
            storage.write(PUBLISHERS, text.as_bytes())?;
            self.is_changed = false;
        }
        Ok(())
    }
}

fn parse(line: &str) -> Option<(String, PublicKey)> {
    let (name, key) = line.split_once(' ')?;
    Some((
        is_valid_name(name).then(|| name.into())?,
        PublicKey::parse(key)?,
    ))
}
