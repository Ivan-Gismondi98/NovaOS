//! Servizio dell'orologio: unico programma che può regolare la data del computer.
//!
//! Il kernel somma una correzione alla data letta all'avvio. Il servizio la conserva in un file e la applica ogni volta
//! che parte. L'orologio del computer non cambia: lo può usare anche un altro sistema.
//!
//! La rete la usa un altro programma, `ora-di-rete`, che può soltanto proporre: qui si decide se e di quanto cambiare.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::String;
use core::arch::naked_asm;
use core::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_clock_protocol::network::{
    Allowance, FOLLOWER, State, load_servers, read_servers, write_servers,
};
use nova_clock_protocol::{
    ADMINISTRATION, MAX_LENGTH, PROTOCOL, Refusal, Reply as Answer, Request as Question,
    correction, read_file, write_file,
};
use nova_identity_client::{
    Error as IdentityError, Identity, Refusal as IdentityRefusal, Reply as IdentityReply,
    Request as IdentityRequest, Ticket,
};
use nova_program::files::{Error as FilesError, FileError, Folder, Refusal as FileRefusal};
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Event, Handle};
use nova_rt::{CallError, Rights};
use nova_service::{Audit, MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

/// Nome del servizio di identità.
const IDENTITY: &str = "identita";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
/// Oggetto nel registro delle operazioni.
const CLOCK: &str = "orologio";
const UNKNOWN: &str = "sconosciuto";

const FILE: &[u8] = b"correzione.txt";
/// Copia completa che sostituisce il file in un solo passo.
const NEW_FILE: &[u8] = b"correzione.nuovo";
/// File alterato, conservato per capire che cosa è successo.
const DAMAGED_FILE: &[u8] = b"correzione.alterato";
/// Gli stessi, per i server da cui viene la data.
const SERVERS: [&[u8]; 3] = [b"rete.txt", b"rete.nuovo", b"rete.alterato"];
/// Supera la lunghezza di ogni file valido.
const MAX_FILE: usize = 1024;
const TRANSFER: usize = 4096;

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<ClockService>(manager)
}

/// Errore dopo il quale il servizio deve ripartire.
#[derive(Debug)]
enum Problem {
    /// Il permesso di correggere la data o la cartella non sono arrivati.
    Resources,
    Call(#[expect(dead_code, reason = "compare nel registro")] CallError),
    File(#[expect(dead_code, reason = "compare nel registro")] FilesError),
}

impl From<CallError> for Problem {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

impl From<FilesError> for Problem {
    fn from(error: FilesError) -> Self {
        Self::File(error)
    }
}

/// Che cosa può fare chi possiede un canale.
enum Client {
    /// Avvia il sistema.
    System,
    /// Legge la correzione.
    Session,
    /// Regola la data.
    Administrator { name: String, until: Duration },
    /// Chiede l'ora ai server scelti e propone di correggere la data.
    Follower,
}

struct ClockService {
    machine: Handle,
    folder: Folder,
    correction: i64,
    /// Segnalato a ogni modifica, per chi avvia il sistema.
    changes: Event,
    network: State,
    /// Quanto i server possono ancora spostare la data.
    allowance: Allowance,
    /// Segnalato quando cambiano i server.
    new_servers: Event,
    audit: Audit,
}

impl Service for ClockService {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    type Client = Client;
    type Error = Problem;

    fn start(manager: &mut Manager, resources: Resources) -> Result<Self, Problem> {
        let [Some(machine), Some(folder), ..] = resources else {
            return Err(Problem::Resources);
        };
        let mut folder = Folder::new(Channel(folder), TRANSFER)?;
        let mut audit = Audit::default();
        let mut damaged = |folder: &mut Folder, [file, copy]: [&[u8]; 2]| {
            folder.rename(file, copy)?;
            folder.sync()?;
            audit.record(manager, "orologio-alterato", CLOCK, Outcome::Failure);
            Ok::<_, FilesError>(())
        };
        let correction = load(&mut folder, FILE, read_file)?;
        if correction == Some(None) {
            damaged(&mut folder, [FILE, DAMAGED_FILE])?;
        }
        let correction = correction.flatten().unwrap_or(0);
        let [file, _, copy] = SERVERS;
        let servers = load(&mut folder, file, load_servers)?;
        if servers == Some(None) {
            // Nel dubbio non si contatta nessuno.
            damaged(&mut folder, [file, copy])?;
        }
        let servers = servers.flatten().unwrap_or_default();
        if let Err(error) = nova_rt::correct_date(&machine, correction) {
            // Senza una data da correggere il resto del servizio funziona comunque.
            let _ = nova_rt::log_format(format_args!("Data non corretta: {error:?}"));
        }
        Ok(Self {
            machine,
            folder,
            correction,
            changes: Event::new()?,
            network: State {
                servers,
                outcome: None,
            },
            allowance: Allowance::default(),
            new_servers: Event::new()?,
            audit,
        })
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        match name {
            "" => Some(Client::System),
            FOLLOWER => Some(Client::Follower),
            _ => None,
        }
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        client: &mut Client,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Client>, Problem> {
        let question = Question::decode(request.kind, &buffer[..request.length]);
        let mut handles = Resources::default();
        let result = match (&*client, question) {
            (_, None) => Err(Refusal::Request),
            (Client::System, Some(Question::Watch)) => {
                let rights = Rights::WAIT | Rights::TRANSFER;
                handles[0] = Some(self.changes.0.duplicate(rights)?);
                Ok((Answer::Watching, None))
            }
            (Client::System | Client::Session, Some(Question::OpenSession)) => {
                Ok((Answer::Shared, Some(Client::Session)))
            }
            (Client::Session | Client::Administrator { .. }, Some(Question::GetCorrection)) => {
                Ok((Answer::Correction(self.correction), None))
            }
            (
                Client::Session | Client::Administrator { .. } | Client::Follower,
                Some(Question::GetNetwork),
            ) => Ok((Answer::Network(self.network.clone()), None)),
            (Client::Follower, Some(Question::Follow)) => {
                let rights = Rights::WAIT | Rights::TRANSFER;
                handles[0] = Some(self.new_servers.0.duplicate(rights)?);
                Ok((Answer::Watching, None))
            }
            (Client::Follower, Some(question)) => self
                .follow(manager, question)?
                .map(|()| (Answer::Done, None)),
            (Client::Session, Some(Question::Administer(ticket))) => {
                let client = self.administer(manager, Ticket(ticket));
                client.map(|client| (Answer::Shared, Some(client)))
            }
            (Client::Administrator { name, until }, Some(question)) if nova_rt::now() < *until => {
                let result = self.change(question)?;
                let outcome = match result {
                    Ok(()) => Outcome::Success,
                    Err(_) => Outcome::Failure,
                };
                let action = match question {
                    Question::SetServers(_) => "ora-di-rete",
                    _ => "data-modificata",
                };
                self.audit.record(manager, action, name, outcome);
                result.map(|()| (Answer::Done, None))
            }
            _ => Err(Refusal::Denied),
        };
        let (answer, share) = result.unwrap_or_else(|refusal| (Answer::Refused(refusal), None));
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = answer.encode(&mut data);
        buffer[..length].copy_from_slice(&data[..length]);
        Ok(Reply {
            length,
            share,
            handles,
            ..Reply::new(kind)
        })
    }
}

impl ClockService {
    /// Controlla l'autorizzazione con il servizio di identità.
    fn administer(&mut self, manager: &mut Manager, ticket: Ticket) -> Result<Client, Refusal> {
        let identity = manager.connect(IDENTITY).ok().flatten().map(Identity);
        let identity = identity.ok_or(Refusal::Unavailable)?;
        match identity.ask(&IdentityRequest::RedeemClock(ticket), TIMEOUT) {
            Ok((IdentityReply::User(user), _)) => Ok(Client::Administrator {
                name: user.name,
                until: nova_rt::now() + ADMINISTRATION,
            }),
            Err(IdentityError::Refused(
                IdentityRefusal::Wrong | IdentityRefusal::Denied | IdentityRefusal::NotFound,
            )) => {
                self.audit
                    .record(manager, "amministrazione", UNKNOWN, Outcome::Denied);
                Err(Refusal::Denied)
            }
            _ => Err(Refusal::Unavailable),
        }
    }

    /// Una nuova correzione vale solo dopo essere stata salvata.
    fn change(&mut self, question: Question<'_>) -> Result<Result<(), Refusal>, Problem> {
        let new = match question {
            Question::SetDate(wanted) => {
                let Some(date) = nova_rt::date() else {
                    return Ok(Err(Refusal::Unavailable));
                };
                let Some(new) = correction(date.as_secs(), self.correction, wanted) else {
                    return Ok(Err(Refusal::Request));
                };
                new
            }
            Question::Restore => 0,
            Question::SetServers(text) => return self.set_servers(text),
            _ => return Ok(Err(Refusal::Denied)),
        };
        // Un amministratore ha guardato la data: i server possono di nuovo spostarla.
        self.allowance = Allowance::default();
        self.correct(new)
    }

    fn set_servers(&mut self, text: &str) -> Result<Result<(), Refusal>, Problem> {
        let Some(servers) = read_servers(text) else {
            return Ok(Err(Refusal::Request));
        };
        let [file, new_file, _] = SERVERS;
        self.folder
            .replace(file, new_file, write_servers(&servers).as_bytes())?;
        self.network = State {
            servers,
            outcome: None,
        };
        self.allowance = Allowance::default();
        self.new_servers.signal()?;
        Ok(Ok(()))
    }

    /// Una proposta di chi usa la rete, o il motivo per cui non ne ha.
    fn follow(
        &mut self,
        manager: &mut Manager,
        question: Question<'_>,
    ) -> Result<Result<(), Refusal>, Problem> {
        // Può averla preparata prima che un amministratore spegnesse tutto.
        if self.network.servers.is_empty() {
            return Ok(Err(Refusal::Denied));
        }
        let seconds = match question {
            Question::Propose(offset) => self.allowance.take(offset),
            Question::Report(failure) => Err(failure),
            _ => return Ok(Err(Refusal::Denied)),
        };
        self.network.outcome = Some(seconds.map(drop));
        let Ok(seconds @ (..=-1 | 1..)) = seconds else {
            return Ok(Ok(()));
        };
        let Some(date) = nova_rt::date() else {
            return Ok(Err(Refusal::Unavailable));
        };
        let wanted = date.as_secs().saturating_add_signed(seconds);
        let result = match correction(date.as_secs(), self.correction, wanted) {
            Some(new) => self.correct(new)?,
            None => Err(Refusal::Request),
        };
        let outcome = match result {
            Ok(()) => Outcome::Success,
            Err(_) => Outcome::Failure,
        };
        self.audit
            .record(manager, "data-modificata", FOLLOWER, outcome);
        Ok(result)
    }

    fn correct(&mut self, new: i64) -> Result<Result<(), Refusal>, Problem> {
        let content = write_file(new);
        self.folder.replace(FILE, NEW_FILE, content.as_bytes())?;
        self.correction = new;
        if let Err(error) = nova_rt::correct_date(&self.machine, new) {
            return Ok(Err(match error {
                CallError::Argument => Refusal::Request,
                _ => Refusal::Unavailable,
            }));
        }
        self.changes.signal()?;
        Ok(Ok(()))
    }
}

/// Ciò che `read` trova in un file. `None` se il file non esiste ancora, `Some(None)` se è alterato.
fn load<T>(
    folder: &mut Folder,
    file: &[u8],
    read: impl FnOnce(&str) -> Option<T>,
) -> Result<Option<Option<T>>, FilesError> {
    let mut content = [0; MAX_FILE];
    match folder.read_whole(file, &mut content) {
        Ok(Some(length)) => Ok(Some(str::from_utf8(&content[..length]).ok().and_then(read))),
        Ok(None) => Ok(None),
        Err(FilesError::Refused(FileRefusal::File(FileError::Damaged))) => Ok(Some(None)),
        Err(error) => Err(error),
    }
}
