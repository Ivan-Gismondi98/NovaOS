//! I servizi veri. Rete e installazioni lavorano in altri thread: la finestra risponde sempre.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nova_identity_client::{
    Error as IdentityError, Identity, Refusal as IdentityRefusal, Reply as IdentityReply,
    Request as IdentityRequest, Role,
};
use nova_package_client::{Error as PackageError, Packages};
use nova_package_protocol::Application;
use nova_repository::{Error as IndexError, Index};
use nova_repository_client::{Address, Error, InstallError, install};
use nova_rt::ipc::Channel;
use nova_ui::Options;

use crate::archive::{Archive, read_archives, write_archives};
use crate::{Failure, Installation, Job, MINIMUM, SIZE, Services, TITLE};

/// Dati di quest'applicazione, diversi per ogni utente.
const FOLDER: &str = "/dati";
const FILE: &str = "archivi.txt";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Finestra di RustyStore.
pub fn options() -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| nova_display_client::Size::new(width, height);
    Ok(Options {
        title: TITLE,
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

/// Servizi con cui si installa. Durante un'installazione li ha il thread che la fa.
struct Access {
    packages: Packages,
    identity: Identity,
}

#[derive(Default)]
struct Shared {
    job: AtomicUsize,
    bytes: AtomicU64,
    must_stop: AtomicBool,
}

struct Worker {
    shared: Arc<Shared>,
    thread: JoinHandle<(Access, Result<(), (usize, Failure)>)>,
}

type Fetched = (u32, Result<Index, String>);

pub struct System {
    /// Assente se un servizio non risponde più: una risposta in ritardo si confonderebbe con un'altra.
    access: Option<Access>,
    worker: Option<Worker>,
    fetched: (Sender<Fetched>, Receiver<Fetched>),
}

impl System {
    #[must_use]
    pub fn new(packages: Option<Channel>, identity: Option<Channel>) -> Self {
        let access = packages.zip(identity).map(|(packages, identity)| Access {
            packages: Packages(packages),
            identity: Identity(identity),
        });
        Self {
            access,
            worker: None,
            fetched: channel(),
        }
    }
}

impl Services for System {
    fn archives(&mut self) -> Vec<Archive> {
        match fs::read_to_string(Path::new(FOLDER).join(FILE)) {
            Ok(text) => read_archives(&text),
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    eprintln!("Archivi non letti: {error}");
                }
                Vec::new()
            }
        }
    }

    fn save_archives(&mut self, archives: &[Archive]) -> bool {
        // Prima un file nuovo: un'interruzione non rovina quello di prima.
        let new = Path::new(FOLDER).join("archivi.nuovo");
        let result = fs::write(&new, write_archives(archives))
            .and_then(|()| fs::rename(&new, Path::new(FOLDER).join(FILE)));
        if let Err(error) = &result {
            eprintln!("Archivi non salvati: {error}");
        }
        result.is_ok()
    }

    fn installed(&mut self) -> Option<Vec<Application>> {
        let mut found = Vec::new();
        loop {
            let packages = &self.access.as_ref()?.packages;
            match packages.get(found.len() as u32, TIMEOUT) {
                Ok(Some(application)) => found.push(application),
                Ok(None) => return Some(found),
                Err(_) => self.access = None,
            }
        }
    }

    fn is_administrator(&mut self) -> bool {
        let Some(access) = &self.access else {
            return false;
        };
        match access.identity.ask(&IdentityRequest::WhoAmI, TIMEOUT) {
            Ok((IdentityReply::User(user), _)) => user.role == Role::Administrator,
            _ => {
                self.access = None;
                false
            }
        }
    }

    fn fetch(&mut self, id: u32, archive: &Archive) {
        let sender = self.fetched.0.clone();
        let archive = archive.clone();
        let started = Builder::new()
            .name("elenco".into())
            .spawn(move || sender.send((id, fetch(&archive))));
        if started.is_err() {
            let problem = "La memoria è quasi piena: chiudi qualche applicazione.";
            // Il ricevitore è in questa struttura.
            let _ = self.fetched.0.send((id, Err(problem.into())));
        }
    }

    fn fetched(&mut self) -> Option<Fetched> {
        self.fetched.1.try_recv().ok()
    }

    fn install(&mut self, password: &str, jobs: Vec<Job>) {
        let Some(access) = self.access.take() else {
            return;
        };
        let shared = Arc::new(Shared::default());
        let password = password.to_owned();
        let copy = shared.clone();
        let started = Builder::new().name("installazione".into()).spawn(move || {
            let result = install_all(&access, &password, &jobs, &copy);
            (access, result)
        });
        self.worker = started.ok().map(|thread| Worker { shared, thread });
    }

    fn installation(&mut self) -> Installation {
        let finished = self.worker.take_if(|worker| worker.thread.is_finished());
        if let Some(worker) = finished {
            let Ok((access, result)) = worker.thread.join() else {
                return Installation::Ended(Err((0, Failure::Unavailable)));
            };
            self.access = Some(access);
            return Installation::Ended(result);
        }
        match &self.worker {
            Some(Worker { shared, .. }) => Installation::Running(
                shared.job.load(Ordering::Relaxed),
                shared.bytes.load(Ordering::Relaxed),
            ),
            None => Installation::Ended(Err((0, Failure::Unavailable))),
        }
    }

    fn stop(&mut self) {
        if let Some(worker) = &self.worker {
            worker.shared.must_stop.store(true, Ordering::Relaxed);
        }
    }
}

fn fetch(archive: &Archive) -> Result<Index, String> {
    let address = Address::parse(&archive.address).ok_or("L'indirizzo non è valido.")?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |now| now.as_secs());
    nova_repository_client::index(&address, &archive.key, archive.number, now).map_err(explain)
}

fn explain(error: Error) -> String {
    match error {
        Error::Network(error) if error.kind() == ErrorKind::PermissionDenied => {
            "Connessione non consentita. Serve il permesso di usare la rete, e l'indirizzo non può essere nella rete locale.".into()
        }
        // Lo dice `nova-tls`.
        Error::Network(error) if error.kind() == ErrorKind::InvalidData => {
            "Il certificato del server non è valido per questo indirizzo.".into()
        }
        Error::Network(error) => {
            eprintln!("Archivio non raggiunto: {error}");
            "Il server non risponde. Controlla la connessione e l'indirizzo.".into()
        }
        Error::Status(404) => "Il server non ha questo file.".into(),
        Error::Status(code) => format!("Il server ha risposto con l'errore {code}."),
        Error::Response => "La risposta del server non è valida.".into(),
        Error::Index(IndexError::Signature) => {
            "L'elenco non è firmato con la chiave che hai indicato.".into()
        }
        Error::Index(IndexError::Expired) => {
            "L'elenco è scaduto. Controlla la data del computer, o avvisa chi lo gestisce.".into()
        }
        Error::Index(IndexError::Old) => {
            "Il server offre un elenco più vecchio di uno già visto: non lo uso.".into()
        }
        Error::Index(IndexError::Format | IndexError::Content) => "L'elenco non è valido.".into(),
        Error::Package(_) | Error::Mismatch => {
            "Il file non è quello descritto dall'archivio.".into()
        }
    }
}

/// Un canale con cui installare, in cambio della password.
fn administer(access: &Access, password: &str) -> Result<Packages, Failure> {
    let request = IdentityRequest::Administer { password };
    let administration = match access.identity.ask(&request, TIMEOUT) {
        Ok((_, Some(administration))) => administration,
        Err(IdentityError::Refused(refusal)) => {
            return Err(match refusal {
                IdentityRefusal::Wrong => Failure::Password,
                IdentityRefusal::Blocked(seconds) => Failure::Blocked(seconds),
                IdentityRefusal::Denied => Failure::NotAdministrator,
                _ => Failure::Unavailable,
            });
        }
        _ => return Err(Failure::Unavailable),
    };
    let answer = administration.ask(&IdentityRequest::AuthorizeInstallation, TIMEOUT);
    let Ok((IdentityReply::Ticket(ticket), _)) = answer else {
        return Err(Failure::Unavailable);
    };
    let packages = access.packages.administer(ticket.0, TIMEOUT);
    packages.map_err(package_failure)
}

fn package_failure(error: PackageError) -> Failure {
    match error {
        PackageError::Refused(refusal) => Failure::Refused(refusal),
        PackageError::Call(_) | PackageError::Protocol => Failure::Unavailable,
    }
}

fn install_all(
    access: &Access,
    password: &str,
    jobs: &[Job],
    shared: &Shared,
) -> Result<(), (usize, Failure)> {
    let administrator = administer(access, password).map_err(|failure| (0, failure))?;
    let installer = administrator.installer(TIMEOUT);
    let installer = installer.map_err(|error| (0, package_failure(error)))?;
    for (number, job) in jobs.iter().enumerate() {
        shared.bytes.store(0, Ordering::Relaxed);
        shared.job.store(number, Ordering::Relaxed);
        let address = Address::parse(&job.address);
        let address = address.ok_or((number, Failure::Unavailable))?;
        let progress = |bytes| {
            shared.bytes.store(bytes, Ordering::Relaxed);
            !shared.must_stop.load(Ordering::Relaxed)
        };
        install(&address, &job.entry, &administrator, &installer, progress).map_err(|error| {
            let failure = match error {
                InstallError::Download(error) => Failure::Download(explain(error)),
                InstallError::Service(error) => package_failure(error),
                InstallError::Stopped => Failure::Stopped,
            };
            (number, failure)
        })?;
    }
    Ok(())
}
