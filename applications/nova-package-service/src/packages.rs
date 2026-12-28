//! Risposte alle richieste, secondo il ruolo di chi le invia.

use alloc::vec::Vec;
use alloc::{format, vec};
use core::time::Duration;

use nova_app_manifest::Version;
use nova_audit_log::Result as Outcome;
use nova_identity_client::{
    Error as IdentityError, Identity, Refusal as IdentityRefusal, Reply as IdentityReply,
    Request as IdentityRequest, Ticket,
};
use nova_package::{Author, Package};
use nova_package_protocol::{
    ADMINISTRATION, Application, MEMORY, Proposal, Refusal, Reply, Request,
};
use nova_packages::{Error, Packages, Refusal as Rule};
use nova_program::files::{self, FileError};
use nova_rt::ipc::Handle;
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, Rights};
use nova_service::{Audit, Manager};

use crate::files::Files;

/// Nome del servizio di identità.
const IDENTITY: &str = "identita";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
/// Oggetto delle operazioni su un nome che non esiste.
const UNKNOWN: &str = "sconosciuto";

/// Errore dopo il quale il servizio deve ripartire: all'avvio completa o annulla ciò che era in corso.
#[derive(Debug)]
pub(crate) enum Problem {
    /// Le cartelle non sono arrivate.
    Folder,
    /// La versione del sistema non segue le regole.
    Version,
    File(#[expect(dead_code, reason = "compare nel registro")] files::Error),
}

impl From<files::Error> for Problem {
    fn from(error: files::Error) -> Self {
        Self::File(error)
    }
}

/// Che cosa può fare chi possiede un canale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Client {
    /// Avvia il sistema.
    System,
    /// Legge l'elenco.
    Session,
    /// Modifica le applicazioni.
    Administrator {
        /// Diverso per ogni canale.
        id: u64,
        /// Dopo non può cominciare altre operazioni.
        until: Duration,
    },
}

/// Chi sta installando, l'unico con la memoria.
struct Installer {
    id: u64,
    memory: Mapping,
    /// Copia privata: chi invia i dati può modificare la memoria mentre si controllano.
    copy: Vec<u8>,
}

impl Installer {
    fn take(&mut self, length: u32) -> Result<&[u8], Refusal> {
        let copy = usize::try_from(length).ok();
        let copy = copy.and_then(|length| self.copy.get_mut(..length));
        let copy = copy.ok_or(Refusal::Request)?;
        self.memory.read(0, copy);
        Ok(copy)
    }
}

pub(crate) struct PackageService {
    packages: Packages<Files>,
    installer: Option<Installer>,
    /// Chi stava installando ha chiuso il canale.
    is_abandoned: bool,
    next_id: u64,
    audit: Audit,
    /// Da consegnare con [`Reply::Shared`].
    pub(crate) new_client: Option<Client>,
    /// Da consegnare con [`Reply::Memory`].
    pub(crate) new_memory: Option<Handle>,
}

type Answer = Result<Result<Reply, Refusal>, Problem>;

impl PackageService {
    pub(crate) fn open(folder: Handle, updates: Handle) -> Result<Self, Problem> {
        let system = Version::parse(env!("CARGO_PKG_VERSION")).ok_or(Problem::Version)?;
        let project = Files::read_key(updates)?;
        if project.is_none() {
            // Il registro può mancare: il servizio funziona lo stesso.
            let _ = nova_rt::log(
                "Chiave del progetto assente: nessun pacchetto di caratteri è ammesso",
            );
        }
        Ok(Self {
            packages: Packages::open(Files::open(folder)?, system, project)?,
            installer: None,
            is_abandoned: false,
            next_id: 0,
            audit: Audit::default(),
            new_client: None,
            new_memory: None,
        })
    }

    pub(crate) fn answer(
        &mut self,
        manager: &mut Manager,
        client: &Client,
        request: Request<'_>,
        memory: Option<Handle>,
    ) -> Answer {
        match (*client, request) {
            (Client::System, Request::OpenSession) | (Client::Session, Request::Share) => {
                self.new_client = Some(Client::Session);
                Ok(Ok(Reply::Shared))
            }
            (Client::Session, Request::Administer(ticket)) => {
                Ok(self.administer(manager, Ticket(ticket)))
            }
            (Client::Session | Client::Administrator { .. }, Request::Get(index)) => {
                let application = self.packages.installed().get(index as usize);
                let application = application.map(|application| {
                    Reply::Application(Application {
                        name: application.manifest.name.clone(),
                        version: application.manifest.version,
                        kind: application.manifest.kind,
                        platform: application.manifest.platform,
                        key: application.key,
                    })
                });
                Ok(application.ok_or(Refusal::NotFound))
            }
            (Client::Session, Request::ReadFont(name)) => {
                let memory = memory.and_then(|memory| SharedMemory(memory).map(true).ok());
                let Some(memory) = memory else {
                    return Ok(Err(Refusal::Request));
                };
                let limit = memory.length() as u64;
                let result = self.packages.read_font(name, limit, |position, part| {
                    memory.write(position as usize, part);
                });
                // Una lettura fallita non cambia nulla sul disco: gli altri pacchetti restano utilizzabili.
                if let Err(Error::Storage(error)) = &result {
                    let _ = nova_rt::log(&format!("Caratteri {name} non letti: {error:?}"));
                    return Ok(Err(Refusal::Unavailable));
                }
                Ok(refusal(result)?.map(|_| Reply::Done))
            }
            (Client::Administrator { id, until }, request) => {
                self.modify(manager, id, until, request)
            }
            _ => Ok(Err(Refusal::Denied)),
        }
    }

    /// Controlla l'autorizzazione con il servizio di identità.
    fn administer(&mut self, manager: &mut Manager, ticket: Ticket) -> Result<Reply, Refusal> {
        let identity = manager.connect(IDENTITY).ok().flatten().map(Identity);
        let identity = identity.ok_or(Refusal::Unavailable)?;
        let request = IdentityRequest::RedeemInstallation(ticket);
        let result = match identity.ask(&request, TIMEOUT) {
            Ok((IdentityReply::User(user), _)) => Ok(user.name),
            Err(IdentityError::Refused(
                IdentityRefusal::Wrong | IdentityRefusal::Denied | IdentityRefusal::NotFound,
            )) => Err(Refusal::Denied),
            _ => Err(Refusal::Unavailable),
        };
        let subject = result.as_deref().unwrap_or(UNKNOWN);
        self.audit
            .record(manager, "amministrazione", subject, outcome(&result));
        result?;
        self.next_id += 1;
        self.new_client = Some(Client::Administrator {
            id: self.next_id,
            until: nova_rt::now() + ADMINISTRATION,
        });
        Ok(Reply::Shared)
    }

    fn modify(
        &mut self,
        manager: &mut Manager,
        id: u64,
        until: Duration,
        request: Request<'_>,
    ) -> Answer {
        let starts = matches!(
            request,
            Request::Attach | Request::Begin(_) | Request::Uninstall(_)
        );
        if starts && nova_rt::now() >= until {
            return Ok(Err(Refusal::Denied));
        }
        if let Request::Uninstall(name) = request {
            let result = refusal(self.packages.uninstall(name))?;
            let subject = match result {
                Err(Refusal::NotFound) => UNKNOWN,
                _ => name,
            };
            self.audit
                .record(manager, "applicazione-rimossa", subject, outcome(&result));
            return Ok(result.map(|()| Reply::Done));
        }
        if let Request::Attach = request {
            return Ok(self.attach(id));
        }
        let installer = self.installer.as_mut().filter(|known| known.id == id);
        let Some(installer) = installer else {
            return Ok(Err(Refusal::Request));
        };
        match request {
            Request::Begin(length) => {
                let head = match installer.take(length) {
                    Ok(head) => head,
                    Err(refusal) => return Ok(Err(refusal)),
                };
                let result = self.packages.begin(head);
                // Potrebbe essere il tentativo di sostituire un'applicazione altrui.
                let replaced = match &result {
                    Err(Error::Refused(Rule::Publisher)) => Package::parse(head).ok(),
                    _ => None,
                };
                if let Some(package) = replaced {
                    let name = &package.manifest.name;
                    self.audit
                        .record(manager, "editore-diverso", name, Outcome::Denied);
                }
                let result = self.settle(result)?;
                Ok(result.map(|proposal| {
                    Reply::Proposal(Proposal {
                        author: proposal.author,
                        previous: proposal.previous,
                    })
                }))
            }
            Request::Receive(length) => {
                let data = match installer.take(length) {
                    Ok(data) => data,
                    Err(refusal) => return Ok(Err(refusal)),
                };
                let result = self.packages.receive(data);
                let result = self.settle(result)?;
                Ok(result.map(|()| Reply::Done))
            }
            Request::Commit(key) => {
                let name = self
                    .packages
                    .incoming()
                    .map(|manifest| manifest.name.clone());
                let result = refusal(self.packages.commit(key))?;
                if let Some(name) = name {
                    self.audit
                        .record(manager, "applicazione-installata", &name, outcome(&result));
                    if result == Ok(Author::Successor) {
                        self.audit
                            .record(manager, "editore-cambiato", &name, Outcome::Success);
                    }
                }
                Ok(result.map(|_| Reply::Done))
            }
            Request::Cancel => {
                self.packages.cancel()?;
                Ok(Ok(Reply::Done))
            }
            _ => Ok(Err(Refusal::Denied)),
        }
    }

    fn attach(&mut self, id: u64) -> Result<Reply, Refusal> {
        if let Some(installer) = &self.installer {
            return Err(if installer.id == id {
                Refusal::Request
            } else {
                Refusal::Busy
            });
        }
        let share = || -> Result<_, CallError> {
            let shared = SharedMemory::new(MEMORY)?;
            let handle = shared
                .0
                .duplicate(Rights::READ | Rights::WRITE | Rights::TRANSFER)?;
            Ok((shared.map(false)?, handle))
        };
        let (memory, handle) = share().map_err(|_| Refusal::Unavailable)?;
        self.installer = Some(Installer {
            id,
            memory,
            copy: vec![0; MEMORY],
        });
        self.new_memory = Some(handle);
        Ok(Reply::Memory)
    }

    /// Se manca lo spazio abbandona il pacchetto, invece di far ripartire il servizio.
    fn settle<T>(
        &mut self,
        result: Result<T, Error<files::Error>>,
    ) -> Result<Result<T, Refusal>, Problem> {
        let full = files::Error::Refused(FileError::Full.into());
        if matches!(&result, Err(Error::Storage(error)) if *error == full) {
            self.packages.cancel()?;
            return Ok(Err(Refusal::Full));
        }
        refusal(result)
    }

    /// Il client ha chiuso il canale.
    pub(crate) fn leave(&mut self, client: &Client) {
        if let (Client::Administrator { id, .. }, Some(installer)) = (client, &self.installer) {
            self.is_abandoned |= installer.id == *id;
        }
    }

    pub(crate) fn release_abandoned(&mut self) -> Result<(), Problem> {
        if core::mem::take(&mut self.is_abandoned) {
            self.installer = None;
            self.packages.cancel()?;
        }
        Ok(())
    }
}

/// Separa i rifiuti dagli errori dopo i quali lo stato sul disco non è noto.
fn refusal<T>(result: Result<T, Error<files::Error>>) -> Result<Result<T, Refusal>, Problem> {
    let rule = match result {
        Ok(value) => return Ok(Ok(value)),
        Err(Error::Storage(error)) => return Err(error.into()),
        Err(Error::Refused(rule)) => rule,
    };
    Ok(Err(match rule {
        Rule::Package(_) | Rule::Content => Refusal::Package,
        Rule::System(version) => Refusal::System(version),
        Rule::Publisher => Refusal::Publisher,
        Rule::Older(version) => Refusal::Older(version),
        Rule::Missing(name) => Refusal::Missing(name),
        Rule::Needed(name) => Refusal::Needed(name),
        Rule::NotFound => Refusal::NotFound,
        Rule::Order => Refusal::Request,
        Rule::Limit => Refusal::Limit,
    }))
}

fn outcome<T>(result: &Result<T, Refusal>) -> Outcome {
    match result {
        Ok(_) => Outcome::Success,
        Err(Refusal::Denied | Refusal::Publisher) => Outcome::Denied,
        Err(_) => Outcome::Failure,
    }
}
