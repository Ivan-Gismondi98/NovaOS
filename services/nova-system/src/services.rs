//! Servizi dichiarati sul volume di sistema e loro gestore.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use core::time::Duration;

use nova_audio_client::{Access as AudioAccess, Audio};
use nova_audit_log::Result as Outcome;
use nova_clock_client::{Clock, Error as ClockError, Reply as ClockReply, Request as ClockRequest};
use nova_diagnostics::{Service, State};
use nova_display_client::{Access as DisplayAccess, Control, Program as DisplayProgram};
use nova_identity_client::{Error, Identity};
use nova_net_client::{Access as NetworkAccess, Network};
use nova_package_client::{
    Error as PackageError, Packages, Reply as PackageReply, Request as PackageRequest,
};
use nova_permissions_client::{Error as PermissionError, Permissions};
use nova_preferences_client::{
    Error as PreferencesError, MAX_TEXT, Reply as PreferencesReply, Request as PreferencesRequest,
    Settings,
};
use nova_program::files::{
    Access, Error as FilesError, FileError, Folder, Kind, Options, Position,
    Refusal as FilesRefusal, entries,
};
use nova_program::startup;
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::process::{Outcome as ProcessOutcome, Priority};
use nova_rt::{CallError, MAX_HANDLES, Rights};
use nova_secrets_client::{Error as SecretError, Secrets};
use nova_service_declaration::{Declaration, Device, FILE, MAX_LENGTH, PROGRAM, select};
use nova_supervision::{
    CONNECT, CONNECTED, DEFINE, Definition, ENDED, GIVE, MAX_DEFINITION, MAX_NAME, NEED, PROTOCOL,
    REFUSED, RENEW, UNAVAILABLE, is_valid_name,
};
use nova_system_sounds_client::{
    Error as SoundError, Outcome as SoundOutcome, Reply as SoundReply, Request as SoundRequest,
    SystemSounds,
};
use nova_update_client::{
    Error as UpdateError, Reply as UpdateReply, Request as UpdateRequest, Updates,
};
use nova_vpn_client::Vpn;
use nova_wifi_client::{Request as WifiRequest, Wifi};

use crate::audit::Audit;
use crate::lock::for_service;
use crate::programs::{self, TRANSFER};
use crate::signals::{self, Cable, Signals};
use crate::{Base, Problem};
use nova_startup::Child;
use nova_startup::Resources;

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
/// Un suono dura al massimo 10 secondi.
const LONGEST_GOODBYE: Duration = Duration::from_secs(11);
/// Quelli scelti dall'utente possono essere più lunghi: chi sospende il computer non deve attenderli per intero.
const LONGEST_GOODNIGHT: Duration = Duration::from_secs(3);
const GOODBYE_PAUSE: Duration = Duration::from_millis(50);
/// Tempo in cui la scheda finisce ciò che ha ricevuto: il servizio audio ne prepara 20 millisecondi.
const CARD_DELAY: Duration = Duration::from_millis(100);
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Servizio cercato da questo programma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Audit,
    /// Suoni per gli eventi del sistema, su un canale diverso da [`Self::Sounds`].
    Signals,
    /// Stato del cavo, su un canale diverso da [`Self::Network`].
    Cable,
    Identity,
    Permissions,
    Secrets,
    Packages,
    Updates,
    Clock,
    Network,
    Audio,
    Sounds,
    Display,
    Preferences,
    Vpn,
    Wifi,
}

impl Target {
    fn name(self) -> &'static str {
        match self {
            Self::Audit => nova_audit_log::SERVICE,
            Self::Signals => nova_system_sounds_client::SERVICE,
            Self::Cable => nova_net_client::SERVICE,
            Self::Identity => nova_identity_protocol::SERVICE,
            Self::Permissions => nova_permissions_client::SERVICE,
            Self::Secrets => nova_secrets_client::SERVICE,
            Self::Packages => nova_package_client::SERVICE,
            Self::Updates => nova_update_client::SERVICE,
            Self::Clock => nova_clock_client::SERVICE,
            Self::Network => nova_net_client::SERVICE,
            Self::Audio => nova_audio_client::SERVICE,
            Self::Sounds => nova_system_sounds_client::SERVICE,
            Self::Display => nova_display_client::SERVICE,
            Self::Preferences => nova_preferences_client::SERVICE,
            Self::Vpn => nova_vpn_client::SERVICE,
            Self::Wifi => nova_wifi_client::SERVICE,
        }
    }
}

/// Collegamento a un servizio che risponde a questo programma.
#[derive(Debug)]
enum Link {
    Closed,
    Connecting,
    Open(Channel),
    /// Il servizio non esiste o è finito.
    Unavailable,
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

impl Remote for Packages {
    const TARGET: Target = Target::Packages;
    /// Chiede sempre un canale per una sessione.
    type Request<'a> = ();
    type Reply = Self;

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, (): &()) -> Result<(), Problem> {
        Ok(Self::send(self, &PackageRequest::OpenSession, NOW)?)
    }

    fn receive(&self) -> Result<Self, Problem> {
        match Self::receive(self, NOW)? {
            (PackageReply::Shared, Some(handle)) => Ok(Self(Channel(handle))),
            _ => Err(Problem::Reply),
        }
    }
}

impl Remote for Updates {
    const TARGET: Target = Target::Updates;
    /// Chiede sempre un canale per una sessione.
    type Request<'a> = ();
    type Reply = Self;

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, (): &()) -> Result<(), Problem> {
        Ok(Self::send(self, &UpdateRequest::OpenSession, NOW)?)
    }

    fn receive(&self) -> Result<Self, Problem> {
        match Self::receive(self, NOW)? {
            (UpdateReply::Shared, Some(handle)) => Ok(Self(Channel(handle))),
            _ => Err(Problem::Reply),
        }
    }
}

impl Remote for Clock {
    const TARGET: Target = Target::Clock;
    type Request<'a> = ClockRequest<'a>;
    /// Il canale o l'evento richiesto.
    type Reply = Handle;

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, request: &ClockRequest<'_>) -> Result<(), Problem> {
        Ok(Self::send(self, request, NOW)?)
    }

    fn receive(&self) -> Result<Handle, Problem> {
        match Self::receive(self, NOW)? {
            (ClockReply::Shared | ClockReply::Watching, Some(handle)) => Ok(handle),
            _ => Err(Problem::Reply),
        }
    }
}

impl Remote for Network {
    const TARGET: Target = Target::Network;
    /// Chiede sempre un canale per una sessione.
    type Request<'a> = ();
    type Reply = Self;

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, (): &()) -> Result<(), Problem> {
        Ok(self.request_share(NetworkAccess::ALL, NOW)?)
    }

    fn receive(&self) -> Result<Self, Problem> {
        self.receive_share(NOW)?.map_err(Problem::Network)
    }
}

impl Remote for Wifi {
    const TARGET: Target = Target::Wifi;
    /// Chiede sempre un canale. Come per la VPN, con quello dei segreti se la sessione è nuova.
    type Request<'a> = (WifiRequest<'a>, Cell<Option<Handle>>);
    type Reply = Self;

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, (request, handle): &Self::Request<'_>) -> Result<(), Problem> {
        Ok(Self::send(self, request, handle.take(), NOW)?)
    }

    fn receive(&self) -> Result<Self, Problem> {
        Self::receive(self, NOW)?.map_err(Problem::Wifi)
    }
}

impl Remote for Vpn {
    const TARGET: Target = Target::Vpn;
    /// Con il canale dei segreti da consegnare, che si può inviare una volta sola.
    type Request<'a> = (nova_vpn_client::Request<'a>, Cell<Option<Handle>>);
    /// Il canale chiesto, se la risposta ne prevede uno.
    type Reply = Option<Vpn>;

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, (request, handle): &Self::Request<'_>) -> Result<(), Problem> {
        Ok(Self::send(self, request, handle.take(), NOW)?)
    }

    fn receive(&self) -> Result<Self::Reply, Problem> {
        Self::receive(self, NOW)?.map_err(Problem::Vpn)
    }
}

impl Remote for Audio {
    const TARGET: Target = Target::Audio;
    /// Chiede sempre un canale per una sessione.
    type Request<'a> = ();
    type Reply = Self;

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, (): &()) -> Result<(), Problem> {
        Ok(self.request_share(AudioAccess::ALL, NOW)?)
    }

    fn receive(&self) -> Result<Self, Problem> {
        let shared = self.receive_share(NOW)?.map_err(Problem::Audio);
        shared.map(|(audio, _)| audio)
    }
}

pub(crate) enum SoundAnswer {
    /// Numero e canale di una sessione appena aperta.
    Session(u32, SystemSounds),
    /// Un suono è iniziato o è ancora in corso.
    Playing,
    Other,
}

impl Remote for SystemSounds {
    const TARGET: Target = Target::Sounds;
    type Request<'a> = SoundRequest<'a>;
    type Reply = SoundAnswer;

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, request: &Self::Request<'_>) -> Result<(), Problem> {
        Self::send(self, request, NOW).map_err(Problem::Sounds)
    }

    fn receive(&self) -> Result<Self::Reply, Problem> {
        let mut buffer = [0; nova_system_sounds_client::MAX_LENGTH];
        match Self::receive(self, &mut buffer, NOW).map_err(Problem::Sounds)? {
            (SoundReply::Session(id), Some(sounds)) => Ok(SoundAnswer::Session(id, sounds)),
            (SoundReply::Outcome(SoundOutcome::Played) | SoundReply::Playing(true), _) => {
                Ok(SoundAnswer::Playing)
            }
            _ => Ok(SoundAnswer::Other),
        }
    }
}

impl Remote for Control {
    const TARGET: Target = Target::Display;
    /// Chiede sempre un canale per una sessione, che potrà crearne per le applicazioni.
    type Request<'a> = ();
    type Reply = Self;

    fn new(channel: Channel) -> Self {
        Self(channel)
    }

    fn into_channel(self) -> Channel {
        self.0
    }

    fn send(&self, (): &()) -> Result<(), Problem> {
        Ok(self.request_share(DisplayAccess::Control, NOW)?)
    }

    fn receive(&self) -> Result<Self, Problem> {
        let shared = self.receive_share(NOW)?.map_err(Problem::Display);
        shared.map(Self)
    }
}

/// Il servizio grafico, per la schermata di accesso.
struct Guard(Control);

impl Remote for Guard {
    const TARGET: Target = Target::Display;
    type Request<'a> = ();
    type Reply = Channel;

    fn new(channel: Channel) -> Self {
        Self(Control(channel))
    }

    fn into_channel(self) -> Channel {
        self.0.0
    }

    fn send(&self, (): &()) -> Result<(), Problem> {
        let mut program = DisplayProgram::new("Accesso");
        program.rights.is_guard = true;
        let access = DisplayAccess::Windows(program);
        Ok(self.0.request_share(access, NOW)?)
    }

    fn receive(&self) -> Result<Channel, Problem> {
        self.0.receive_share(NOW)?.map_err(Problem::Display)
    }
}

/// Ciò che un utente ha scelto e il servizio grafico applica.
#[derive(Clone, Copy)]
pub(crate) enum Choices<'a> {
    Style(&'a str),
    Gestures(&'a str),
    /// Blocca lo schermo, o mostra le finestre con l'avviso da segnalare quando l'utente lo blocca, e con il computer a cui
    /// indicare l'applicazione in uso.
    Lock(bool, Option<&'a Handle>, Option<&'a Handle>),
}

/// Il servizio grafico, per applicare le scelte dell'utente.
struct Style(Control);

impl Remote for Style {
    const TARGET: Target = Target::Display;
    type Request<'a> = Choices<'a>;
    /// Falso se il servizio non le può applicare.
    type Reply = bool;

    fn new(channel: Channel) -> Self {
        Self(Control(channel))
    }

    fn into_channel(self) -> Channel {
        self.0.0
    }

    fn send(&self, choices: &Choices<'_>) -> Result<(), Problem> {
        let sent = match choices {
            Choices::Style(text) => self.0.request_style(text, NOW),
            Choices::Gestures(text) => self.0.request_gestures(text, NOW),
            Choices::Lock(is_locked, news, machine) => {
                let news = news.map(for_service).transpose()?;
                let rights = Rights::FOCUS | Rights::TRANSFER;
                let machine = machine.map(|machine| machine.duplicate(rights));
                let machine = machine.transpose()?;
                self.0.request_lock(*is_locked, news, machine, NOW)
            }
        };
        Ok(sent?)
    }

    fn receive(&self) -> Result<bool, Problem> {
        self.0.receive_style(NOW)?.map_err(Problem::Display)
    }
}

impl Remote for Settings {
    const TARGET: Target = Target::Preferences;
    type Request<'a> = PreferencesRequest<'a>;
    /// Testo, vuoto se la risposta non ne ha uno, e handle.
    type Reply = (String, Option<Handle>);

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
        let mut buffer = [0; MAX_TEXT];
        let (reply, handle) = Self::receive(self, &mut buffer, NOW)?;
        let text = match reply {
            PreferencesReply::Text(text) => text,
            _ => "",
        };
        Ok((text.into(), handle))
    }
}

/// Errore del kernel nel collegamento, distinto dai rifiuti del servizio.
fn call_error(problem: &Problem) -> Option<CallError> {
    match problem {
        Problem::Identity(Error::Call(error))
        | Problem::Permissions(PermissionError::Call(error))
        | Problem::Secrets(SecretError::Call(error))
        | Problem::Packages(PackageError::Call(error))
        | Problem::Sounds(SoundError::Call(error))
        | Problem::Updates(UpdateError::Call(error))
        | Problem::Clock(ClockError::Call(error))
        | Problem::Preferences(PreferencesError::Call(error))
        | Problem::Call(error) => Some(*error),
        _ => None,
    }
}

/// Risorse da consegnare a un servizio a ogni avvio.
struct Needs {
    service: String,
    devices: Vec<Device>,
    folders: Vec<(Access, String)>,
}

pub(crate) struct Services {
    manager: Child,
    needs: Vec<Needs>,
    /// Il servizio di rete, quello audio e quello grafico esistono, e il computer ha una scheda che il
    /// sistema sa usare.
    has_network: bool,
    has_audio: bool,
    pub(crate) has_display: bool,
    pub(crate) has_preferences: bool,
    pub(crate) has_vpn: bool,
    pub(crate) has_wifi: bool,
    pub(crate) audit: Audit,
    pub(crate) signals: Signals,
    cable: Cable,
    /// Per la diagnostica.
    pub(crate) report: Vec<Service>,
    identity: Link,
    permissions: Link,
    secrets: Link,
    packages: Link,
    updates: Link,
    clock: Link,
    network: Link,
    audio: Link,
    sounds: Link,
    display: Link,
    preferences: Link,
    vpn: Link,
    wifi: Link,
    /// Risposte del gestore per i due collegamenti di cui conta sapere quando cambiano.
    display_answers: u32,
    preferences_answers: u32,
    /// Richieste di collegamento a cui il gestore deve ancora rispondere, in ordine.
    connecting: VecDeque<Target>,
    /// Il gestore conosce tutti i servizi: prima negherebbe il collegamento a quelli che mancano, per sempre.
    is_defined: bool,
    /// Pagine tolte al resto del sistema.
    pub(crate) pages: u64,
}

impl Services {
    /// Avvia i servizi dichiarati, che insieme possono occupare al massimo `limit` pagine. Uno
    /// sbagliato non impedisce agli altri di partire.
    pub(crate) fn start(resources: &Resources, base: &Base, limit: u64) -> Result<Self, Problem> {
        let mut audit = Audit::new();
        let mut refuse = |name: &str| audit.record("servizio-escluso", name, Outcome::Failure);

        if !base.volumes.is_locked {
            forget_vpn(base);
        }
        let mut folder = open(base)?;
        let mut texts = read_declarations(folder.as_mut(), &mut refuse)?;
        if base.volumes.is_locked {
            keep_for_phrase(&mut texts);
        }
        let mut declarations = Vec::new();
        let mut report = Vec::new();
        let mut note = |name: &str, state| {
            let name = name.into();
            report.push(Service { name, state });
        };
        for (name, text) in &texts {
            match Declaration::parse(name, text) {
                Ok(declaration) if !declaration.devices.iter().all(|device| base.has(*device)) => {
                    log!("Servizio {name} escluso: nessun dispositivo utilizzabile");
                    note(name, State::NoDevice);
                }
                Ok(mut declaration) => {
                    declaration.add_optional(limit);
                    declarations.push(declaration);
                }
                Err(error) => {
                    log!("Dichiarazione di {name} errata: {error:?}");
                    refuse(name);
                    note(name, State::Excluded);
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
            note(name, State::Excluded);
        }
        let used = selected.iter().map(|index| definitions[*index].pages);
        let pages = OWN_PAGES + used.sum::<u64>();

        let manager = Child::start(
            "gestore dei servizi",
            resources.program("servizi")?,
            (pages, 0),
            Priority::Supervisor,
            PROTOCOL,
            CLOSE_TIMEOUT,
        )?;
        let mut services = Self {
            manager,
            needs: Vec::new(),
            has_network: false,
            has_audio: false,
            has_display: false,
            has_preferences: false,
            has_vpn: false,
            has_wifi: false,
            audit,
            signals: Signals::new(),
            cable: Cable::new(),
            identity: Link::Closed,
            permissions: Link::Closed,
            secrets: Link::Closed,
            packages: Link::Closed,
            updates: Link::Closed,
            clock: Link::Closed,
            network: Link::Closed,
            audio: Link::Closed,
            sounds: Link::Closed,
            display: Link::Closed,
            preferences: Link::Closed,
            vpn: Link::Closed,
            wifi: Link::Closed,
            display_answers: 0,
            preferences_answers: 0,
            report,
            connecting: VecDeque::new(),
            is_defined: false,
            pages,
        };
        if let Some(folder) = &mut folder {
            for index in selected {
                services.define(folder, &declarations[index])?;
                // Il gestore può già chiedere le risorse dei primi.
                services.check(base)?;
            }
        }
        services.is_defined = true;
        services.check(base)?;
        Ok(services)
    }

    fn note(&mut self, name: &str, state: State) {
        let name = name.into();
        self.report.push(Service { name, state });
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
                self.note(name, State::Excluded);
                return Ok(());
            }
        };
        self.note(name, State::Started);
        let folders = declaration.folders.iter();
        if name == nova_net_client::SERVICE {
            self.has_network = true;
            self.cable.watch();
        }
        self.has_audio |= name == nova_audio_client::SERVICE;
        self.has_display |= name == nova_display_client::SERVICE;
        self.has_preferences |= name == nova_preferences_client::SERVICE;
        self.has_vpn |= name == nova_vpn_client::SERVICE;
        self.has_wifi |= name == nova_wifi_client::SERVICE;
        self.needs.push(Needs {
            service: name.into(),
            devices: declaration.devices.clone(),
            folders: folders
                .map(|(access, path)| (*access, (*path).into()))
                .collect(),
        });
        let mut buffer = [0; MAX_DEFINITION];
        let definition = Definition {
            arguments: [startup::SERVICE, 0],
            ..declaration.definition
        };
        let data = definition.encode(&mut buffer);
        let data = data.ok_or(Problem::Reply)?;
        Ok(self.manager.send(DEFINE, data, Some(program.0))?)
    }

    /// Oggetti da attendere insieme a quelli degli altri componenti.
    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        self.manager
            .handles()
            .into_iter()
            .chain(self.audit.handle())
            .chain(self.signals.handle())
            .chain(self.cable.handle())
    }

    /// Collegamenti che avvisano, chiudendosi, che un servizio si è interrotto.
    pub(crate) fn look_handles(&self) -> impl Iterator<Item = &Handle> {
        [&self.display, &self.preferences]
            .into_iter()
            .filter_map(|link| match link {
                Link::Open(channel) => Some(&channel.0),
                _ => None,
            })
    }

    /// Collegamento attuale al servizio grafico e a quello delle preferenze. Un numero diverso da quello
    /// precedente, o nessuno, indica un servizio che non sa ciò che era stato detto all'altro. Va chiamata solo
    /// quando non si attende una risposta.
    pub(crate) fn look_links(&mut self) -> [Option<u32>; 2] {
        let links = [
            (&mut self.display, self.display_answers),
            (&mut self.preferences, self.preferences_answers),
        ];
        links.map(|(link, answers)| {
            if let Link::Open(channel) = link
                && channel.receive(&mut [], NOW).err() != Some(CallError::TimedOut)
            {
                *link = Link::Closed;
            }
            (!matches!(link, Link::Closed)).then_some(answers)
        })
    }

    /// Risponde al gestore e fa avanzare il registro, senza attendere.
    pub(crate) fn check(&mut self, base: &Base) -> Result<(), Problem> {
        let mut data = [0; 8 + MAX_NAME];
        while let Some(received) = self.manager.news(&mut data)? {
            let data = &data[..received.length];
            let [handle, ..] = received.handles;
            match (received.protocol, received.kind) {
                (PROTOCOL, NEED) => self.give(base, data, true)?,
                (PROTOCOL, RENEW) => self.give(base, data, false)?,
                (PROTOCOL, ENDED) => {
                    let (outcome, name) = data.split_first_chunk().ok_or(Problem::Reply)?;
                    let outcome = ProcessOutcome::decode(u64::from_le_bytes(*outcome));
                    let result = result(outcome);
                    self.audit.record("servizio-finito", text(name)?, result);
                    if result != Outcome::Success {
                        self.signals.send(signals::FAILED);
                    }
                }
                (PROTOCOL, REFUSED) => {
                    let (_, name) = data.split_first().ok_or(Problem::Reply)?;
                    self.audit
                        .record("servizio-escluso", text(name)?, Outcome::Failure);
                    self.signals.send(signals::FAILED);
                }
                (PROTOCOL, CONNECTED | UNAVAILABLE) => {
                    let channel = handle.map(Channel);
                    match self.connecting.pop_front().ok_or(Problem::Reply)? {
                        Target::Audit => self.audit.connected(channel),
                        Target::Signals => self.signals.connected(channel),
                        Target::Cable => self.cable.connected(channel),
                        target => {
                            match target {
                                Target::Display => self.display_answers += 1,
                                Target::Preferences => self.preferences_answers += 1,
                                _ => {}
                            }
                            *self.link(target) = channel.map_or(Link::Unavailable, Link::Open);
                        }
                    }
                }
                _ => return Err(Problem::Reply),
            }
        }
        if !self.is_defined {
            return Ok(());
        }
        if self.audit.advance() {
            self.connect(Target::Audit)?;
        }
        if self.cable.advance(&mut self.signals) {
            self.connect(Target::Cable)?;
        }
        if self.signals.advance() {
            self.connect(Target::Signals)?;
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
            Target::Packages => &mut self.packages,
            Target::Updates => &mut self.updates,
            Target::Clock => &mut self.clock,
            Target::Network => &mut self.network,
            Target::Audio => &mut self.audio,
            Target::Sounds => &mut self.sounds,
            Target::Display => &mut self.display,
            Target::Preferences => &mut self.preferences,
            Target::Vpn => &mut self.vpn,
            Target::Wifi => &mut self.wifi,
            Target::Audit | Target::Signals | Target::Cable | Target::Identity => {
                &mut self.identity
            }
        }
    }

    pub(crate) fn ask_identity(
        &mut self,
        base: &Base,
        request: &nova_identity_client::Request<'_>,
    ) -> Result<(nova_identity_client::Reply, Option<Identity>), Problem> {
        self.ask::<Identity>(base, request)
    }

    pub(crate) fn ask_permissions(
        &mut self,
        base: &Base,
        request: &nova_permissions_client::Request<'_>,
    ) -> Result<(nova_permissions_client::Reply, Option<Permissions>), Problem> {
        self.ask::<Permissions>(base, request)
    }

    pub(crate) fn ask_secrets(
        &mut self,
        base: &Base,
        request: &nova_secrets_client::Request<'_>,
    ) -> Result<Option<(u32, Secrets)>, Problem> {
        self.ask::<Secrets>(base, request)
    }

    /// Canale verso il servizio dei pacchetti per una sessione. Se manca le applicazioni già installate
    /// funzionano comunque.
    pub(crate) fn open_packages(&mut self, base: &Base) -> Result<Option<Packages>, Problem> {
        self.open_optional(base)
    }

    /// Canale verso il servizio degli aggiornamenti per una sessione. Manca se il disco non ha due versioni
    /// del sistema.
    pub(crate) fn open_updates(&mut self, base: &Base) -> Result<Option<Updates>, Problem> {
        if !base.has(Device::Versions) {
            return Ok(None);
        }
        self.open_optional(base)
    }

    /// Canale verso il servizio dell'orologio per una sessione.
    pub(crate) fn open_clock(&mut self, base: &Base) -> Result<Option<Clock>, Problem> {
        let channel = self.ask_optional::<Clock>(base, &ClockRequest::OpenSession)?;
        Ok(channel.map(|channel| Clock(Channel(channel))))
    }

    /// Evento segnalato quando la data cambia.
    pub(crate) fn watch_date(&mut self, base: &Base) -> Result<Option<Handle>, Problem> {
        self.ask_optional::<Clock>(base, &ClockRequest::Watch)
    }

    /// Canale verso la rete per una sessione.
    pub(crate) fn open_network(&mut self, base: &Base) -> Result<Option<Network>, Problem> {
        if !self.has_network {
            return Ok(None);
        }
        self.open_optional(base)
    }

    /// Apre la sessione di un utente nel servizio Wi-Fi, che da qui torna da solo alle reti conservate.
    pub(crate) fn open_wifi(
        &mut self,
        base: &Base,
        user: &str,
        secrets: Secrets,
    ) -> Result<Option<Wifi>, Problem> {
        let request = WifiRequest::OpenSession(user);
        self.ask_optional::<Wifi>(base, &(request, Cell::new(Some(secrets.0.0))))
    }

    /// Un altro canale per la sessione già aperta con [`Self::open_wifi`]. Manca se il servizio è ripartito.
    pub(crate) fn share_wifi(&mut self, base: &Base) -> Result<Option<Wifi>, Problem> {
        self.ask_optional::<Wifi>(base, &(WifiRequest::Share, Cell::new(None)))
    }

    /// Apre la sessione di un utente nel servizio della VPN, che parte solo quando serve.
    pub(crate) fn open_vpn(
        &mut self,
        base: &Base,
        user: &str,
        secrets: Secrets,
    ) -> Result<Option<Vpn>, Problem> {
        let request = nova_vpn_client::Request::OpenSession(user);
        let answer = self.ask_vpn(base, request, Some(secrets.0.0))?;
        Ok(answer.flatten())
    }

    /// Un altro canale per la sessione già aperta con [`Self::open_vpn`]. Manca se il servizio è ripartito.
    pub(crate) fn share_vpn(&mut self, base: &Base) -> Result<Option<Vpn>, Problem> {
        let answer = self.ask_vpn(base, nova_vpn_client::Request::Share, None)?;
        Ok(answer.flatten())
    }

    /// Conclude la VPN di una sessione finita. Se non è possibile il traffico resta fermo.
    pub(crate) fn close_vpn(&mut self, base: &Base) -> Result<(), Problem> {
        let request = nova_vpn_client::Request::CloseSession;
        if self.ask_vpn(base, request, None)?.is_some() {
            log!("VPN conclusa");
        } else {
            log!("VPN non conclusa");
        }
        Ok(())
    }

    /// Un rifiuto o un servizio bloccato non fermano il sistema: compaiono solo nel registro.
    fn ask_vpn(
        &mut self,
        base: &Base,
        request: nova_vpn_client::Request<'_>,
        secrets: Option<Handle>,
    ) -> Result<Option<Option<Vpn>>, Problem> {
        match self.ask_optional::<Vpn>(base, &(request, Cell::new(secrets))) {
            Err(Problem::Call(CallError::TimedOut)) => {
                log!("Il servizio della VPN non risponde");
                Ok(None)
            }
            answer => answer,
        }
    }

    /// Canale verso l'audio per una sessione, che controlla anche il volume generale.
    pub(crate) fn open_audio(&mut self, base: &Base) -> Result<Option<Audio>, Problem> {
        if !self.has_audio {
            return Ok(None);
        }
        self.open_optional(base)
    }

    /// Richiesta al servizio dei suoni di sistema, che non richiede una scheda audio. Senza risposta il resto
    /// del sistema prosegue.
    pub(crate) fn ask_sounds(
        &mut self,
        base: &Base,
        request: &SoundRequest<'_>,
    ) -> Result<SoundAnswer, Problem> {
        match self.ask_optional::<SystemSounds>(base, request) {
            Ok(answer) => Ok(answer.unwrap_or(SoundAnswer::Other)),
            Err(Problem::Call(CallError::TimedOut)) => {
                log!("I suoni di sistema non rispondono");
                Ok(SoundAnswer::Other)
            }
            Err(problem) => Err(problem),
        }
    }

    /// Saluto prima dello spegnimento o del riavvio.
    pub(crate) fn say_goodbye(&mut self, base: &Base) -> Result<(), Problem> {
        self.say(base, signals::STOPPING, LONGEST_GOODBYE)
    }

    /// Suono prima della sospensione, che ferma anche la scheda audio.
    pub(crate) fn say_goodnight(&mut self, base: &Base) -> Result<(), Problem> {
        self.say(base, signals::SLEEPING, LONGEST_GOODNIGHT)
    }

    /// I dispositivi sono ripartiti dopo una sospensione.
    pub(crate) fn woken(&mut self) {
        self.cable.woken();
    }

    /// Fa sentire un suono e ne attende la fine, ma non oltre `limit`. Se l'utente non lo sentirebbe non si attende
    /// nulla.
    fn say(&mut self, base: &Base, event: &str, limit: Duration) -> Result<(), Problem> {
        let end = nova_rt::now() + limit;
        let mut request = SoundRequest::Play(event);
        let mut has_played = false;
        while let SoundAnswer::Playing = self.ask_sounds(base, &request)?
            && nova_rt::now() < end
        {
            nova_rt::sleep(GOODBYE_PAUSE)?;
            request = SoundRequest::IsPlaying;
            has_played = true;
        }
        if has_played {
            // Il servizio audio consegna alla scheda gli ultimi periodi prima che escano.
            nova_rt::sleep(CARD_DELAY)?;
        } else {
            log!("Nessun suono da attendere: è spento o non si può sentire");
        }
        Ok(())
    }

    /// Canale con cui una sessione apre il servizio grafico alle applicazioni.
    pub(crate) fn open_display(&mut self, base: &Base) -> Result<Option<Control>, Problem> {
        if !self.has_display {
            return Ok(None);
        }
        self.open_optional(base)
    }

    /// Applica le scelte dell'utente a finestre, programmi e input. Falso se non è possibile.
    pub(crate) fn apply(&mut self, base: &Base, choices: Choices<'_>) -> Result<bool, Problem> {
        self.ask::<Style>(base, &choices)
    }

    /// Blocca lo schermo o mostra le finestre.
    pub(crate) fn lock(
        &mut self,
        base: &Base,
        is_locked: bool,
        news: Option<&Handle>,
    ) -> Result<(), Problem> {
        // A schermo bloccato nessuna applicazione è in uso.
        let machine = base.clock.as_ref().filter(|_| !is_locked);
        let choices = Choices::Lock(is_locked, news, machine);
        self.ask::<Style>(base, &choices).map(drop)
    }

    /// Canale per la schermata di accesso, l'unica che si vede quando lo schermo è bloccato.
    pub(crate) fn open_guard(&mut self, base: &Base) -> Result<Option<Channel>, Problem> {
        self.ask_optional::<Guard>(base, &())
    }

    pub(crate) fn ask_preferences(
        &mut self,
        base: &Base,
        request: &PreferencesRequest<'_>,
    ) -> Result<(String, Option<Handle>), Problem> {
        self.ask::<Settings>(base, request)
    }

    /// Canale per una sessione verso un servizio facoltativo.
    fn open_optional<R>(&mut self, base: &Base) -> Result<Option<R>, Problem>
    where
        R: for<'a> Remote<Request<'a> = (), Reply = R>,
    {
        self.ask_optional::<R>(base, &())
    }

    /// Come [`Self::ask`], per un servizio senza il quale il resto del sistema funziona comunque.
    fn ask_optional<R: Remote>(
        &mut self,
        base: &Base,
        request: &R::Request<'_>,
    ) -> Result<Option<R::Reply>, Problem> {
        match self.ask::<R>(base, request) {
            Ok(reply) => Ok(Some(reply)),
            Err(
                problem @ (Problem::Missing(_)
                | Problem::Packages(_)
                | Problem::Updates(_)
                | Problem::Clock(_)
                | Problem::Network(_)
                | Problem::Wifi(_)
                | Problem::Audio(_)
                | Problem::Vpn(_)
                | Problem::Sounds(_)
                | Problem::Display(_)),
            ) => {
                log!("Servizio {} non disponibile: {problem:?}", R::TARGET.name());
                Ok(None)
            }
            Err(problem) => Err(problem),
        }
    }

    /// Invia una richiesta a un servizio e ne attende la risposta. Intanto continua a servire il
    /// gestore: il servizio potrebbe dover ancora ricevere le proprie cartelle.
    fn ask<R: Remote>(
        &mut self,
        base: &Base,
        request: &R::Request<'_>,
    ) -> Result<R::Reply, Problem> {
        let end = nova_rt::now() + ANSWER_TIMEOUT;
        let mut is_sent = false;
        loop {
            self.check(base)?;
            // Se il servizio si interrompe la richiesta si ripete a quello nuovo.
            let channel = match core::mem::replace(self.link(R::TARGET), Link::Closed) {
                Link::Closed => {
                    self.connect(R::TARGET)?;
                    *self.link(R::TARGET) = Link::Connecting;
                    is_sent = false;
                    continue;
                }
                Link::Unavailable => return Err(Problem::Missing(R::TARGET.name())),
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

    /// Consegna a un servizio le sue risorse, o nessuna se una cartella non si può aprire. Con `is_starting`
    /// attende che il dispositivo sia pronto.
    /// Consegna le risorse aggiornate ai servizi che usano dispositivi di questi tipi. A quelli non in corso non servono:
    /// le chiederanno alla partenza.
    pub(crate) fn renew(&self, base: &Base, kinds: &[Device]) -> Result<(), Problem> {
        for needs in &self.needs {
            if needs.devices.iter().any(|device| kinds.contains(device)) {
                self.give(base, needs.service.as_bytes(), false)?;
            }
        }
        Ok(())
    }

    fn give(&self, base: &Base, name: &[u8], is_starting: bool) -> Result<(), Problem> {
        let mut services = self.needs.iter();
        let service = services.find(|needs| needs.service.as_bytes() == name);
        let service = service.ok_or(Problem::Reply)?;
        let mut handles = [const { None }; MAX_HANDLES];
        let mut free = handles.iter_mut();
        for device in &service.devices {
            // Ogni dispositivo occupa almeno un posto, anche senza driver: il servizio lo capisce da sé.
            let channels = base.connect_service(*device, is_starting)?;
            let count = channels.len().max(1);
            for (handle, channel) in free.by_ref().take(count).zip(channels) {
                *handle = Some(channel.0);
            }
        }
        for (handle, (access, path)) in free.zip(&service.folders) {
            match base.volumes.open(*access, path) {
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
        Ok(self.manager.send_all(&mut Message {
            protocol: PROTOCOL,
            kind: GIVE,
            data: name,
            handles,
        })?)
    }

    /// Attende che il registro confermi le ultime operazioni.
    pub(crate) fn finish(&mut self, base: &Base) -> Result<(), Problem> {
        let end = nova_rt::now() + AUDIT_TIMEOUT;
        loop {
            self.check(base)?;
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
fn open(Base { volumes, .. }: &Base) -> Result<Option<Folder>, Problem> {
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

/// Lascia solo i servizi che servono a chiedere la frase dei dati cifrati: lo schermo e ciò da cui dipende, se non usa
/// cartelle dei dati.
fn keep_for_phrase(texts: &mut Vec<(String, String)>) {
    let mut wanted = Vec::from([String::from(nova_display_client::SERVICE)]);
    let mut kept = Vec::new();
    while let Some(name) = wanted.pop() {
        let Some(index) = texts.iter().position(|(found, _)| *found == name) else {
            continue;
        };
        let (name, text) = texts.swap_remove(index);
        let Ok(declaration) = Declaration::parse(&name, &text) else {
            continue;
        };
        if !(declaration.folders.iter()).all(|(_, path)| crate::Volumes::is_of_system(path)) {
            continue;
        }
        let others = declaration.definition.dependencies();
        wanted.extend(others.map(|other| String::from(other.name)));
        kept.push((name, text));
    }
    *texts = kept;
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

/// Dopo l'accensione nessuna VPN è in uso: il file serve soltanto se il servizio di rete riparte.
fn forget_vpn(Base { volumes, .. }: &Base) {
    let folder = volumes.open(Access::ALL, nova_net_client::SERVICE);
    let Ok(mut folder) = folder.and_then(|channel| Ok(Folder::new(channel, TRANSFER)?)) else {
        return;
    };
    match folder.remove(Kind::File, nova_net_client::tunnel::FILE.as_bytes()) {
        Ok(()) => {
            log!("VPN precedente dimenticata");
        }
        Err(FilesError::Refused(FilesRefusal::File(FileError::NotFound))) => {}
        // Il traffico resta fermo finché l'utente non si scollega dalla VPN.
        Err(error) => {
            log!("Stato della VPN non eliminato: {error:?}");
        }
    }
}
