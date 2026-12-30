//! I servizi veri. Rete e installazioni lavorano in altri thread: la finestra risponde sempre.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::Builder;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nova_identity_client::{
    Error as IdentityError, Identity, Refusal as IdentityRefusal, Reply as IdentityReply,
    Request as IdentityRequest, Role,
};
use nova_package_client::{Error as PackageError, Packages};
use nova_package_protocol::{
    Application, Refusal, Reply as PackageReply, Request as PackageRequest,
};
use nova_repository::{Error as IndexError, Index};
use nova_repository_client::{Address, Error, InstallError, install};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_ui::Options;

use crate::archive::{Archive, read_archives, write_archives};
use crate::{Event, Failure, Job, MINIMUM, SIZE, Services, TITLE};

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

/// Canale verso un servizio, con le risposte non arrivate in tempo: si scartano prima di chiedere altro, così non si
/// confondono con quelle seguenti.
struct Link<C> {
    channel: C,
    late: usize,
}

impl<C> Link<C> {
    fn exchange<T, E>(
        &mut self,
        send: impl FnOnce(&C) -> Result<(), E>,
        receive: impl Fn(&C) -> Result<T, E>,
        is_late: impl Fn(&E) -> bool,
    ) -> Result<T, E> {
        while self.late > 0 {
            match receive(&self.channel) {
                Err(error) if is_late(&error) => return Err(error),
                _ => self.late -= 1,
            }
        }
        send(&self.channel)?;
        let answer = receive(&self.channel);
        if answer.as_ref().is_err_and(is_late) {
            self.late += 1;
        }
        answer
    }
}

impl Link<Packages> {
    fn ask(
        &mut self,
        request: &PackageRequest<'_>,
    ) -> Result<(PackageReply, Option<Handle>), PackageError> {
        self.exchange(
            |packages| packages.send(request, TIMEOUT),
            |packages| packages.receive(TIMEOUT),
            |error| *error == PackageError::Call(CallError::TimedOut),
        )
    }
}

impl Link<Identity> {
    fn ask(
        &mut self,
        request: &IdentityRequest<'_>,
    ) -> Result<(IdentityReply, Option<Identity>), IdentityError> {
        self.exchange(
            |identity| identity.send(request, TIMEOUT),
            |identity| identity.receive(TIMEOUT),
            |error| *error == IdentityError::Call(CallError::TimedOut),
        )
    }
}

/// Servizi con cui si installa, usati anche dai thread che chiedono i permessi.
struct Access {
    packages: Mutex<Link<Packages>>,
    identity: Mutex<Link<Identity>>,
}

/// Un thread interrotto a metà di una richiesta non lascia nulla di incoerente.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Shared {
    job: AtomicUsize,
    bytes: AtomicU64,
    must_stop: AtomicBool,
}

/// Ciò che un thread ha finito, con il canale con cui si può installare altro.
type News = (u32, Event, Option<Packages>);

type Fetched = (u32, Result<Index, String>);

pub struct System {
    /// Assente se non sono arrivati i canali.
    access: Option<Arc<Access>>,
    workers: Vec<(u32, Arc<Shared>)>,
    /// Canali con cui installare. Valgono fino alla prossima novità: il servizio ne ammette pochi.
    ready: Vec<(u32, Packages)>,
    news: (Sender<News>, Receiver<News>),
    fetched: (Sender<Fetched>, Receiver<Fetched>),
}

impl System {
    #[must_use]
    pub fn new(packages: Option<Channel>, identity: Option<Channel>) -> Self {
        let access = packages.zip(identity).map(|(packages, identity)| {
            Arc::new(Access {
                packages: Mutex::new(Link {
                    channel: Packages(packages),
                    late: 0,
                }),
                identity: Mutex::new(Link {
                    channel: Identity(identity),
                    late: 0,
                }),
            })
        });
        Self {
            access,
            workers: Vec::new(),
            ready: Vec::new(),
            news: channel(),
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
        let mut packages = lock(&self.access.as_ref()?.packages);
        let mut found = Vec::new();
        loop {
            match packages.ask(&PackageRequest::Get(found.len() as u32)) {
                Ok((PackageReply::Application(application), _)) => found.push(application),
                Err(PackageError::Refused(Refusal::NotFound)) => return Some(found),
                _ => return None,
            }
        }
    }

    fn is_administrator(&mut self) -> bool {
        let Some(access) = &self.access else {
            return false;
        };
        let answer = lock(&access.identity).ask(&IdentityRequest::WhoAmI);
        matches!(answer, Ok((IdentityReply::User(user), _)) if user.role == Role::Administrator)
    }

    fn asks_password(&mut self) -> bool {
        let Some(access) = &self.access else {
            return true;
        };
        let answer = lock(&access.identity).ask(&IdentityRequest::AsksPassword);
        !matches!(answer, Ok((IdentityReply::Answer(false), _)))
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

    fn authorize(&mut self, id: u32, password: Option<&str>) {
        let sender = self.news.0.clone();
        let password = password.map(str::to_owned);
        let started = self.access.clone().and_then(|access| {
            let ask = move || {
                let (result, channel) = match administer(&access, password.as_deref()) {
                    Ok(channel) => (Ok(()), Some(channel)),
                    Err(failure) => (Err(failure), None),
                };
                // Se la finestra è chiusa non serve più a nessuno.
                let _ = sender.send((id, Event::Authorized(result), channel));
            };
            Builder::new().name("permesso".into()).spawn(ask).ok()
        });
        if started.is_none() {
            let event = Event::Authorized(Err(Failure::Unavailable));
            // Il ricevitore è in questa struttura.
            let _ = self.news.0.send((id, event, None));
        }
    }

    fn install(&mut self, id: u32, jobs: Vec<Job>) -> bool {
        let own = self.ready.iter().position(|(owner, _)| *owner == id);
        if self.ready.is_empty() {
            return false;
        }
        let (_, administrator) = self.ready.swap_remove(own.unwrap_or(0));
        let shared = Arc::new(Shared::default());
        self.workers.push((id, shared.clone()));
        let sender = self.news.0.clone();
        let started = Builder::new().name("installazione".into()).spawn(move || {
            let result = install_all(&administrator, &jobs, &shared);
            let is_lost = matches!(result, Err((_, Failure::Unavailable)));
            let administrator = (!is_lost).then_some(administrator);
            let _ = sender.send((id, Event::Ended(result), administrator));
        });
        if started.is_err() {
            let event = Event::Ended(Err((0, Failure::Unavailable)));
            let _ = self.news.0.send((id, event, None));
        }
        true
    }

    fn event(&mut self) -> Option<(u32, Event)> {
        self.ready.clear();
        let (id, event, channel) = self.news.1.try_recv().ok()?;
        self.ready.extend(channel.map(|channel| (id, channel)));
        if let Event::Ended(_) = event {
            self.workers.retain(|(worker, _)| *worker != id);
        }
        Some((id, event))
    }

    fn progress(&self, id: u32) -> (usize, u64) {
        let worker = self.workers.iter().find(|(worker, _)| *worker == id);
        worker.map_or((0, 0), |(_, shared)| {
            (
                shared.job.load(Ordering::Relaxed),
                shared.bytes.load(Ordering::Relaxed),
            )
        })
    }

    fn stop(&mut self, id: u32) {
        if let Some((_, shared)) = self.workers.iter().find(|(worker, _)| *worker == id) {
            shared.must_stop.store(true, Ordering::Relaxed);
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

/// Un canale con cui installare, in cambio della password se serve.
fn administer(access: &Access, password: Option<&str>) -> Result<Packages, Failure> {
    let answer = match password {
        None => lock(&access.identity).ask(&IdentityRequest::AuthorizeDownload),
        Some(password) => {
            let request = IdentityRequest::Administer { password };
            let answer = lock(&access.identity).ask(&request);
            match answer {
                Ok((_, Some(administration))) => {
                    administration.ask(&IdentityRequest::AuthorizeInstallation, TIMEOUT)
                }
                other => other,
            }
        }
    };
    let ticket = match answer {
        Ok((IdentityReply::Ticket(ticket), _)) => ticket.0,
        Err(IdentityError::Refused(refusal)) => {
            return Err(match (refusal, password) {
                (IdentityRefusal::Wrong, _) | (IdentityRefusal::Denied, None) => Failure::Password,
                (IdentityRefusal::Blocked(seconds), _) => Failure::Blocked(seconds),
                (IdentityRefusal::Denied, Some(_)) => Failure::NotAdministrator,
                _ => Failure::Unavailable,
            });
        }
        _ => return Err(Failure::Unavailable),
    };
    match lock(&access.packages).ask(&PackageRequest::Administer(ticket)) {
        Ok((PackageReply::Shared, Some(channel))) => Ok(Packages(Channel(channel))),
        Ok(_) => Err(Failure::Unavailable),
        Err(error) => Err(package_failure(error)),
    }
}

fn package_failure(error: PackageError) -> Failure {
    match error {
        PackageError::Refused(refusal) => Failure::Refused(refusal),
        PackageError::Call(_) | PackageError::Protocol => Failure::Unavailable,
    }
}

fn install_all(
    administrator: &Packages,
    jobs: &[Job],
    shared: &Shared,
) -> Result<(), (usize, Failure)> {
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
        install(&address, &job.entry, administrator, &installer, progress).map_err(|error| {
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
