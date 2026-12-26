use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::{Preset, Problem, Profile};

const MAX_PROFILES: usize = 32;

/// Profili dell'utente e scelta di quello attivo.
#[derive(Clone, Debug)]
pub struct ProfileLibrary {
    custom: Vec<Profile>,
    active: Profile,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryError {
    NotFound,
    NameInUse,
    /// I profili del sistema non si modificano e non si cancellano.
    Preset,
    TooManyProfiles,
    Invalid(Problem),
}

impl fmt::Display for LibraryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => formatter.write_str("profilo non trovato"),
            Self::NameInUse => formatter.write_str("esiste già un profilo con questo nome"),
            Self::Preset => formatter.write_str("i profili del sistema non si possono cambiare"),
            Self::TooManyProfiles => write!(formatter, "più di {MAX_PROFILES} profili"),
            Self::Invalid(problem) => problem.fmt(formatter),
        }
    }
}

impl core::error::Error for LibraryError {}

impl Default for ProfileLibrary {
    fn default() -> Self {
        Self {
            custom: Vec::new(),
            active: Preset::Standard.profile(),
        }
    }
}

impl ProfileLibrary {
    pub fn active(&self) -> &Profile {
        &self.active
    }

    pub fn custom(&self) -> &[Profile] {
        &self.custom
    }

    pub fn get(&self, name: &str) -> Result<Profile, LibraryError> {
        preset(name)
            .map(Preset::profile)
            .or_else(|| self.index(name).map(|index| self.custom[index].clone()))
            .ok_or(LibraryError::NotFound)
    }

    pub fn select(&mut self, name: &str) -> Result<(), LibraryError> {
        self.active = self.get(name)?;
        Ok(())
    }

    /// Ritorna al profilo Standard, senza cancellare quelli dell'utente.
    pub fn restore_standard(&mut self) {
        self.active = Preset::Standard.profile();
    }

    /// Aggiunge un profilo nuovo o importato, senza attivarlo.
    pub fn add(&mut self, profile: Profile) -> Result<(), LibraryError> {
        profile.verify().map_err(LibraryError::Invalid)?;
        if self.is_used(&profile.name) {
            return Err(LibraryError::NameInUse);
        }
        if self.custom.len() >= MAX_PROFILES {
            return Err(LibraryError::TooManyProfiles);
        }
        self.custom.push(profile);
        Ok(())
    }

    pub fn duplicate(&mut self, name: &str, copy: &str) -> Result<(), LibraryError> {
        let source = self.get(name)?;
        self.add(Profile {
            name: copy.into(),
            ..source
        })
    }

    /// Salva le modifiche al profilo con lo stesso nome.
    pub fn update(&mut self, profile: Profile) -> Result<(), LibraryError> {
        profile.verify().map_err(LibraryError::Invalid)?;
        let index = self.editable(&profile.name)?;
        if self.active.name == profile.name {
            self.active = profile.clone();
        }
        self.custom[index] = profile;
        Ok(())
    }

    pub fn rename(&mut self, name: &str, new: &str) -> Result<(), LibraryError> {
        let index = self.editable(name)?;
        // Cambiare solo le maiuscole dello stesso profilo è ammesso.
        if self.is_used(new) && folded(name) != folded(new) {
            return Err(LibraryError::NameInUse);
        }
        let renamed = Profile {
            name: new.into(),
            ..self.custom[index].clone()
        };
        renamed.verify().map_err(LibraryError::Invalid)?;
        if self.active.name == name {
            self.active = renamed.clone();
        }
        self.custom[index] = renamed;
        Ok(())
    }

    /// Se era attivo, si torna al profilo Standard.
    pub fn delete(&mut self, name: &str) -> Result<(), LibraryError> {
        let index = self.editable(name)?;
        self.custom.remove(index);
        if self.active.name == name {
            self.restore_standard();
        }
        Ok(())
    }

    fn index(&self, name: &str) -> Option<usize> {
        self.custom.iter().position(|profile| profile.name == name)
    }

    fn editable(&self, name: &str) -> Result<usize, LibraryError> {
        if preset(name).is_some() {
            return Err(LibraryError::Preset);
        }
        self.index(name).ok_or(LibraryError::NotFound)
    }

    /// I nomi si distinguono senza badare alle maiuscole, per non confondere l'utente.
    fn is_used(&self, name: &str) -> bool {
        let name = folded(name);
        Preset::ALL
            .iter()
            .any(|preset| folded(preset.name()) == name)
            || self
                .custom
                .iter()
                .any(|profile| folded(&profile.name) == name)
    }
}

fn preset(name: &str) -> Option<Preset> {
    Preset::ALL.into_iter().find(|preset| preset.name() == name)
}

fn folded(name: &str) -> String {
    name.to_lowercase()
}
