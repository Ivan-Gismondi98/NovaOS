//! Servizio dell'orologio: unico programma che può regolare la data del computer.
//!
//! Il kernel somma una correzione alla data letta all'avvio. Il servizio la conserva in un file e la applica ogni volta
//! che parte. L'orologio del computer non cambia: lo può usare anche un altro sistema.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::String;
use core::arch::naked_asm;
use core::time::Duration;

use nova_audit_log::Result as Outcome;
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
/// Supera la lunghezza di ogni file valido.
const MAX_FILE: usize = 64;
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
}

struct ClockService {
    machine: Handle,
    folder: Folder,
    correction: i64,
    /// Segnalato a ogni modifica, per chi avvia il sistema.
    changes: Event,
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
        let correction = match load(&mut folder)? {
            Some(correction) => correction,
            None => {
                folder.rename(FILE, DAMAGED_FILE)?;
                folder.sync()?;
                audit.record(manager, "orologio-alterato", CLOCK, Outcome::Failure);
                0
            }
        };
        if let Err(error) = nova_rt::correct_date(&machine, correction) {
            // Senza una data da correggere il resto del servizio funziona comunque.
            let _ = nova_rt::log_format(format_args!("Data non corretta: {error:?}"));
        }
        Ok(Self {
            machine,
            folder,
            correction,
            changes: Event::new()?,
            audit,
        })
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        name.is_empty().then_some(Client::System)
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
                self.audit.record(manager, "data-modificata", name, outcome);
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
    fn change(&mut self, question: Question) -> Result<Result<(), Refusal>, Problem> {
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
            _ => return Ok(Err(Refusal::Denied)),
        };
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

/// Correzione salvata, o zero se non è mai stata scelta. `None` indica un file alterato.
fn load(folder: &mut Folder) -> Result<Option<i64>, FilesError> {
    let mut content = [0; MAX_FILE];
    match folder.read_whole(FILE, &mut content) {
        Ok(Some(length)) => Ok(str::from_utf8(&content[..length]).ok().and_then(read_file)),
        Ok(None) => Ok(Some(0)),
        Err(FilesError::Refused(FileRefusal::File(FileError::Damaged))) => Ok(None),
        Err(error) => Err(error),
    }
}
