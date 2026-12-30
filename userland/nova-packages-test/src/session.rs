//! Una sessione dell'amministratore, che installa, aggiorna e rimuove i pacchetti preparati da
//! `tools/nova-dev`, `volume.rs`.

use std::fs;
use std::os::nova::take_service;
use std::path::Path;
use std::thread;
use std::time::Duration;

use nova_app_manifest::Processor;
use nova_identity_client::{
    Error as LoginError, Identity, Refusal as LoginRefusal, Reply as Login, Request as Ask,
};
use nova_launcher::Application;
use nova_package::{Author, PREFIX, Package, PublicKey, head_length};
use nova_package_client::{Error, Installer, Packages, Proposal, Refusal, Request};
use nova_permissions::Resources;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_supervision::system::{OPEN_SESSION, PROTOCOL, SERVICE};

/// Pacchetti che il servizio accetta insieme: `nova_packages::MAX_INCOMING`.
const MAX_INCOMING: usize = 5;
pub(crate) const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
const NAME: &str = "mario";
const PASSWORD: &str = "cavallo batteria graffetta";
const INSTALLED: &str = "/programmi/applicazioni";

pub(crate) fn service(name: &str) -> Channel {
    let handle = take_service(name).and_then(Handle::from_raw);
    Channel(handle.unwrap_or_else(|| panic!("servizio {name} assente")))
}

/// Crea l'utente ed entra una volta sola.
pub(crate) fn log_in() {
    let identity = Identity(service("identita"));
    let Ok((Login::Answer(false), _)) = identity.ask(&Ask::Status, TIMEOUT) else {
        return crate::update::leave();
    };
    let request = Ask::SetUp {
        name: NAME,
        password: PASSWORD,
    };
    let Ok((Login::Ticket(ticket), _)) = identity.ask(&request, TIMEOUT) else {
        panic!("utente non creato");
    };
    let mut message = Message {
        protocol: PROTOCOL,
        kind: OPEN_SESSION,
        data: &ticket.0,
        ..Message::default()
    };
    service(SERVICE).send(&mut message, TIMEOUT).unwrap();
}

/// Biglietto per un'installazione, dopo aver ripetuto la password.
pub(crate) fn authorize(identity: &Identity) -> [u8; 16] {
    let request = Ask::Administer { password: PASSWORD };
    let (_, administration) = identity.ask(&request, TIMEOUT).unwrap();
    let request = Ask::AuthorizeInstallation;
    let answer = administration.unwrap().ask(&request, TIMEOUT).unwrap();
    let (Login::Ticket(ticket), _) = answer else {
        panic!("risposta inattesa: {answer:?}");
    };
    ticket.0
}

/// Canale con cui installare senza riscrivere la password, dopo averlo scelto.
fn administer_freely(identity: &Identity, packages: &Packages) -> Packages {
    let request = Ask::Administer { password: PASSWORD };
    let (_, administration) = identity.ask(&request, TIMEOUT).unwrap();
    let administration = administration.unwrap();
    let choice = Ask::SetAsksPassword(false);
    administration.perform(&choice, TIMEOUT).unwrap();
    let answer = identity.ask(&Ask::AuthorizeDownload, TIMEOUT).unwrap();
    let (Login::Ticket(ticket), _) = answer else {
        panic!("risposta inattesa: {answer:?}");
    };
    packages.administer(ticket.0, TIMEOUT).unwrap()
}

/// Canale con cui modificare le applicazioni.
pub(crate) fn administer(identity: &Identity, packages: &Packages) -> Packages {
    let ticket = authorize(identity);
    let administrator = packages.administer(ticket, TIMEOUT).unwrap();
    // Il biglietto vale una volta sola.
    let error = packages.administer(ticket, TIMEOUT).unwrap_err();
    assert_eq!(error, Error::Refused(Refusal::Denied));
    administrator
}

/// Pacchetto letto dal disco.
pub(crate) struct File {
    package: Package,
    bytes: Vec<u8>,
    head: usize,
}

impl File {
    pub(crate) fn open(name: &str) -> Self {
        let bytes = fs::read(format!("/programmi/pacchetti/{name}.nova")).unwrap();
        let prefix: &[u8; PREFIX] = bytes.first_chunk().unwrap();
        let head = head_length(prefix).unwrap();
        Self {
            package: Package::parse(&bytes[..head]).unwrap(),
            bytes,
            head,
        }
    }

    /// Invia tutto, senza installare.
    fn send(&self, installer: &Installer<'_>) -> Result<Proposal, Error> {
        let (head, content) = self.bytes.split_at(self.head);
        let proposal = installer.begin(head, TIMEOUT)?;
        for part in content.chunks(Installer::CHUNK) {
            installer.send(part, TIMEOUT)?;
        }
        Ok(proposal)
    }
}

pub(crate) fn install(
    administrator: &Packages,
    installer: &Installer<'_>,
    name: &str,
) -> Result<Proposal, Error> {
    let file = File::open(name);
    let proposal = file.send(installer)?;
    administrator.perform(&Request::Commit(file.package.key), TIMEOUT)?;
    Ok(proposal)
}

/// Applicazioni installate, con versione e chiave.
fn list(packages: &Packages) -> Vec<(String, String, Option<PublicKey>)> {
    (0..)
        .map_while(|index| packages.get(index, TIMEOUT).unwrap())
        .map(|application| {
            let version = application.version.to_string();
            (application.name, version, application.key)
        })
        .collect()
}

#[track_caller]
fn check_refusal<T: std::fmt::Debug>(result: Result<T, Error>, expected: Refusal) {
    assert_eq!(result.unwrap_err(), Error::Refused(expected));
}

pub(crate) fn run() {
    let identity = Identity(service("identita"));
    if fs::exists(crate::update::IMAGE).unwrap() {
        return crate::update::run(&identity);
    }
    if fs::exists("/programmi/aggiornamenti.txt").unwrap() {
        return crate::update::run_online(&identity);
    }
    let packages = Packages(service(nova_package_client::SERVICE));
    if let Ok(source) = fs::read_to_string("/programmi/archivio.txt") {
        let administrator = administer(&identity, &packages);
        return crate::archive::run(&source, &identity, &packages, &administrator);
    }
    assert_eq!(list(&packages), []);

    // Una sessione da sola non può modificare nulla, nemmeno se l'utente è un amministratore.
    let uninstall = |name| Request::Uninstall(name);
    check_refusal(
        packages.perform(&uninstall("motore"), TIMEOUT),
        Refusal::Denied,
    );
    check_refusal(packages.installer(TIMEOUT), Refusal::Denied);
    check_refusal(packages.administer([7; 16], TIMEOUT), Refusal::Denied);
    assert_eq!(
        identity
            .ask(&Ask::AuthorizeInstallation, TIMEOUT)
            .unwrap_err(),
        LoginError::Refused(LoginRefusal::Denied)
    );
    println!("Modifiche senza autorizzazione rifiutate");

    let administrator = administer(&identity, &packages);
    let other = administer(&identity, &packages);
    let free = administer_freely(&identity, &packages);
    let installer = administrator.installer(TIMEOUT).unwrap();
    check_refusal(administrator.installer(TIMEOUT), Refusal::Request);

    let install = |name| install(&administrator, &installer, name);
    check_refusal(install("editor-1"), Refusal::Missing("motore".into()));
    let first = Proposal {
        author: Author::New,
        previous: None,
    };
    assert_eq!(install("motore-1").unwrap(), first);
    assert_eq!(install("editor-1").unwrap(), first);
    let key = File::open("editor-1").package.key;
    let motore = ("motore".into(), "1.0.0".into(), Some(key));
    let editor = |version: &str| ("editor".into(), version.into(), Some(key));
    assert_eq!(list(&packages), [editor("1.0.0"), motore.clone()]);
    launch("1.0.0");
    println!("Pacchetti installati");

    // Senza password si installa, ma non si rimuove.
    check_refusal(free.perform(&uninstall("editor"), TIMEOUT), Refusal::Denied);
    // Due pacchetti insieme: il primo non si accorge dell'altro.
    let second = free.installer(TIMEOUT).unwrap();
    let pending = File::open("editor-1");
    pending.send(&second).unwrap();

    // Nessuno di questi tentativi cambia l'applicazione installata.
    check_refusal(install("editor-alterato"), Refusal::Package);
    check_refusal(install("editor-estraneo"), Refusal::Publisher);
    let foreign = File::open("altro-processore").package.manifest.processor;
    assert_ne!(foreign, Processor::OWN);
    let refused = install("altro-processore");
    check_refusal(refused, Refusal::Processor(foreign));
    println!("Pacchetto per un altro processore rifiutato");
    let update = File::open("editor-2");
    let expected = Proposal {
        author: Author::Known,
        previous: Some(File::open("editor-1").package.manifest.version),
    };
    assert_eq!(update.send(&installer).unwrap(), expected);
    let wrong = Request::Commit(File::open("editor-estraneo").package.key);
    check_refusal(administrator.perform(&wrong, TIMEOUT), Refusal::Publisher);
    assert_eq!(list(&packages), [editor("1.0.0"), motore.clone()]);
    println!("Pacchetti alterati o di altri rifiutati");

    let commit = Request::Commit(key);
    administrator.perform(&commit, TIMEOUT).unwrap();
    assert_eq!(list(&packages), [editor("2.0.0"), motore.clone()]);
    launch("2.0.0");
    let version = update.package.manifest.version;
    check_refusal(install("editor-1"), Refusal::Older(version));
    // Nel frattempo è arrivata una versione più recente.
    let commit = Request::Commit(key);
    check_refusal(free.perform(&commit, TIMEOUT), Refusal::Older(version));
    free.perform(&Request::Cancel, TIMEOUT).unwrap();
    println!("Applicazione aggiornata");

    let proposal = install("editor-3").unwrap();
    assert_eq!(proposal.author, Author::Successor);
    let heir = Some(File::open("editor-3").package.key);
    let expected = ("editor".into(), "3.0.0".into(), heir);
    assert_eq!(list(&packages), [expected, motore.clone()]);
    check_refusal(install("editor-vecchia-chiave"), Refusal::Publisher);
    println!("Chiave dell'editore sostituita");

    // I posti sono contati. Chi chiude il canale a metà lascia il suo agli altri.
    let more = [(); MAX_INCOMING - 2].map(|()| administer(&identity, &packages));
    let _all = more.each_ref().map(|more| more.installer(TIMEOUT).unwrap());
    check_refusal(other.installer(TIMEOUT), Refusal::Busy);
    File::open("editor-3").send(&installer).unwrap();
    drop(installer);
    drop(administrator);
    // Il servizio può leggere questa richiesta prima di accorgersi della chiusura.
    let installer = loop {
        match other.installer(TIMEOUT) {
            Err(Error::Refused(Refusal::Busy)) => thread::sleep(Duration::from_millis(10)),
            result => break result.unwrap(),
        }
    };
    let remove = |name| other.perform(&uninstall(name), TIMEOUT);
    check_refusal(remove("motore"), Refusal::Needed("editor".into()));
    remove("editor").unwrap();
    check_refusal(remove("editor"), Refusal::NotFound);
    assert_eq!(list(&packages), [motore]);
    assert!(!fs::exists(format!("{INSTALLED}/editor")).unwrap());
    // I dati dell'utente restano, quindi l'identificativo resta di chi l'ha pubblicato.
    let stranger = File::open("editor-estraneo");
    check_refusal(stranger.send(&installer), Refusal::Publisher);
    println!("Applicazione rimossa");
}

/// Controlla i file installati e avvia l'applicazione.
fn launch(version: &str) {
    let editor = Application::installed("editor").unwrap();
    assert_eq!(editor.manifest.version.to_string(), version);
    let large = fs::read(editor.directory.join("risorse/immagini/grande")).unwrap();
    let length = if version == "1.0.0" { 3 << 20 } else { 10_000 };
    assert_eq!(large.len(), length);
    assert!(
        large
            .iter()
            .enumerate()
            .all(|(i, byte)| *byte == (i % 251) as u8)
    );
    assert_eq!(
        fs::read(editor.directory.join("risorse/vuoto")).unwrap(),
        []
    );
    let command = nova_launcher::command(
        &editor,
        Path::new("/dati"),
        Resources::default(),
        None,
        None,
        None,
        None,
        None,
    );
    let status = command.unwrap().args(["applicazione", version]).status();
    assert!(status.unwrap().success());
}
