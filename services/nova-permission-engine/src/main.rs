//! Servizio dei permessi: decide che cosa può usare un'applicazione.
//!
//! Le regole sono in `nova_permissions`. Il servizio non consegna risorse: chi avvia un'applicazione
//! le dà soltanto ciò che qui risulta concesso. Conserva anche le regole del firewall, che il servizio di rete
//! legge e applica.

#![no_std]
#![no_main]

extern crate alloc;

mod files;
mod firewall;

use core::arch::naked_asm;
use core::time::Duration;

use files::{CHOICES, FIREWALL, Files, Names};
use nova_audit_log::Result as Outcome;
use nova_permissions::firewall::Firewall;
use nova_permissions::{
    Choices, Error, MAX_LENGTH, PROTOCOL, Refusal, Reply as Answer, Request as Question, Resource,
    SavedChoice,
};
use nova_program::files as storage;
use nova_rt::heap::Heap;
use nova_rt::ipc::Channel;
use nova_service::{Audit, MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<Engine>(manager)
}

/// Errore dopo il quale il servizio deve ripartire.
#[derive(Debug)]
enum Problem {
    /// La cartella non è arrivata.
    Folder,
    File(#[expect(dead_code, reason = "compare nel registro")] storage::Error),
}

impl From<storage::Error> for Problem {
    fn from(error: storage::Error) -> Self {
        Self::File(error)
    }
}

/// Che cosa può fare chi possiede un canale.
enum Client {
    /// Avvia il sistema.
    System,
    /// Sessione con questo numero.
    Session(u32),
    /// Impostazioni: leggono il firewall e, con un biglietto, chiedono di modificarlo.
    Firewall,
    /// Servizio di rete, che applica le regole del firewall.
    Network,
    /// Modifica il firewall fino all'istante indicato.
    Administrator(Duration),
}

struct Engine {
    files: Files,
    choices: Choices,
    firewall: Firewall,
    /// Il servizio di rete, che riceve un messaggio a ogni modifica del firewall.
    watcher: Option<Channel>,
    audit: Audit,
}

type Outcomes = Result<(Answer, Option<Client>), Refusal>;

/// Legge un file. Se è alterato lo conserva con un altro nome e riparte da zero.
fn load<T: Default>(
    files: &mut Files,
    audit: &mut Audit,
    manager: &mut Manager,
    (names, action): (&Names, &str),
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<T, Problem> {
    if let Some(content) = files.load(names, parse)? {
        return Ok(content);
    }
    files.set_aside(names)?;
    audit.record(manager, action, "permessi", Outcome::Failure);
    Ok(T::default())
}

impl Service for Engine {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    type Client = Client;
    type Error = Problem;

    fn start(manager: &mut Manager, [folder, ..]: Resources) -> Result<Self, Problem> {
        let mut files = Files::open(folder.ok_or(Problem::Folder)?)?;
        let mut audit = Audit::default();
        // Senza scelte si chiede di nuovo all'utente: nessuno ottiene qualcosa in più.
        let file = (&CHOICES, "permessi-alterati");
        let choices = load(&mut files, &mut audit, manager, file, Choices::parse)?;
        // Senza regole restano i permessi, e ogni rete torna pubblica.
        let file = (&FIREWALL, "firewall-alterato");
        let firewall = load(&mut files, &mut audit, manager, file, Firewall::parse)?;
        Ok(Self {
            files,
            choices,
            firewall,
            watcher: None,
            audit,
        })
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        match name {
            "" => Some(Client::System),
            "rete" => Some(Client::Network),
            // Gli altri servizi non ne hanno bisogno: le risorse arrivano già limitate.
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
        let mut handles = Resources::default();
        let result = match (
            &*client,
            Question::decode(request.kind, &buffer[..request.length]),
        ) {
            (_, None) => Err(Refusal::Request),
            (Client::System, Some(question)) => self.answer_system(question),
            (Client::Session(id), Some(question)) => self.answer_session(manager, *id, question)?,
            (Client::Firewall, Some(Question::Administer(ticket))) => {
                self.administer(manager, ticket)
            }
            (Client::Network, Some(Question::Watch)) => match self.watch() {
                Ok(channel) => {
                    handles[0] = Some(channel.0);
                    Ok((Answer::Watching, None))
                }
                Err(refusal) => Err(refusal),
            },
            (Client::Network | Client::Firewall, Some(question)) => self.read_firewall(&question),
            (Client::Administrator(until), Some(question)) => {
                self.answer_administrator(manager, *until, question)?
            }
        };
        let (answer, share) = result.unwrap_or_else(|refusal| (Answer::Refused(refusal), None));
        let mut data = [0; MAX_LENGTH];
        // Ogni nome conservato rispetta i limiti, quindi la risposta trova sempre posto.
        let (kind, length) = answer.encode(&mut data).unwrap_or_default();
        buffer[..length].copy_from_slice(&data[..length]);
        Ok(Reply {
            kind,
            length,
            share,
            handles,
        })
    }
}

impl Engine {
    fn answer_system(&mut self, question: Question<'_>) -> Outcomes {
        match question {
            Question::OpenSession(owner) => {
                let id = self.choices.open_session(owner)?;
                Ok((Answer::Session(id), Some(Client::Session(id))))
            }
            Question::CloseSession(id) => {
                self.choices.close_session(id)?;
                Ok((Answer::Done, None))
            }
            _ => Err(Refusal::Denied),
        }
    }

    fn answer_session(
        &mut self,
        manager: &mut Manager,
        id: u32,
        question: Question<'_>,
    ) -> Result<Outcomes, Problem> {
        Ok(match question {
            Question::Evaluate(application, declared) => self
                .choices
                .evaluate(id, application.profile, application.name, declared)
                .map(|evaluation| (Answer::Evaluation(evaluation), None))
                .map_err(Refusal::from),
            Question::GetChoice(index) => self
                .choices
                .get(id, index as usize)
                .map(|(choice, is_permanent)| {
                    let choice = SavedChoice {
                        choice,
                        is_permanent,
                    };
                    (Answer::Choice(choice), None)
                })
                .map_err(Refusal::from),
            Question::Choose {
                application,
                resource,
                is_allowed,
                is_permanent,
            } => {
                let choice = nova_permissions::Choice {
                    profile: application.profile,
                    application: application.name.into(),
                    resource,
                    is_allowed,
                };
                let action = if is_allowed { "consenti" } else { "nega" };
                let subject = application.name;
                self.change(manager, action, resource, subject, |choices| {
                    choices.choose(id, choice, is_permanent)
                })?
            }
            Question::Forget(application, resource) => {
                let subject = application.name;
                self.change(manager, "dimentica", resource, subject, |choices| {
                    choices.forget(id, application.profile, application.name, resource)
                })?
            }
            Question::Administer(ticket) => self.administer(manager, ticket),
            Question::ShareFirewall => Ok((Answer::Firewall, Some(Client::Firewall))),
            question => self.read_firewall(&question),
        })
    }

    /// Una modifica vale solo dopo essere stata salvata, e resta nel registro delle operazioni.
    fn change(
        &mut self,
        manager: &mut Manager,
        action: &str,
        resource: Resource,
        subject: &str,
        change: impl FnOnce(&mut Choices) -> Result<(), Error>,
    ) -> Result<Outcomes, Problem> {
        let mut choices = self.choices.clone();
        let result = change(&mut choices);
        if result.is_ok() {
            let content = choices.write();
            if content != self.choices.write() {
                self.files.save(&CHOICES, &content)?;
            }
            self.choices = choices;
        }
        // Un nome non valido può essere qualsiasi testo.
        let (subject, outcome) = match result {
            Ok(()) => (subject, Outcome::Success),
            Err(Error::Forbidden | Error::SessionOnly) => (subject, Outcome::Denied),
            Err(Error::Name) => ("sconosciuto", Outcome::Failure),
            Err(Error::Limit | Error::NotFound) => (subject, Outcome::Failure),
        };
        let action = alloc::format!("{action}-{}", resource.name());
        self.audit.record(manager, &action, subject, outcome);
        Ok(result.map(|()| (Answer::Done, None)).map_err(Refusal::from))
    }
}
