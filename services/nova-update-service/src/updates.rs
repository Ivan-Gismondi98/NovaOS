//! Risposte alle richieste, secondo il ruolo di chi le invia.

use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_block_client::DiskError;
use nova_boot_slots::Status;
use nova_identity_client::{
    Error as IdentityError, Identity, Refusal as IdentityRefusal, Reply as IdentityReply,
    Request as IdentityRequest, Ticket,
};
use nova_package::PublicKey;
use nova_program::files::{self, Folder, Options};
use nova_rt::ipc::{Channel, Handle};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, Rights};
use nova_service::{Audit, Manager, Resources};
use nova_system_image::{Error, ImageError, Processor, Refusal as Rule, Updater};
use nova_update_protocol::{ADMINISTRATION, MEMORY, Refusal, Reply, Request, Versions};

use crate::target::Partitions;

/// Nome del servizio di identità.
const IDENTITY: &str = "identita";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
/// Oggetto delle operazioni nel registro.
const SYSTEM: &str = "sistema";
const UNKNOWN: &str = "sconosciuto";
/// Chiave di chi firma le versioni successive a quella in esecuzione, che la porta con sé.
const KEY_FILE: &[u8] = b"chiave.txt";
const KEY_LENGTH: usize = 64;

/// Errore dopo il quale il servizio deve ripartire. Il posto libero resta vuoto.
#[derive(Debug)]
pub(crate) enum Problem {
    /// Le partizioni o la cartella non sono arrivate.
    Resources,
    Key,
    Disk,
    /// Lo stato delle versioni non si può leggere.
    State,
    Call(#[expect(dead_code, reason = "compare nel registro")] CallError),
    File(#[expect(dead_code, reason = "compare nel registro")] files::Error),
}

impl From<DiskError> for Problem {
    fn from(DiskError: DiskError) -> Self {
        Self::Disk
    }
}

impl From<CallError> for Problem {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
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
    /// Legge le versioni.
    Session,
    /// Installa una versione.
    Administrator {
        /// Diverso per ogni canale.
        id: u64,
        /// Dopo non può cominciare altre installazioni.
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
    /// Copia i primi byte della memoria. `None` se non ce ne sono abbastanza.
    fn take(&mut self, length: u32) -> Option<&[u8]> {
        let copy = self.copy.get_mut(..length as usize)?;
        self.memory.read(0, copy);
        Some(copy)
    }
}

pub(crate) struct UpdateService {
    updater: Updater<Partitions>,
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

impl UpdateService {
    pub(crate) fn open(resources: Resources) -> Result<Self, Problem> {
        let [Some(state), Some(boot), Some(volume), Some(folder)] = resources else {
            return Err(Problem::Resources);
        };
        let key = read_key(Channel(folder))?;
        let partitions = Partitions::open([state, boot, volume])?;
        Ok(Self {
            updater: Updater::new(partitions, key, Processor::OWN),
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
        request: Request,
    ) -> Answer {
        match (*client, request) {
            (Client::System, Request::OpenSession) | (Client::Session, Request::Share) => {
                self.new_client = Some(Client::Session);
                Ok(Ok(Reply::Shared))
            }
            (Client::Session, Request::Administer(ticket)) => {
                Ok(self.administer(manager, Ticket(ticket)))
            }
            (Client::Session | Client::Administrator { .. }, Request::GetVersions) => {
                let state = refusal(self.updater.state())?;
                Ok(state.map(|state| {
                    let other = state.system(state.active().other());
                    let only = |accept: bool| accept.then_some(other.version);
                    Reply::Versions(Versions {
                        active: state.system(state.active()).version,
                        ready: only(matches!(other.status, Status::Trial(_))),
                        failed: only(other.status == Status::Failed),
                    })
                }))
            }
            (Client::Administrator { id, until }, request) => {
                self.install(manager, id, until, request)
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

    fn install(
        &mut self,
        manager: &mut Manager,
        id: u64,
        until: Duration,
        request: Request,
    ) -> Answer {
        let starts = matches!(request, Request::Attach | Request::Begin(_));
        if starts && nova_rt::now() >= until {
            return Ok(Err(Refusal::Denied));
        }
        if request == Request::Attach {
            return Ok(self.attach(id));
        }
        let installer = self.installer.as_mut().filter(|known| known.id == id);
        let Some(installer) = installer else {
            return Ok(Err(Refusal::Request));
        };
        match request {
            Request::Begin(length) => {
                let Some(head) = installer.take(length) else {
                    return Ok(Err(Refusal::Request));
                };
                let result = refusal(self.updater.begin(head))?;
                if result == Err(Refusal::Signature) {
                    self.audit
                        .record(manager, "firma-diversa", SYSTEM, Outcome::Denied);
                }
                Ok(result.map(Reply::Version))
            }
            Request::Receive(length) => {
                let Some(data) = installer.take(length) else {
                    return Ok(Err(Refusal::Request));
                };
                Ok(refusal(self.updater.receive(data))?.map(|()| Reply::Done))
            }
            Request::Commit => {
                let result = refusal(self.updater.commit())?;
                self.audit
                    .record(manager, "versione-installata", SYSTEM, outcome(&result));
                Ok(result.map(|_| Reply::Done))
            }
            Request::Cancel => {
                self.updater.cancel();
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

    /// Il client ha chiuso il canale.
    pub(crate) fn leave(&mut self, client: &Client) {
        if let (Client::Administrator { id, .. }, Some(installer)) = (client, &self.installer) {
            self.is_abandoned |= installer.id == *id;
        }
    }

    pub(crate) fn release_abandoned(&mut self) {
        if core::mem::take(&mut self.is_abandoned) {
            self.installer = None;
            self.updater.cancel();
        }
    }
}

fn read_key(folder: Channel) -> Result<PublicKey, Problem> {
    let mut folder = Folder::new(folder, 4096)?;
    let (file, _) = folder.open(Options::READ, KEY_FILE)?;
    let mut text = [0; KEY_LENGTH];
    let count = folder.read(file, 0, &mut text)?;
    folder.close(file)?;
    let text = str::from_utf8(&text[..count]).map_err(|_| Problem::Key)?;
    PublicKey::parse(text).ok_or(Problem::Key)
}

/// Separa i rifiuti dagli errori del disco.
fn refusal<T>(result: Result<T, Error<DiskError>>) -> Result<Result<T, Refusal>, Problem> {
    let rule = match result {
        Ok(value) => return Ok(Ok(value)),
        Err(Error::Target(error)) => return Err(error.into()),
        Err(Error::State) => return Err(Problem::State),
        Err(Error::Refused(rule)) => rule,
    };
    Ok(Err(match rule {
        Rule::Image(ImageError::Signature) => Refusal::Signature,
        Rule::Image(ImageError::Format) | Rule::Content => Refusal::Image,
        Rule::Processor(_) => Refusal::Processor,
        Rule::Older(version) => Refusal::Older(version),
        Rule::Size => Refusal::Size,
        Rule::Trial => Refusal::Trial,
        Rule::Order => Refusal::Request,
    }))
}

fn outcome<T>(result: &Result<T, Refusal>) -> Outcome {
    match result {
        Ok(_) => Outcome::Success,
        Err(Refusal::Denied | Refusal::Signature) => Outcome::Denied,
        Err(_) => Outcome::Failure,
    }
}
