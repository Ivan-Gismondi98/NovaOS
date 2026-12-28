//! Programma che cerca le nuove versioni del sistema, avviato dalla sessione in secondo piano.
//!
//! Riceve la rete, senza quella locale, e il servizio `aggiornamenti`, senza diritti di amministrazione. Finché l'utente non
//! sceglie la ricerca giornaliera non contatta nessuno. Per installare serve ogni volta il biglietto di un
//! amministratore.
//!
//! Il thread principale risponde alla sessione, che non deve attendere uno scaricamento. Un altro usa la rete.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    program::run();
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

#[cfg(target_os = "nova")]
mod program {
    use std::env;
    use std::os::nova::take_service;
    use std::path::Path;
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use nova_repository_client::Error as DownloadError;
    use nova_rt::ipc::{Channel, Event, Handle, Message, wait};
    use nova_system_image::{Announcement, AnnouncementError};
    use nova_update_client::{Error as ServiceError, Refusal, Updates};
    use nova_update_downloader::{Error, InstallError, Source, install};
    use nova_update_search::command::FOLDER;
    use nova_update_search::control::{Control, Job, Next, Published};
    use nova_update_search::saved::Saved;
    use nova_update_search_control::{
        Failure, Found, MAX_LENGTH, Outcome, PROTOCOL, Reply, Request, SERVICE, Version,
    };

    const NOW: Option<Duration> = Some(Duration::ZERO);
    const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
    /// Canali aperti insieme: quello della sessione e quelli dei suoi programmi.
    const MAX_CLIENTS: usize = 16;

    /// Ciò che i due thread condividono.
    struct Shared {
        control: Mutex<Control>,
        /// C'è qualcosa da fare.
        wake: Event,
    }

    impl Shared {
        fn lock(&self) -> MutexGuard<'_, Control> {
            self.control.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    struct Worker {
        source: Option<Source>,
        updates: Updates,
        shared: Arc<Shared>,
    }

    fn service(name: &str) -> Option<Channel> {
        take_service(name).and_then(Handle::from_raw).map(Channel)
    }

    pub(crate) fn run() {
        let (Some(updates), Some(session), Ok(wake)) = (
            service(nova_update_client::SERVICE).map(Updates),
            service(SERVICE),
            Event::new(),
        ) else {
            return;
        };
        let source = env::args().nth(1).unwrap_or_default();
        let source = Some(source).filter(|source| !source.is_empty());
        let is_missing = source.is_none();
        let source = source.and_then(|source| Source::parse(&source));
        if source.is_none() && !is_missing {
            println!("Indirizzo delle nuove versioni non valido");
        }
        let mut control = Control::new(Saved::load(Path::new(FOLDER)), source.is_some());
        // Il riavvio può avere installato la versione trovata dalla sessione precedente.
        match updates.versions(TIMEOUT) {
            Ok(versions) => control.forget_until(
                versions
                    .ready
                    .max(Some(versions.active))
                    .unwrap_or_default(),
            ),
            Err(error) => println!("Versione in uso sconosciuta: {error:?}"),
        }
        let shared = Arc::new(Shared {
            control: Mutex::new(control),
            wake,
        });
        let worker = Worker {
            source,
            updates,
            shared: shared.clone(),
        };
        thread::spawn(move || worker.work());
        // Senza più canali la sessione è finita, e con questo thread finisce il programma.
        serve(vec![session], &shared);
    }

    fn serve(mut clients: Vec<Channel>, shared: &Shared) {
        while !clients.is_empty() {
            let handles: Vec<&Handle> = clients.iter().map(|client| &client.0).collect();
            let Ok(index) = wait(&handles, None) else {
                return;
            };
            match answer(&clients[index], clients.len(), shared) {
                Some(None) => {}
                Some(Some(client)) => clients.push(client),
                None => drop(clients.swap_remove(index)),
            }
        }
    }

    /// Risponde a una richiesta e restituisce il canale nuovo che ha creato. `None` se il canale va chiuso.
    fn answer(client: &Channel, count: usize, shared: &Shared) -> Option<Option<Channel>> {
        let mut data = [0; MAX_LENGTH];
        let received = client.receive(&mut data, NOW).ok()?;
        let request = Request::decode(received.kind, &data[..received.length]);
        let request = request.filter(|_| received.protocol == PROTOCOL)?;
        let (mut near, mut far) = (None, None);
        let reply = if request == Request::Share {
            if count < MAX_CLIENTS
                && let Ok([first, second]) = Channel::pair()
            {
                (near, far) = (Some(first), Some(second.0));
                Reply::Shared
            } else {
                Reply::Refused
            }
        } else {
            let store = |saved: &Saved| saved.store(Path::new(FOLDER));
            shared.lock().answer(&request, store)
        };
        if reply == Reply::Accepted {
            // Al peggio la richiesta attende il controllo successivo.
            let _ = shared.wake.signal();
        }
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = reply.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        message.handles[0] = far;
        client.send(&mut message, NOW).ok()?;
        Some(near)
    }

    fn date() -> u64 {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        now.map_or(0, |now| now.as_secs())
    }

    impl Worker {
        fn work(&self) {
            loop {
                let next = self.shared.lock().next(date(), nova_rt::now());
                let job = match (next, &self.source) {
                    (Next::Do(job), Some(source)) => (job, source),
                    (Next::Do(_), None) => return,
                    (Next::Wait(left), _) => {
                        // Scaduto il tempo si controlla di nuovo, come dopo un avviso.
                        let _ = wait(&[&self.shared.wake.0], Some(left));
                        continue;
                    }
                };
                let result = match job {
                    (Job::Search, source) => self
                        .search(source)
                        .map(|(published, _)| published.outcome()),
                    (Job::Install(ticket), source) => self.install(source, ticket),
                };
                let outcome = result.unwrap_or_else(Outcome::Failed);
                self.shared.lock().finish(outcome, nova_rt::now());
            }
        }

        /// Che cosa c'è di più recente di ciò che il computer ha già.
        fn search(&self, source: &Source) -> Result<(Published, Option<Announcement>), Failure> {
            let versions = self.updates.versions(TIMEOUT).map_err(refused)?;
            let current = versions.ready.unwrap_or(versions.active);
            let date = date();
            let found = source
                .check(current.max(versions.active), date)
                .map_err(|error| failed(&error))?;
            let published = match &found {
                None => Published::Nothing,
                Some(new) if versions.failed == Some(new.version) => {
                    Published::Unusable(new.version)
                }
                Some(new) => Published::New(Found {
                    version: new.version,
                    length: new.length,
                }),
            };
            println!("Ricerca di nuove versioni: {:?}", published.outcome());
            let saved = self.shared.lock().searched(published, date);
            store(&saved);
            Ok((published, found))
        }

        fn install(&self, source: &Source, ticket: [u8; 16]) -> Result<Outcome, Failure> {
            // Il biglietto scade: si usa subito.
            let administrator = self.updates.administer(ticket, TIMEOUT).map_err(refused)?;
            // L'annuncio può essere cambiato da quando la versione si è trovata.
            let (published, found) = self.search(source)?;
            let (Published::New(_), Some(announcement)) = (published, found) else {
                return Ok(published.outcome());
            };
            let installer = administrator.installer(TIMEOUT).map_err(refused)?;
            let progress = |done| self.shared.lock().advance(done, announcement.length);
            install(source, &announcement, &administrator, &installer, progress).map_err(
                |error| match error {
                    InstallError::Download(error) => failed(&error),
                    InstallError::Service(error) => refused(error),
                    InstallError::Cancelled => Failure::Cancelled,
                },
            )?;
            let version: Version = announcement.version;
            let [major, minor, patch] = version;
            println!("Versione pronta per il prossimo avvio: {major}.{minor}.{patch}");
            let saved = self.shared.lock().installed();
            store(&saved);
            Ok(Outcome::Installed(version))
        }
    }

    /// Se non riesce, la sessione successiva cerca di nuovo.
    fn store(saved: &Saved) {
        if let Err(error) = saved.store(Path::new(FOLDER)) {
            println!("Esito della ricerca non conservato: {error}");
        }
    }

    fn failed(error: &Error) -> Failure {
        println!("Nuova versione non scaricata: {error:?}");
        match error {
            Error::Download(DownloadError::Network(_)) => Failure::Network,
            Error::Announcement(AnnouncementError::Expired) => Failure::Expired,
            Error::Announcement(AnnouncementError::Signature)
            | Error::Image(_)
            | Error::Mismatch => Failure::Untrusted,
            Error::Download(_) | Error::Announcement(AnnouncementError::Format) => Failure::Server,
        }
    }

    fn refused(error: ServiceError) -> Failure {
        println!("Il servizio degli aggiornamenti ha rifiutato: {error:?}");
        match error {
            ServiceError::Refused(Refusal::Denied) => Failure::Denied,
            ServiceError::Refused(Refusal::Busy | Refusal::Trial) => Failure::Busy,
            ServiceError::Refused(Refusal::Image | Refusal::Signature) => Failure::Untrusted,
            _ => Failure::System,
        }
    }
}
