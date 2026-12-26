//! Applicazione sul disco.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use nova_app_manifest::{FILE, MAX_LENGTH, Manifest};
use nova_permissions::Profile;

/// Applicazioni installate, in una cartella che gli utenti non possono modificare.
const INSTALLED: &str = "/programmi/applicazioni";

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
    Manifest(nova_app_manifest::Error),
    /// Il manifesto ha un identificativo diverso dal nome della cartella.
    Mismatch,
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
        let file = File::open(directory.join(FILE))?;
        // Un byte in più basta a rifiutare un manifesto troppo lungo.
        file.take(MAX_LENGTH as u64 + 1).read_to_string(&mut text)?;
        let manifest = Manifest::parse(&text).map_err(OpenError::Manifest)?;
        if manifest.name != name {
            return Err(OpenError::Mismatch);
        }
        Ok(Self {
            name: name.into(),
            profile,
            manifest,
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
        let write = |text: &str| fs::write(directory.join(FILE), text).unwrap();
        let base = "identificativo = gioco\nnome = Gioco\nversione = 1.0.0\neditore = Anna\n";
        write(&format!("{base}permesso = rete: Giocare con gli amici\n"));
        let application = Application::external(&directory).unwrap();
        assert_eq!(application.name, "gioco");
        assert_eq!(application.profile, Profile::Restricted);
        assert_eq!(application.manifest.permissions.len(), 1);

        write(&base.replace("gioco", "altro"));
        assert!(matches!(
            Application::external(&directory),
            Err(OpenError::Mismatch)
        ));
        write(&"#\n".repeat(MAX_LENGTH));
        assert!(matches!(
            Application::external(&directory),
            Err(OpenError::Manifest(nova_app_manifest::Error::Length))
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
