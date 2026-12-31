//! Applicazione sul disco.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use nova_app_manifest::{FILE, Kind, MAX_LENGTH, Manifest, PROGRAM, Platform, ROOT, SEAL};
use nova_package::{Fingerprint, MAX_HEAD, Package};
use nova_permissions::Profile;

/// Applicazioni installate, in una cartella che gli utenti non possono modificare.
pub const INSTALLED: &str = "/programmi/applicazioni";
/// Applicazioni che fanno parte del sistema, nel suo volume in sola lettura.
pub const SYSTEM: &str = "/programmi/sistema";
/// Cartelle della radice che un'applicazione per Linux riceve dal sistema.
const RESERVED: [&str; 8] = [
    "applicazione",
    "dati",
    "dev",
    "documenti",
    "proc",
    "programmi",
    "richieste",
    "tmp",
];

#[derive(Clone, Debug)]
pub struct Application {
    pub name: String,
    pub profile: Profile,
    /// Fa parte del sistema.
    pub is_system: bool,
    pub manifest: Manifest,
    /// Cartella che la contiene.
    pub directory: PathBuf,
    /// Cartelle delle applicazioni richieste nel manifesto, nello stesso ordine.
    pub requirements: Vec<PathBuf>,
    /// Quelle, tra le applicazioni richieste, che sono servizi: il loro nome.
    pub services: Vec<String>,
    /// Cartelle che un'applicazione per Linux vede nella radice, con il loro nome.
    pub roots: Vec<(String, PathBuf)>,
}

#[derive(Debug)]
pub enum OpenError {
    /// Il nome ha lettere minuscole, cifre e trattini, fino a 32 caratteri.
    Name,
    File(io::Error),
    Manifest(nova_app_manifest::Error),
    /// Il manifesto ha un identificativo diverso dal nome della cartella, o un altro tipo.
    Mismatch,
    /// La firma manca, oppure manifesto o programma sono diversi da quelli firmati.
    Signature,
    /// Manca un'applicazione richiesta nel manifesto, o la sua versione non è adatta.
    Requirement,
    /// Due applicazioni offrono la stessa cartella della radice, oppure il suo nome è riservato.
    Root,
}

impl From<io::Error> for OpenError {
    fn from(error: io::Error) -> Self {
        Self::File(error)
    }
}

impl Application {
    /// Applicazione del sistema con questo nome o, se non c'è, quella installata. Un pacchetto non può quindi prendere
    /// il posto di un'applicazione del sistema.
    pub fn available(name: &str) -> Result<Self, OpenError> {
        Self::find(name, Path::new(SYSTEM), Path::new(INSTALLED))
    }

    fn find(name: &str, system: &Path, installed: &Path) -> Result<Self, OpenError> {
        match Self::system(name, system) {
            Err(OpenError::File(error)) if error.kind() == io::ErrorKind::NotFound => {
                Self::signed(name, installed)
            }
            result => result,
        }
    }

    /// Non ha una firma propria: i suoi file si aggiornano con il sistema, e nessun programma li può modificare.
    fn system(name: &str, parent: &Path) -> Result<Self, OpenError> {
        let mut application = Self::open(name, parent, Profile::Standard)?;
        application.is_system = true;
        Ok(application)
    }

    /// Applicazione installata, dopo aver controllato la firma del manifesto e l'impronta del programma. Gli
    /// altri file si controllano soltanto durante l'installazione.
    pub fn installed(name: &str) -> Result<Self, OpenError> {
        Self::signed(name, Path::new(INSTALLED))
    }

    /// Modello linguistico installato, dopo aver controllato la firma dell'elenco dei file. Chi li legge controlla se
    /// sono rovinati.
    pub fn model(name: &str) -> Result<(Self, Package), OpenError> {
        Self::model_in(name, Path::new(INSTALLED))
    }

    fn model_in(name: &str, parent: &Path) -> Result<(Self, Package), OpenError> {
        let application = Self::open(name, parent, Profile::Restricted)?;
        if application.manifest.kind != Kind::Model {
            return Err(OpenError::Mismatch);
        }
        let package = application.verify()?;
        Ok((application, package))
    }

    fn signed(name: &str, parent: &Path) -> Result<Self, OpenError> {
        let mut application = Self::open(name, parent, Profile::Standard)?;
        let package = application.verify()?;
        let program = package.files.iter().find(|file| file.path == PROGRAM);
        let expected = program.ok_or(OpenError::Signature)?.fingerprint;
        if fingerprint(&application.directory.join(PROGRAM))? != expected {
            return Err(OpenError::Signature);
        }
        application.add_roots(&application.directory.join(ROOT))?;
        for requirement in &application.manifest.requirements.clone() {
            let other = match Self::open(&requirement.name, parent, Profile::Standard) {
                Err(OpenError::File(error)) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(OpenError::Requirement);
                }
                result => result?,
            };
            other.verify()?;
            if !other.manifest.satisfies(&application.manifest, requirement) {
                return Err(OpenError::Requirement);
            }
            application.add_roots(&other.directory.join(ROOT))?;
            if other.manifest.kind == Kind::Service {
                application.services.push(other.name);
            }
            application.requirements.push(other.directory);
        }
        Ok(application)
    }

    /// Aggiunge le cartelle contenute in `source`, se esiste.
    fn add_roots(&mut self, source: &Path) -> Result<(), OpenError> {
        if self.manifest.platform != Platform::Linux {
            return Ok(());
        }
        let entries = match source.read_dir() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            result => result?,
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().into_string();
            let name = name.map_err(|_| OpenError::Root)?;
            let is_used = self.roots.iter().any(|(used, _)| *used == name);
            if is_used || RESERVED.contains(&&*name) || !entry.file_type()?.is_dir() {
                return Err(OpenError::Root);
            }
            self.roots.push((name, entry.path()));
        }
        Ok(())
    }

    /// Controlla che il manifesto sia quello firmato e restituisce il pacchetto da cui viene.
    fn verify(&self) -> Result<Package, OpenError> {
        let mut seal = Vec::new();
        let file = match File::open(self.directory.join(SEAL)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(OpenError::Signature);
            }
            result => result?,
        };
        file.take(MAX_HEAD as u64 + 1).read_to_end(&mut seal)?;
        let package = Package::parse(&seal).map_err(|_| OpenError::Signature)?;
        if package.manifest != self.manifest {
            return Err(OpenError::Signature);
        }
        Ok(package)
    }

    /// Applicazione in una cartella qualsiasi, per esempio scaricata. Il nome è quello della cartella. La
    /// firma non conta: riceve sempre il profilo più isolato.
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
            is_system: false,
            manifest,
            directory,
            requirements: Vec::new(),
            services: Vec::new(),
            roots: Vec::new(),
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

fn fingerprint(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut fingerprint = Fingerprint::default();
    let mut buffer = vec![0; 64 << 10];
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(fingerprint.finish()),
            count => fingerprint.update(&buffer[..count]),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use nova_package::{File as Entry, SecretKey};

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
    }

    /// Installa in `root` un'applicazione firmata, il cui programma contiene il proprio nome.
    fn install(root: &Path, name: &str, version: &str, rest: &str) -> PathBuf {
        let directory = root.join(name);
        fs::create_dir_all(&directory).unwrap();
        let manifest = format!(
            "identificativo = {name}\nnome = {name}\nversione = {version}\neditore = Anna\n{rest}"
        );
        let mut hash = Fingerprint::default();
        hash.update(name.as_bytes());
        let mut files = [Entry {
            path: PROGRAM.into(),
            length: name.len() as u64,
            fingerprint: hash.finish(),
        }];
        let seal = nova_package::build(&manifest, &mut files, &SecretKey::new(&[1; 32]));
        fs::write(directory.join(FILE), manifest).unwrap();
        fs::write(directory.join(PROGRAM), name).unwrap();
        fs::write(directory.join(SEAL), seal.unwrap()).unwrap();
        directory
    }

    #[test]
    fn a_package_cannot_replace_a_system_application() {
        let root = env::temp_dir().join(format!("nova-launcher-system-{}", process::id()));
        let [system, installed] = ["sistema", "applicazioni"].map(|name| root.join(name));
        install(&installed, "impostazioni", "9.0.0", "");
        let find = || Application::find("impostazioni", &system, &installed);
        let application = find().unwrap();
        assert!(!application.is_system);
        // Quella del sistema non ha una firma propria.
        let directory = install(&system, "impostazioni", "1.0.0", "");
        fs::remove_file(directory.join(SEAL)).unwrap();
        let application = find().unwrap();
        assert!(application.is_system);
        assert_eq!(application.directory, directory);
        // Se è rovinata non si passa all'altra.
        fs::write(directory.join(FILE), "rovinato").unwrap();
        assert!(matches!(find(), Err(OpenError::Manifest(_))));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_signed_files_are_accepted() {
        let root = env::temp_dir().join(format!("nova-launcher-signed-{}", process::id()));
        let needs = "richiede = motore 1.2.0\n";
        let directory = install(&root, "editor", "1.0.0", needs);
        let open = || Application::signed("editor", &root);
        assert!(matches!(open(), Err(OpenError::Requirement)));
        install(&root, "motore", "1.1.0", "");
        assert!(matches!(open(), Err(OpenError::Requirement)));
        let engine = install(&root, "motore", "1.3.0", "");
        let application = open().unwrap();
        assert_eq!(application.profile, Profile::Standard);
        assert_eq!(application.requirements, [engine]);
        assert!(application.services.is_empty());

        // Un permesso aggiunto, un programma sostituito, una firma assente o di un'altra applicazione.
        let changes = [
            (FILE, {
                let mut text = fs::read(directory.join(FILE)).unwrap();
                text.extend(b"permesso = rete: Nessuno\n");
                Some(text)
            }),
            (PROGRAM, Some(b"editor2".to_vec())),
            (SEAL, None),
            (
                SEAL,
                Some(fs::read(root.join("motore").join(SEAL)).unwrap()),
            ),
        ];
        for (file, content) in changes {
            let path = directory.join(file);
            let original = fs::read(&path).unwrap();
            match content {
                Some(content) => fs::write(&path, content).unwrap(),
                None => fs::remove_file(&path).unwrap(),
            }
            assert!(matches!(open(), Err(OpenError::Signature)), "{file}");
            fs::write(&path, original).unwrap();
            open().unwrap();
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn required_services_are_known() {
        let root = env::temp_dir().join(format!("nova-launcher-services-{}", process::id()));
        let needs = "richiede = dizionari 1.0.0\nrichiede = correttore 1.0.0\n";
        install(&root, "editor", "1.0.0", needs);
        install(&root, "dizionari", "1.0.0", "");
        install(&root, "correttore", "1.0.0", "tipo = servizio\n");
        let application = Application::signed("editor", &root).unwrap();
        assert_eq!(application.requirements.len(), 2);
        assert_eq!(application.services, ["correttore"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn linux_applications_share_the_root() {
        let root = env::temp_dir().join(format!("nova-launcher-linux-{}", process::id()));
        let linux = "ambiente = linux\n";
        let needs = format!("{linux}richiede = libreria-c 1.0.0\n");
        let directory = install(&root, "calcolo", "1.0.0", &needs);
        let library = install(&root, "libreria-c", "1.0.0", linux);
        let open = || Application::signed("calcolo", &root);
        for path in [directory.join("radice/usr/bin"), library.join("radice/lib")] {
            fs::create_dir_all(path).unwrap();
        }
        let expected = [
            ("usr".into(), directory.join("radice/usr")),
            ("lib".into(), library.join("radice/lib")),
        ];
        assert_eq!(open().unwrap().roots, expected);

        for wrong in [directory.join("radice/lib"), library.join("radice/dati")] {
            fs::create_dir(&wrong).unwrap();
            assert!(matches!(open(), Err(OpenError::Root)), "{wrong:?}");
            fs::remove_dir(&wrong).unwrap();
        }
        // Un'applicazione di NOVA OS non può usare quelle per Linux, né il contrario.
        install(&root, "libreria-c", "1.0.0", "");
        assert!(matches!(open(), Err(OpenError::Requirement)));
        install(&root, "calcolo", "1.0.0", "richiede = libreria-c 1.0.0\n");
        assert!(open().unwrap().roots.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn names_cannot_leave_the_folder() {
        for name in ["../accesso", "", "Gioco", ".."] {
            assert!(matches!(Application::installed(name), Err(OpenError::Name)));
        }
        assert!(matches!(
            Application::external(Path::new("/")),
            Err(OpenError::Name)
        ));
    }
}
