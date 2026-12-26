//! Servizi dichiarati sul volume di sistema e loro gestore.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_identity_client::{Error, Identity};
use nova_permissions_client::{Error as PermissionError, Permissions};
use nova_program::files::{Access, Folder, Kind, Options, Position, entries};
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::process::Outcome as ProcessOutcome;
use nova_rt::{CallError, MAX_HANDLES};
use nova_secrets_client::{Error as SecretError, Secrets};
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
/// Attesa di una risposta: il servizio può dover ripartire.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Servizio cercato da questo programma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Audit,
    Identity,
    Permissions,
    Secrets,
}

impl Target {
    fn name(self) -> &'static str {
        match self {
            Self::Audit => nova_audit_log::SERVICE,
            Self::Identity => nova_identity_protocol::SERVICE,
            Self::Permissions => nova_permissions_client::SERVICE,
            Self::Secrets => nova_secrets_client::SERVICE,
        }
    }
}

/// Collegamento a un servizio che risponde a questo programma.
#[derive(Debug)]
enum Link {
    Closed,
    Connecting,
    Open(Channel),
}

/// Servizio a cui si possono fare richieste, una alla volta.
trait Remote {
    const TARGET: Target;
    type Request<'a>;
    type Reply;

    fn new(channel: Channel) -> Self;
    fn into_channel(self) -> Channel;
    fn send(&self, request: &Self::Request<'_>) -> Result<(), Problem>;
    /// Risposta già arrivata, oppure [`CallError::TimedOut`].
    fn receive(&self) -> Result<Self::Reply, Problem>;
}

impl Remote for Identity {
    const TARGET: Target = Target::Identity;
    type Request<'a> = nova_identity_client::Request<'a>;
    type Reply = (nova_identity_client::Reply, Option<Identity>);

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, request: &Self::Request<'_>) -> Result<(), Problem> {
        Ok(Self::send(self, request, NOW)?)
    }

    fn receive(&self) -> Result<Self::Reply, Problem> {
        Ok(Self::receive(self, NOW)?)
    }
}

impl Remote for Permissions {
    const TARGET: Target = Target::Permissions;
    type Request<'a> = nova_permissions_client::Request<'a>;
    type Reply = (nova_permissions_client::Reply, Option<Permissions>);

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, request: &Self::Request<'_>) -> Result<(), Problem> {
        Ok(Self::send(self, request, NOW)?)
    }

    fn receive(&self) -> Result<Self::Reply, Problem> {
        Ok(Self::receive(self, NOW)?)
    }
}

impl Remote for Secrets {
    const TARGET: Target = Target::Secrets;
    type Request<'a> = nova_secrets_client::Request<'a>;
    /// Numero e canale di una sessione appena aperta.
    type Reply = Option<(u32, Secrets)>;

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, request: &Self::Request<'_>) -> Result<(), Problem> {
        Ok(Self::send(self, request, NOW)?)
    }

    fn receive(&self) -> Result<Self::Reply, Problem> {
        match Self::receive(self, &mut nova_secrets_client::buffer(), NOW)? {
            (nova_secrets_client::Reply::Session(id), Some(secrets)) => Ok(Some((id, secrets))),
            _ => Ok(None),
        }
    }
}

/// Errore del kernel nel collegamento, distinto dai rifiuti del servizio.
fn call_error(problem: &Problem) -> Option<CallError> {
    match problem {
        Problem::Identity(Error::Call(error))
        | Problem::Permissions(PermissionError::Call(error))
        | Problem::Secrets(SecretError::Call(error)) => Some(*error),
        _ => None,
    }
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
    permissions: Link,
    secrets: Link,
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
            permissions: Link::Closed,
            secrets: Link::Closed,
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
                        target => {
                            let channel = channel.ok_or(Problem::Missing(target.name()))?;
                            *self.link(target) = Link::Open(channel);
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
        self.manager.send(CONNECT, target.name().as_bytes(), None)?;
        self.connecting.push_back(target);
        Ok(())
    }

    fn link(&mut self, target: Target) -> &mut Link {
        match target {
            Target::Permissions => &mut self.permissions,
            Target::Secrets => &mut self.secrets,
            Target::Audit | Target::Identity => &mut self.identity,
        }
    }

    pub(crate) fn ask_identity(
        &mut self,
        volumes: &Volumes,
        request: &nova_identity_client::Request<'_>,
    ) -> Result<(nova_identity_client::Reply, Option<Identity>), Problem> {
        self.ask::<Identity>(volumes, request)
    }

    pub(crate) fn ask_permissions(
        &mut self,
        volumes: &Volumes,
        request: &nova_permissions_client::Request<'_>,
    ) -> Result<(nova_permissions_client::Reply, Option<Permissions>), Problem> {
        self.ask::<Permissions>(volumes, request)
    }

    pub(crate) fn ask_secrets(
        &mut self,
        volumes: &Volumes,
        request: &nova_secrets_client::Request<'_>,
    ) -> Result<Option<(u32, Secrets)>, Problem> {
        self.ask::<Secrets>(volumes, request)
    }

    /// Invia una richiesta a un servizio e ne attende la risposta. Intanto continua a servire il
    /// gestore: il servizio potrebbe dover ancora ricevere le proprie cartelle.
    fn ask<R: Remote>(
        &mut self,
        volumes: &Volumes,
        request: &R::Request<'_>,
    ) -> Result<R::Reply, Problem> {
        let end = nova_rt::now() + ANSWER_TIMEOUT;
        let mut is_sent = false;
        loop {
            self.check(volumes)?;
            // Se il servizio si interrompe la richiesta si ripete a quello nuovo.
            let channel = match core::mem::replace(self.link(R::TARGET), Link::Closed) {
                Link::Closed => {
                    self.connect(R::TARGET)?;
                    *self.link(R::TARGET) = Link::Connecting;
                    is_sent = false;
                    continue;
                }
                Link::Connecting => {
                    *self.link(R::TARGET) = Link::Connecting;
                    None
                }
                Link::Open(channel) => {
                    let remote = R::new(channel);
                    let result = if is_sent {
                        remote.receive().map(Some)
                    } else {
                        is_sent = true;
                        remote.send(request).map(|()| None)
                    };
                    match (result, remote.into_channel()) {
                        (Ok(Some(reply)), channel) => {
                            *self.link(R::TARGET) = Link::Open(channel);
                            return Ok(reply);
                        }
                        (Ok(None), channel) => Some(channel),
                        (Err(problem), channel) => match call_error(&problem) {
                            Some(CallError::TimedOut) => Some(channel),
                            Some(_) => continue,
                            None => {
                                *self.link(R::TARGET) = Link::Open(channel);
                                return Err(problem);
                            }
                        },
                    }
                }
            };
            let answer = channel.as_ref().map(|channel| &channel.0);
            let handles: Vec<_> = self.handles().chain(answer).collect();
            let left = end.saturating_sub(nova_rt::now());
            // Dopo un errore il canale si chiude: una risposta in ritardo non deve sembrare quella
            // della prossima richiesta.
            wait(&handles, Some(left))?;
            if let Some(channel) = channel {
                *self.link(R::TARGET) = Link::Open(channel);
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
