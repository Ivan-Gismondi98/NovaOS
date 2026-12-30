//! Manifesto di un'applicazione: chi è, di che cosa ha bisogno e che cosa vorrebbe usare.
//!
//! Le righe hanno la forma `chiave = valore`; quelle vuote o che iniziano con `#` si ignorano. Una
//! chiave sconosciuta è un errore: potrebbe essere un requisito scritto male.
//!
//! Il manifesto non concede nulla. Che cosa può usare l'applicazione lo decide il servizio dei permessi.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod version;

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::RangeInclusive;

use nova_permissions::{Resource, Resources, is_valid_name};

pub use version::Version;

/// File con il manifesto, nella cartella dell'applicazione.
pub const FILE: &str = "applicazione.txt";
/// Intestazione firmata del pacchetto da cui viene l'applicazione, nella stessa cartella.
pub const SEAL: &str = "applicazione.firma";
/// File da eseguire, nella stessa cartella.
pub const PROGRAM: &str = "programma";
/// In un'applicazione per Linux, cartella che contiene quelle da mostrarle nella radice, per esempio `usr`.
pub const ROOT: &str = "radice";
/// Byte di un manifesto.
pub const MAX_LENGTH: usize = 16 << 10;
/// Altre applicazioni di cui una può avere bisogno.
pub const MAX_REQUIREMENTS: usize = 32;
/// Chiave del manifesto con cui chi pubblicava l'applicazione l'ha ceduta a un'altra chiave.
pub const PREVIOUS_KEY: &str = "chiave-precedente";
/// Chiavi precedenti, al massimo.
pub const MAX_PREVIOUS_KEYS: usize = 8;
/// MiB che un'applicazione per Linux può chiedere per sé.
pub const MEMORY: RangeInclusive<u32> = 128..=4096;
/// Byte del nome mostrato e dell'editore.
const MAX_TITLE: usize = 64;
/// Byte della descrizione e del motivo di un permesso.
const MAX_TEXT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// Identifica l'applicazione: lettere minuscole, cifre e trattini, fino a 32 caratteri. È anche il
    /// nome della sua cartella.
    pub name: String,
    /// Nome mostrato all'utente.
    pub title: String,
    pub version: Version,
    /// Lo dichiara l'applicazione: per sapere chi l'ha prodotta davvero conta la firma.
    pub publisher: String,
    pub description: String,
    /// Versione minima di NOVA OS.
    pub system: Version,
    pub kind: Kind,
    pub platform: Platform,
    /// Per caratteri e modelli non conta: vedi [`Self::runs_on`].
    pub processor: Processor,
    /// Si usa da un terminale, e si apre nella sua finestra. Tra i programmi di NOVA OS per ora vale solo per la shell del
    /// sistema: uno installato non si avvia.
    pub uses_terminal: bool,
    /// Applicazione per Linux che apre finestre proprie, con il protocollo Wayland.
    pub opens_windows: bool,
    /// Può avviare il motore delle pagine contenuto nel suo pacchetto, un programma per Linux isolato da tutto il resto.
    pub uses_engine: bool,
    /// MiB che un'applicazione per Linux con finestre proprie, o che si usa da un terminale, può usare, se quelli di ogni altra non le bastano.
    pub memory: Option<u32>,
    pub requirements: Vec<Requirement>,
    pub permissions: Vec<Permission>,
    /// Dalla più vecchia. Le firme non sono ancora controllate.
    pub previous_keys: Vec<PreviousKey>,
}

/// Chiave che ha ceduto l'applicazione a quella successiva.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviousKey {
    pub key: [u8; 32],
    pub signature: [u8; 64],
}

/// Che cosa contiene il pacchetto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Application,
    /// Caratteri per ogni applicazione, senza programmi.
    Fonts,
    /// Modello linguistico per l'intelligenza artificiale locale, senza programmi.
    Model,
    /// Programma senza finestra, che lavora per le applicazioni che lo richiedono. Si avvia con loro, e non si può aprire.
    Service,
}

impl Kind {
    /// Contiene un programma da eseguire.
    #[must_use]
    pub fn is_program(self) -> bool {
        matches!(self, Self::Application | Self::Service)
    }
}

/// Sistema per cui è scritta l'applicazione.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Platform {
    #[default]
    Nova,
    Linux,
}

/// Processore per cui sono compilati i programmi.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Processor {
    /// Vale anche se il manifesto non dice nulla: i primi pacchetti erano tutti così.
    #[default]
    X86_64,
    Arm64,
}

impl Processor {
    /// Quello per cui è compilato questo programma.
    pub const OWN: Self = if cfg!(target_arch = "aarch64") {
        Self::Arm64
    } else {
        Self::X86_64
    };

    /// Nome nel manifesto.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::X86_64 => "x86-64",
            Self::Arm64 => "arm64",
        }
    }

    /// Nome per l'utente.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::X86_64 => "Intel o AMD",
            Self::Arm64 => "ARM",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::X86_64, Self::Arm64]
            .into_iter()
            .find(|processor| processor.name() == name)
    }
}

/// Altra applicazione necessaria, in una versione compatibile con questa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirement {
    pub name: String,
    pub version: Version,
}

/// Risorsa richiesta, con il motivo da mostrare all'utente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permission {
    pub resource: Resource,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Riga, contata da 1, che non si può interpretare.
    Line(usize),
    /// Chiave, risorsa o applicazione ripetuta, alla riga indicata.
    Repeated(usize),
    /// Manca una chiave obbligatoria.
    Missing(&'static str),
    /// Questa chiave non può stare con un'altra.
    Conflict(&'static str),
    /// Un pacchetto senza programmi chiede ciò che serve solo a un programma.
    Data,
    /// Il testo è troppo lungo.
    Length,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_LENGTH {
            return Err(Error::Length);
        }
        let mut name = None;
        let mut title = None;
        let mut version = None;
        let mut publisher = None;
        let mut description = None;
        let mut system = None;
        let mut kind = None;
        let mut platform = None;
        let mut processor = None;
        // Vero se si usa da un terminale, falso se apre finestre proprie: l'una o l'altra cosa.
        let mut terminal = None;
        let mut engine = None;
        let mut memory = None;
        let mut requirements: Vec<Requirement> = Vec::new();
        let mut permissions: Vec<Permission> = Vec::new();
        let mut previous_keys: Vec<PreviousKey> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let error = Error::Line(index + 1);
            let (key, value) = line.split_once('=').ok_or(error)?;
            let value = value.trim_start();
            let is_repeated = match key.trim_end() {
                "identificativo" => {
                    let value = is_valid_name(value).then(|| value.into()).ok_or(error)?;
                    name.replace(value).is_some()
                }
                "nome" => {
                    let value = plain(value, MAX_TITLE).ok_or(error)?;
                    title.replace(value).is_some()
                }
                "versione" => {
                    let value = Version::parse(value).ok_or(error)?;
                    version.replace(value).is_some()
                }
                "editore" => {
                    let value = plain(value, MAX_TITLE).ok_or(error)?;
                    publisher.replace(value).is_some()
                }
                "descrizione" => {
                    let value = plain(value, MAX_TEXT).ok_or(error)?;
                    description.replace(value).is_some()
                }
                "sistema" => {
                    let value = Version::parse(value).ok_or(error)?;
                    system.replace(value).is_some()
                }
                "tipo" => {
                    let value = match value {
                        "caratteri" => Kind::Fonts,
                        "modello" => Kind::Model,
                        "servizio" => Kind::Service,
                        _ => return Err(error),
                    };
                    kind.replace(value).is_some()
                }
                "ambiente" => {
                    let value = (value == "linux").then_some(Platform::Linux);
                    platform.replace(value.ok_or(error)?).is_some()
                }
                "processore" => {
                    let value = Processor::from_name(value).ok_or(error)?;
                    processor.replace(value).is_some()
                }
                key @ ("terminale" | "finestre") => {
                    let value = (value == "sì").then_some(key == "terminale");
                    terminal.replace(value.ok_or(error)?).is_some()
                }
                "motore" => {
                    let value = (value == "sì").then_some(());
                    engine.replace(value.ok_or(error)?).is_some()
                }
                "memoria" => {
                    let value = value.parse().ok().filter(|value| MEMORY.contains(value));
                    memory.replace(value.ok_or(error)?).is_some()
                }
                "richiede" => {
                    let new = requirement(value).ok_or(error)?;
                    if requirements.len() == MAX_REQUIREMENTS {
                        return Err(error);
                    }
                    let is_repeated = requirements.iter().any(|old| old.name == new.name);
                    requirements.push(new);
                    is_repeated
                }
                "permesso" => {
                    let new = permission(value).ok_or(error)?;
                    let is_repeated = permissions.iter().any(|old| old.resource == new.resource);
                    permissions.push(new);
                    is_repeated
                }
                PREVIOUS_KEY => {
                    let new = previous_key(value).ok_or(error)?;
                    if previous_keys.len() == MAX_PREVIOUS_KEYS {
                        return Err(error);
                    }
                    let is_repeated = previous_keys.iter().any(|old| old.key == new.key);
                    previous_keys.push(new);
                    is_repeated
                }
                _ => return Err(error),
            };
            if is_repeated {
                return Err(Error::Repeated(index + 1));
            }
        }
        // Le finestre di un programma di NOVA OS non si dichiarano.
        if terminal == Some(false) && platform.is_none() {
            return Err(Error::Missing("ambiente"));
        }
        // Un programma per Linux ne ha già uno: quello che lo esegue.
        if engine.is_some() && platform.is_some() {
            return Err(Error::Conflict("motore"));
        }
        // Le altre hanno già il loro limite, o non sono di una sola applicazione.
        if memory.is_some() && (terminal.is_none() || platform.is_none()) {
            return Err(Error::Conflict("memoria"));
        }
        // Un servizio non ha una finestra: né la propria, né quella del terminale o del motore.
        if kind == Some(Kind::Service) && (platform.is_some() || terminal.is_some()) {
            return Err(Error::Conflict("tipo"));
        }
        if kind == Some(Kind::Service) && engine.is_some() {
            return Err(Error::Conflict("motore"));
        }
        // Caratteri e modelli non si avviano: ciò che riguarda un programma sarebbe un errore.
        if kind.is_some_and(|kind| !kind.is_program())
            && (platform.is_some()
                || processor.is_some()
                || engine.is_some()
                || !requirements.is_empty()
                || !permissions.is_empty())
        {
            return Err(Error::Data);
        }
        Ok(Self {
            name: name.ok_or(Error::Missing("identificativo"))?,
            title: title.ok_or(Error::Missing("nome"))?,
            version: version.ok_or(Error::Missing("versione"))?,
            publisher: publisher.ok_or(Error::Missing("editore"))?,
            description: description.unwrap_or_default(),
            system: system.unwrap_or_default(),
            kind: kind.unwrap_or_default(),
            platform: platform.unwrap_or_default(),
            processor: processor.unwrap_or_default(),
            uses_terminal: terminal == Some(true),
            opens_windows: terminal == Some(false),
            uses_engine: engine.is_some(),
            memory,
            requirements,
            permissions,
            previous_keys,
        })
    }

    /// Si può aprire dalla scrivania.
    #[must_use]
    pub fn has_window(&self) -> bool {
        self.kind == Kind::Application
            && (self.platform == Platform::Nova || self.uses_terminal || self.opens_windows)
    }

    /// Si può usare su un computer con questo processore. Caratteri e modelli vanno bene per tutti.
    #[must_use]
    pub fn runs_on(&self, processor: Processor) -> bool {
        !self.kind.is_program() || self.processor == processor
    }

    /// Può soddisfare una richiesta di `other`: è adatta la versione, e il sistema è lo stesso.
    #[must_use]
    pub fn satisfies(&self, other: &Self, required: &Requirement) -> bool {
        self.name == required.name
            && self.kind.is_program()
            && self.platform == other.platform
            && self.version.satisfies(required.version)
    }

    /// Risorse richieste.
    #[must_use]
    pub fn declared(&self) -> Resources {
        let permissions = self.permissions.iter();
        permissions.map(|permission| permission.resource).collect()
    }
}

/// `nome versione`.
fn requirement(value: &str) -> Option<Requirement> {
    let (name, version) = value.split_once(' ')?;
    Some(Requirement {
        name: is_valid_name(name).then(|| name.into())?,
        version: Version::parse(version.trim_start())?,
    })
}

/// `risorsa: motivo`.
fn permission(value: &str) -> Option<Permission> {
    let (resource, reason) = value.split_once(':')?;
    Some(Permission {
        resource: Resource::from_name(resource.trim_end())?,
        reason: plain(reason.trim_start(), MAX_TEXT)?,
    })
}

/// `chiave firma`, in cifre esadecimali.
fn previous_key(value: &str) -> Option<PreviousKey> {
    let (key, signature) = value.split_once(' ')?;
    Some(PreviousKey {
        key: digits(key)?,
        signature: digits(signature.trim_start())?,
    })
}

/// Legge `N` byte da cifre esadecimali minuscole.
#[must_use]
pub fn digits<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    let (pairs, []) = text.as_bytes().as_chunks() else {
        return None;
    };
    let pairs: &[[u8; 2]; N] = pairs.try_into().ok()?;
    let mut bytes = [0; N];
    for (byte, [high, low]) in bytes.iter_mut().zip(pairs) {
        *byte = digit(*high)? << 4 | digit(*low)?;
    }
    Some(bytes)
}

/// Testo che comparirà in una finestra del sistema: niente caratteri che ne cambino l'aspetto.
fn plain(value: &str, limit: usize) -> Option<String> {
    let is_plain = |character: char| {
        !character.is_control()
            && !matches!(character, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let is_valid = (1..=limit).contains(&value.len()) && value.chars().all(is_plain);
    is_valid.then(|| value.into())
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::ToString;

    use super::*;

    const BASE: &str = "identificativo = editor\nnome = Editor\nversione = 1.2.3\neditore = Anna\n";

    #[test]
    fn fonts_are_not_a_program() {
        let text = format!("{BASE}tipo = caratteri\n");
        let manifest = Manifest::parse(&text).unwrap();
        assert_eq!(manifest.kind, Kind::Fonts);
        assert!(!manifest.has_window());
        let required = Requirement {
            name: "editor".into(),
            version: manifest.version,
        };
        let other = Manifest::parse(BASE).unwrap();
        assert!(other.satisfies(&other, &required) && !manifest.satisfies(&other, &required));
        for more in [
            "ambiente = linux",
            "processore = arm64",
            "richiede = motore 1.0.0",
            "permesso = rete: Aggiornarsi",
        ] {
            let text = format!("{text}{more}\n");
            assert_eq!(Manifest::parse(&text), Err(Error::Data), "{more}");
        }
        for wrong in ["tipo = applicazione", "tipo ="] {
            let text = format!("{BASE}{wrong}\n");
            assert_eq!(Manifest::parse(&text), Err(Error::Line(5)), "{wrong}");
        }
        let model = Manifest::parse(&format!("{BASE}tipo = modello\n")).unwrap();
        assert_eq!(model.kind, Kind::Model);
        assert!(!model.has_window());
        let repeated = format!("{text}tipo = caratteri\n");
        assert_eq!(Manifest::parse(&repeated), Err(Error::Repeated(6)));
    }

    #[test]
    fn a_service_works_for_other_applications() {
        let text = format!(
            "{BASE}tipo = servizio\nrichiede = dizionari 1.0.0\npermesso = rete: Aggiornarsi\n"
        );
        let service = Manifest::parse(&text).unwrap();
        assert!(service.kind == Kind::Service && !service.has_window());
        assert_eq!(service.permissions.len(), 1);
        let required = Requirement {
            name: "editor".into(),
            version: service.version,
        };
        let other = Manifest::parse(BASE).unwrap();
        assert!(service.satisfies(&other, &required));
        // Un programma per Linux non saprebbe come chiedergli qualcosa.
        let linux = Manifest::parse(&format!("{BASE}ambiente = linux\n")).unwrap();
        assert!(!service.satisfies(&linux, &required));
        for (more, key) in [
            ("ambiente = linux", "tipo"),
            ("terminale = sì", "tipo"),
            ("motore = sì", "motore"),
        ] {
            let result = Manifest::parse(&format!("{text}{more}\n"));
            assert_eq!(result, Err(Error::Conflict(key)), "{more}");
        }
    }

    #[test]
    fn programs_are_for_one_processor() {
        let parse = |rest: &str| Manifest::parse(&format!("{BASE}{rest}\n"));
        let old = parse("").unwrap();
        assert_eq!(old.processor, Processor::X86_64);
        assert_eq!(parse("processore = x86-64").unwrap(), old);
        let new = parse("processore = arm64").unwrap();
        assert!(new.runs_on(Processor::Arm64) && !new.runs_on(Processor::X86_64));
        assert!(old.runs_on(Processor::X86_64) && !old.runs_on(Processor::Arm64));
        for data in ["tipo = caratteri", "tipo = modello"] {
            let data = parse(data).unwrap();
            assert!(data.runs_on(Processor::Arm64) && data.runs_on(Processor::X86_64));
        }
        let service = parse("tipo = servizio\nprocessore = arm64").unwrap();
        assert!(service.runs_on(Processor::Arm64) && !service.runs_on(Processor::X86_64));
        for wrong in ["processore = ARM64", "processore = riscv64", "processore ="] {
            assert_eq!(parse(wrong), Err(Error::Line(5)), "{wrong}");
        }
        let twice = "processore = arm64\nprocessore = x86-64";
        assert_eq!(parse(twice), Err(Error::Repeated(6)));
    }

    #[test]
    fn a_manifest_describes_the_application() {
        let text = "# Editor\n\nidentificativo = editor\nnome=Editor di testo\r\n\
                    versione = 1.2.3\neditore = Anna & Figli\ndescrizione = Scrive = bene\n\
                    sistema = 0.4.0\nambiente = linux\nrichiede = dizionari 2.0.1\n\
                    permesso = documenti: Aprire i tuoi file\n\
                    permesso=rete : Controllare: aggiornamenti\n";
        let previous = format!(
            "chiave-precedente = {} {}\n",
            "0a".repeat(32),
            "f1".repeat(64)
        );
        let manifest = Manifest::parse(&format!("{text}{previous}")).unwrap();
        let permission = |resource, reason: &str| Permission {
            resource,
            reason: reason.into(),
        };
        let expected = Manifest {
            name: "editor".into(),
            title: "Editor di testo".into(),
            version: Version::parse("1.2.3").unwrap(),
            publisher: "Anna & Figli".into(),
            description: "Scrive = bene".into(),
            system: Version::parse("0.4.0").unwrap(),
            kind: Kind::Application,
            platform: Platform::Linux,
            processor: Processor::X86_64,
            uses_terminal: false,
            opens_windows: false,
            uses_engine: false,
            memory: None,
            requirements: [Requirement {
                name: "dizionari".into(),
                version: Version::parse("2.0.1").unwrap(),
            }]
            .into(),
            permissions: [
                permission(Resource::Documents, "Aprire i tuoi file"),
                permission(Resource::Network, "Controllare: aggiornamenti"),
            ]
            .into(),
            previous_keys: [PreviousKey {
                key: [0x0a; 32],
                signature: [0xf1; 64],
            }]
            .into(),
        };
        assert_eq!(manifest, expected);
        let declared = [Resource::Network, Resource::Documents];
        assert_eq!(manifest.declared(), declared.into_iter().collect());
        let base = Manifest::parse(BASE).unwrap();
        assert_eq!(base.system, Version::default());
        assert_eq!(base.platform, Platform::Nova);
    }

    #[test]
    fn only_linux_applications_choose_their_window() {
        let linux = format!("{BASE}terminale = sì\nambiente = linux\n");
        let linux = Manifest::parse(&linux).unwrap();
        assert!(linux.uses_terminal && linux.has_window());
        let nova = format!("{BASE}finestre = sì\n");
        assert_eq!(Manifest::parse(&nova), Err(Error::Missing("ambiente")));
        let shell = Manifest::parse(&format!("{BASE}terminale = sì\n")).unwrap();
        assert!(shell.uses_terminal && shell.has_window() && shell.platform == Platform::Nova);
        let other = format!("{BASE}ambiente = linux\nterminale = no\n");
        assert_eq!(Manifest::parse(&other), Err(Error::Line(6)));
        let windows = format!("{BASE}ambiente = linux\nfinestre = sì\n");
        let both = format!("{windows}terminale = sì\n");
        let windows = Manifest::parse(&windows).unwrap();
        assert!(windows.opens_windows && !windows.uses_terminal && windows.has_window());
        assert_eq!(Manifest::parse(&both), Err(Error::Repeated(7)));
    }

    #[test]
    fn only_native_applications_start_an_engine() {
        let engine = format!("{BASE}motore = sì\n");
        assert!(Manifest::parse(&engine).unwrap().uses_engine);
        assert!(!Manifest::parse(BASE).unwrap().uses_engine);
        for (line, error) in [
            ("motore = sì", Error::Repeated(6)),
            ("ambiente = linux", Error::Conflict("motore")),
        ] {
            let text = format!("{engine}{line}\n");
            assert_eq!(Manifest::parse(&text), Err(error), "{line}");
        }
        let other = format!("{BASE}motore = servo\n");
        assert_eq!(Manifest::parse(&other), Err(Error::Line(5)));
    }

    #[test]
    fn only_linux_applications_with_a_window_ask_for_memory() {
        let windows = format!("{BASE}ambiente = linux\nfinestre = sì\n");
        let parse = |line: &str| Manifest::parse(&format!("{windows}{line}\n"));
        assert_eq!(Manifest::parse(&windows).unwrap().memory, None);
        for value in [128, 1024, 4096] {
            assert_eq!(
                parse(&format!("memoria = {value}")).unwrap().memory,
                Some(value)
            );
        }
        let terminal = format!("{BASE}ambiente = linux\nterminale = sì\nmemoria = 512\n");
        assert_eq!(Manifest::parse(&terminal).unwrap().memory, Some(512));
        for value in ["127", "4097", "-1", "1 GiB", ""] {
            assert_eq!(
                parse(&format!("memoria = {value}")),
                Err(Error::Line(7)),
                "{value}"
            );
        }
        for other in [
            "",
            "ambiente = linux\n",
            "terminale = sì\n",
            "motore = sì\n",
        ] {
            let text = format!("{BASE}{other}memoria = 1024\n");
            assert_eq!(
                Manifest::parse(&text),
                Err(Error::Conflict("memoria")),
                "{other}"
            );
        }
    }

    #[test]
    fn only_the_same_platform_satisfies_a_requirement() {
        let native = Manifest::parse(BASE).unwrap();
        let foreign = Manifest::parse(&format!("{BASE}ambiente = linux\n")).unwrap();
        let required = |name: &str, version| Requirement {
            name: name.into(),
            version: Version::parse(version).unwrap(),
        };
        let editor = required("editor", "1.0.0");
        assert!(native.satisfies(&native, &editor) && foreign.satisfies(&foreign, &editor));
        assert!(!native.satisfies(&foreign, &editor) && !foreign.satisfies(&native, &editor));
        assert!(!native.satisfies(&native, &required("editor", "2.0.0")));
        assert!(!native.satisfies(&native, &required("altro", "1.0.0")));
    }

    #[test]
    fn wrong_lines_are_refused() {
        let long = format!("permesso = rete: {}", "a".repeat(MAX_TEXT + 1));
        let short = format!(
            "chiave-precedente = {} {}",
            "0a".repeat(32),
            "f1".repeat(63)
        );
        let unsigned = format!("chiave-precedente = {}", "0a".repeat(32));
        for line in [
            "permesso",
            "permesso = rete",
            "permesso = rete:",
            "permesso = tutto: Serve",
            "profilo = sistema",
            "permesso = rete: Serve\u{202e}oivvA",
            "permesso = rete: a\u{1b}[2J",
            "descrizione =",
            "sistema = 1.0",
            "ambiente = nova",
            "richiede = dizionari",
            "richiede = ../accesso 1.0.0",
            &long,
            &short,
            &unsigned,
        ] {
            let text = format!("{BASE}{line}\n");
            assert_eq!(Manifest::parse(&text), Err(Error::Line(5)), "{line}");
        }
        for line in [
            "identificativo = Editor",
            "identificativo = ..",
            "versione = 1",
        ] {
            assert_eq!(Manifest::parse(line), Err(Error::Line(1)), "{line}");
        }
        for line in [
            "nome = Altro",
            "permesso = rete: Serve\npermesso = rete: Ancora",
            "richiede = a 1.0.0\nrichiede = a 2.0.0",
        ] {
            let text = format!("{BASE}{line}");
            let last = text.lines().count();
            assert_eq!(Manifest::parse(&text), Err(Error::Repeated(last)), "{line}");
        }
        for key in ["identificativo", "nome", "versione", "editore"] {
            let lines = BASE.lines().filter(|line| !line.starts_with(key));
            let text = lines.collect::<Vec<_>>().join("\n");
            assert_eq!(Manifest::parse(&text), Err(Error::Missing(key)));
        }
        let long = BASE.to_string() + &"#\n".repeat(MAX_LENGTH / 2);
        assert_eq!(Manifest::parse(&long), Err(Error::Length));
    }
}
