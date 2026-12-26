//! Servizi dichiarati sul volume di sistema e loro gestore.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_identity_client::{Error, Identity, Reply, Request};
use nova_program::files::{Access, Folder, Kind, Options, Position, entries};
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::process::Outcome as ProcessOutcome;
use nova_rt::{CallError, MAX_HANDLES};
use nova_service_declaration::{Declaration, FILE, MAX_LENGTH, PROGRAM, select};
use nova_supervision::{
    CONNECT, CONNECTED, DEFINE, Definition, ENDED, GIVE, MAX_DEFINITION, MAX_NAME, NEED, PROTOCOL,
    REFUSED, UNAVAILABLE, is_valid_name,
};

use crate::Problem;
use crate::audit::Audit;
use crate::child::Child;
use crate::programs::{self, TRANSFER};
use crate::resources::Resources;
use crate::volumes::Volumes;

/// Cartella che contiene una cartella per ogni servizio.
const FOLDER: &str = "servizi";
/// Pagine del solo gestore: quelle dei servizi si aggiungono.
const OWN_PAGES: u64 = 600;
/// Il gestore concede 5 secondi ai servizi, poi li ferma.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(25);
/// Attesa delle ultime conferme del registro.
const AUDIT_TIMEOUT: Duration = Duration::from_secs(5);
/// Attesa del servizio di identità, che può dover ripartire.
const IDENTITY_TIMEOUT: Duration = Duration::from_secs(60);
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Servizio cercato da questo programma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Audit,
    Identity,
}

/// Collegamento al servizio di identità.
#[derive(Debug)]
enum Link {
    Closed,
    Connecting,
    Open(Identity),
}

/// Cartelle da consegnare a un servizio a ogni avvio.
struct Folders {
    service: String,
    folders: Vec<(Access, String)>,
}

pub(crate) struct Services {
    manager: Child,
    folders: Vec<Folders>,
    pub(crate) audit: Audit,
    identity: Link,
    /// Richieste di collegamento a cui il gestore deve ancora rispondere, in ordine.
    connecting: VecDeque<Target>,
    /// Pagine tolte al resto del sistema.
    pub(crate) pages: u64,
}

impl Services {
    /// Avvia i servizi dichiarati, che insieme possono occupare al massimo `limit` pagine. Uno
    /// sbagliato non impedisce agli altri di partire.
    pub(crate) fn start(
        resources: &Resources,
        volumes: &Volumes,
        limit: u64,
    ) -> Result<Self, Problem> {
        let mut audit = Audit::new();
        let mut refuse = |name: &str| audit.record("servizio-escluso", name, Outcome::Failure);

        let mut folder = open(volumes)?;
        let texts = read_declarations(folder.as_mut(), &mut refuse)?;
        let mut declarations = Vec::new();
        for (name, text) in &texts {
            match Declaration::parse(name, text) {
                Ok(declaration) => declarations.push(declaration),
                Err(error) => {
                    log!("Dichiarazione di {name} errata: {error:?}");
                    refuse(name);
                }
            }
        }

        let definitions: Vec<_> = declarations
            .iter()
            .map(|declaration| declaration.definition)
            .collect();
        let (selected, excluded) = select(&definitions, limit.saturating_sub(OWN_PAGES));
        for (index, reason) in excluded {
            let name = definitions[index].name;
            log!("Servizio {name} escluso: {reason:?}");
            refuse(name);
        }
        let used = selected.iter().map(|index| definitions[*index].pages);
        let pages = OWN_PAGES + used.sum::<u64>();

        let manager = Child::start(
            "gestore dei servizi",
            resources.program("servizi")?,
            (pages, 0),
            PROTOCOL,
            CLOSE_TIMEOUT,
        )?;
        let mut services = Self {
            manager,
            folders: Vec::new(),
            audit,
            identity: Link::Closed,
            connecting: VecDeque::new(),
            pages,
        };
        if let Some(folder) = &mut folder {
            for index in selected {
                services.define(folder, &declarations[index])?;
                // Il gestore può già chiedere le risorse dei primi.
                services.check(volumes)?;
            }
        }
        Ok(services)
    }

    fn define(
        &mut self,
        services: &mut Folder,
        declaration: &Declaration<'_>,
    ) -> Result<(), Problem> {
        let Definition { name, .. } = declaration.definition;
        let program = match programs::load(services, &alloc::format!("{name}/{PROGRAM}")) {
            Ok(program) => program,
            Err(problem) => {
                // Il gestore rifiuterà chi ne dipende.
                log!("Programma di {name} non letto: {problem:?}");
                self.audit
                    .record("servizio-escluso", name, Outcome::Failure);
                return Ok(());
            }
        };
        let folders = declaration.folders.iter();
        self.folders.push(Folders {
            service: name.into(),
            folders: folders
                .map(|(access, path)| (*access, (*path).into()))
                .collect(),
        });
        let mut buffer = [0; MAX_DEFINITION];
        let data = declaration.definition.encode(&mut buffer);
        let data = data.ok_or(Problem::Reply)?;
        self.manager.send(DEFINE, data, Some(program.0))
    }

    /// Oggetti da attendere insieme a quelli degli altri componenti.
    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        self.manager
            .handles()
            .into_iter()
            .chain(self.audit.handle())
    }

    /// Risponde al gestore e fa avanzare il registro, senza attendere.
    pub(crate) fn check(&mut self, volumes: &Volumes) -> Result<(), Problem> {
        let mut data = [0; 8 + MAX_NAME];
        while let Some(received) = self.manager.news(&mut data)? {
            let data = &data[..received.length];
            let [handle, ..] = received.handles;
            match (received.protocol, received.kind) {
                (PROTOCOL, NEED) => self.give(volumes, data)?,
                (PROTOCOL, ENDED) => {
                    let (outcome, name) = data.split_first_chunk().ok_or(Problem::Reply)?;
                    let outcome = ProcessOutcome::decode(u64::from_le_bytes(*outcome));
                    self.audit
                        .record("servizio-finito", text(name)?, result(outcome));
                }
                (PROTOCOL, REFUSED) => {
                    let (_, name) = data.split_first().ok_or(Problem::Reply)?;
                    self.audit
                        .record("servizio-escluso", text(name)?, Outcome::Failure);
                }
                (PROTOCOL, CONNECTED | UNAVAILABLE) => {
                    let channel = handle.map(Channel);
                    match self.connecting.pop_front().ok_or(Problem::Reply)? {
                        Target::Audit => self.audit.connected(channel),
                        Target::Identity => {
                            let channel = channel.ok_or(Problem::Missing("identita"))?;
                            self.identity = Link::Open(Identity(channel));
                        }
                    }
                }
                _ => return Err(Problem::Reply),
            }
        }
        if self.audit.advance() {
            self.connect(Target::Audit)?;
        }
        Ok(())
    }

    fn connect(&mut self, target: Target) -> Result<(), Problem> {
        let name = match target {
            Target::Audit => nova_audit_log::SERVICE,
            Target::Identity => nova_identity_protocol::SERVICE,
        };
        self.manager.send(CONNECT, name.as_bytes(), None)?;
        self.connecting.push_back(target);
        Ok(())
    }

    /// Invia una richiesta al servizio di identità e ne attende la risposta. Intanto continua a
    /// servire il gestore: il servizio potrebbe dover ancora ricevere le proprie cartelle.
    pub(crate) fn ask(
        &mut self,
        volumes: &Volumes,
        request: &Request<'_>,
    ) -> Result<(Reply, Option<Identity>), Problem> {
        let end = nova_rt::now() + IDENTITY_TIMEOUT;
        let mut is_sent = false;
        loop {
            self.check(volumes)?;
            match &self.identity {
                Link::Closed => {
                    self.connect(Target::Identity)?;
                    self.identity = Link::Connecting;
                    is_sent = false;
                    continue;
                }
                Link::Connecting => {}
                Link::Open(identity) => {
                    let result = if is_sent {
                        identity.receive(NOW)
                    } else {
                        is_sent = true;
                        identity
                            .send(request, NOW)
                            .and(Err(CallError::TimedOut.into()))
                    };
                    match result {
                        Err(Error::Call(CallError::TimedOut)) => {}
                        // Il servizio si è interrotto: la richiesta si ripete a quello nuovo.
                        Err(Error::Call(_)) => {
                            self.identity = Link::Closed;
                            continue;
                        }
                        result => return Ok(result?),
                    }
                }
            }
            let identity = match &self.identity {
                Link::Open(identity) => Some(&identity.0.0),
                _ => None,
            };
            let handles: Vec<_> = self.handles().chain(identity).collect();
            let left = end.saturating_sub(nova_rt::now());
            if let Err(error) = wait(&handles, Some(left)) {
                // Una risposta in ritardo non deve sembrare quella della prossima richiesta.
                self.identity = Link::Closed;
                return Err(error.into());
            }
        }
    }

    /// Consegna a un servizio le sue cartelle, o nessuna se una non si può aprire.
    fn give(&self, volumes: &Volumes, name: &[u8]) -> Result<(), Problem> {
        let mut services = self.folders.iter();
        let service = services.find(|folders| folders.service.as_bytes() == name);
        let service = service.ok_or(Problem::Reply)?;
        let mut handles = [const { None }; MAX_HANDLES];
        for (handle, (access, path)) in handles.iter_mut().zip(&service.folders) {
            match volumes.open(*access, path) {
                Ok(folder) => *handle = Some(folder.0),
                Err(Problem::Refused(refusal)) => {
                    log!(
                        "Cartella {path} di {} assente: {refusal:?}",
                        service.service
                    );
                    handles = [const { None }; MAX_HANDLES];
                    break;
                }
                Err(problem) => return Err(problem),
            }
        }
        self.manager.send_all(&mut Message {
            protocol: PROTOCOL,
            kind: GIVE,
            data: name,
            handles,
        })
    }

    /// Attende che il registro confermi le ultime operazioni.
    pub(crate) fn finish(&mut self, volumes: &Volumes) -> Result<(), Problem> {
        let end = nova_rt::now() + AUDIT_TIMEOUT;
        loop {
            self.check(volumes)?;
            if self.audit.is_done() {
                return Ok(());
            }
            let handles: Vec<_> = self.handles().collect();
            match wait(&handles, Some(end.saturating_sub(nova_rt::now()))) {
                Ok(_) => {}
                Err(CallError::TimedOut) => {
                    log!("Il registro delle operazioni non risponde");
                    return Ok(());
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

pub(crate) fn result(outcome: Option<ProcessOutcome>) -> Outcome {
    match outcome {
        Some(ProcessOutcome::Exited(0)) => Outcome::Success,
        _ => Outcome::Failure,
    }
}

fn text(name: &[u8]) -> Result<&str, Problem> {
    str::from_utf8(name).map_err(|_| Problem::Reply)
}

/// Apre la cartella dei servizi, se il volume la contiene.
fn open(volumes: &Volumes) -> Result<Option<Folder>, Problem> {
    match volumes.open(Access::READ, FOLDER) {
        Ok(channel) => Ok(Some(Folder::new(channel, TRANSFER)?)),
        Err(Problem::Refused(refusal)) => {
            log!("Nessun servizio sul disco: {refusal:?}");
            Ok(None)
        }
        Err(problem) => Err(problem),
    }
}

/// Nome e dichiarazione di ogni servizio. `refuse` riceve il nome di quelli che non si possono
/// leggere.
fn read_declarations(
    folder: Option<&mut Folder>,
    refuse: &mut impl FnMut(&str),
) -> Result<Vec<(String, String)>, Problem> {
    let mut texts = Vec::new();
    let Some(folder) = folder else {
        return Ok(texts);
    };
    for name in names(folder)? {
        let path = alloc::format!("{name}/{FILE}");
        let text = programs::read(folder, &path, MAX_LENGTH as u64)
            .and_then(|text| String::from_utf8(text).map_err(|_| Problem::Reply));
        match text {
            Ok(text) => texts.push((name, text)),
            Err(problem) => {
                log!("Dichiarazione di {name} non letta: {problem:?}");
                refuse(&name);
            }
        }
    }
    Ok(texts)
}

/// Nomi dei servizi, in ordine alfabetico: quello del disco può cambiare.
fn names(folder: &mut Folder) -> Result<Vec<String>, Problem> {
    let (directory, _) = folder.open(Options::READ, b"")?;
    let mut names = Vec::new();
    let mut position = Position::Start;
    let mut data = [0; 4 * entries::MAX_ENTRY];
    while position != Position::End {
        let length = folder.list(directory, &mut position, &mut data)?;
        let mut rest = &data[..length];
        while let Some((name, _, kind, next)) = entries::decode(rest) {
            rest = next;
            match str::from_utf8(name) {
                Ok(name) if kind == Kind::Directory && is_valid_name(name) => {
                    names.push(name.into());
                }
                Ok("." | "..") => {}
                _ => {
                    log!("Elemento ignorato nella cartella dei servizi");
                }
            }
        }
    }
    folder.close(directory)?;
    names.sort();
    Ok(names)
}
