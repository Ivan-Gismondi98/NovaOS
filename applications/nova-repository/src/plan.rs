//! Che cosa installare, e in quale ordine.

use alloc::string::String;
use alloc::vec::Vec;

use nova_app_manifest::Version;
use nova_package::{PublicKey, is_successor};

use crate::{Entry, Index};

/// Applicazione già installata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    pub version: Version,
    /// Manca se non viene da un pacchetto.
    pub key: Option<PublicKey>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// L'archivio non ha questa applicazione, o non in una versione adatta.
    NotFound(String),
    /// Questa applicazione, attraverso altre, richiede sé stessa.
    Cycle(String),
}

impl Index {
    /// Pacchetti da installare per avere `name` nella versione dell'archivio, nell'ordine in cui
    /// installarli. Vuoto se c'è già.
    pub fn plan<'a>(
        &'a self,
        installed: &[Installed],
        name: &str,
    ) -> Result<Vec<&'a Entry>, PlanError> {
        let entry = self
            .find(name)
            .ok_or_else(|| PlanError::NotFound(name.into()))?;
        let mut plan = Plan {
            index: self,
            installed,
            chosen: Vec::new(),
            open: Vec::new(),
        };
        let known = installed.iter().find(|known| known.name == name);
        if known.is_none_or(|known| known.version < entry.manifest.version) {
            plan.add(entry)?;
        }
        Ok(plan.chosen)
    }

    /// Applicazioni installate per cui l'archivio ha una versione successiva, firmata dalla stessa chiave o da una che
    /// quella ha autorizzato.
    pub fn updates<'a>(&'a self, installed: &[Installed]) -> Vec<&'a Entry> {
        let newer = |known: &Installed| {
            let entry = self.find(&known.name)?;
            let key = known.key?;
            let is_same = key == entry.key || is_successor(&entry.manifest, &entry.key, &key);
            (is_same && known.version < entry.manifest.version).then_some(entry)
        };
        installed.iter().filter_map(newer).collect()
    }
}

struct Plan<'a, 'i> {
    index: &'a Index,
    installed: &'i [Installed],
    chosen: Vec<&'a Entry>,
    /// In attesa di ciò che richiedono, dalla prima.
    open: Vec<&'a str>,
}

impl<'a> Plan<'a, '_> {
    fn add(&mut self, entry: &'a Entry) -> Result<(), PlanError> {
        let name = entry.manifest.name.as_str();
        if self.chosen.contains(&entry) {
            return Ok(());
        }
        if self.open.contains(&name) {
            return Err(PlanError::Cycle(name.into()));
        }
        self.open.push(name);
        for required in &entry.manifest.requirements {
            let known = self
                .installed
                .iter()
                .find(|known| known.name == required.name);
            if known.is_some_and(|known| known.version.satisfies(required.version)) {
                continue;
            }
            let other = self.index.find(&required.name);
            let other = other.filter(|other| other.manifest.satisfies(&entry.manifest, required));
            self.add(other.ok_or_else(|| PlanError::NotFound(required.name.clone()))?)?;
        }
        self.open.pop();
        self.chosen.push(entry);
        Ok(())
    }
}
