//! Applicazione sul disco.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use nova_permissions::Profile;

use crate::manifest::{Manifest, ManifestError};

/// Dichiarazione dell'applicazione.
pub const MANIFEST: &str = "applicazione.txt";
/// File da eseguire.
pub const PROGRAM: &str = "programma";
/// Applicazioni installate, in una cartella che gli utenti non possono modificare.
const INSTALLED: &str = "/programmi/applicazioni";
/// Byte del manifesto.
const MAX_LENGTH: u64 = 16 << 10;

#[derive(Clone, Debug)]
pub struct Application {
    pub name: String,
    pub profile: Profile,
    pub manifest: Manifest,
    /// Cartella che la contiene.
    pub directory: PathBuf,
}

#[derive(Debug)]
pub enum OpenError {
    /// Il nome ha lettere minuscole, cifre e trattini, fino a 32 caratteri.
    Name,
    File(io::Error),
    Manifest(ManifestError),
}

impl From<io::Error> for OpenError {
    fn from(error: io::Error) -> Self {
        Self::File(error)
    }
}

impl Application {
    /// Applicazione installata. Finché non esisteranno le firme, la garanzia è la cartella in cui si
    /// trova.
    pub fn installed(name: &str) -> Result<Self, OpenError> {
        Self::open(name, Path::new(INSTALLED), Profile::Standard)
    }

    /// Applicazione in una cartella qualsiasi, per esempio scaricata. Il nome è quello della cartella.
    pub fn external(directory: &Path) -> Result<Self, OpenError> {
        let name = directory.file_name().and_then(|name| name.to_str());
        let parent = directory.parent().ok_or(OpenError::Name)?;
        Self::open(name.ok_or(OpenError::Name)?, parent, Profile::Restricted)
    }

    fn open(name: &str, parent: &Path, profile: Profile) -> Result<Self, OpenError> {
        // Anche per non uscire dalla cartella.
        if !nova_permissions::is_valid_name(name) {
            return Err(OpenError::Name);
        }
        let directory = parent.join(name);
        let mut text = String::new();
        let file = File::open(directory.join(MANIFEST))?;
        // Un manifesto più lungo è incompleto, quindi quasi certamente errato: lo dice la lettura.
        file.take(MAX_LENGTH + 1).read_to_string(&mut text)?;
        if text.len() as u64 > MAX_LENGTH {
            return Err(io::Error::from(io::ErrorKind::FileTooLarge).into());
        }
        Ok(Self {
            name: name.into(),
            profile,
            manifest: Manifest::parse(&text).map_err(OpenError::Manifest)?,
            directory,
        })
    }

    /// Come il servizio dei permessi la identifica.
    #[must_use]
    pub fn identity(&self) -> nova_permissions::Application<'_> {
        nova_permissions::Application {
            name: &self.name,
            profile: self.profile,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::*;

    #[test]
    fn the_origin_decides_the_profile() {
        let root = env::temp_dir().join(format!("nova-launcher-{}", process::id()));
        let directory = root.join("gioco");
        fs::create_dir_all(&directory).unwrap();
        let write = |text: &str| fs::write(directory.join(MANIFEST), text).unwrap();
        write("permesso = rete: Giocare con gli amici\n");
        let application = Application::external(&directory).unwrap();
        assert_eq!(application.name, "gioco");
        assert_eq!(application.profile, Profile::Restricted);
        assert_eq!(application.manifest.permissions.len(), 1);

        write(&"#\n".repeat(MAX_LENGTH as usize));
        assert!(matches!(
            Application::external(&directory),
            Err(OpenError::File(_))
        ));
        fs::remove_dir_all(&root).unwrap();
        for name in ["../accesso", "", "Gioco", ".."] {
            assert!(matches!(Application::installed(name), Err(OpenError::Name)));
        }
        assert!(matches!(
            Application::external(Path::new("/")),
            Err(OpenError::Name)
        ));
    }
}
