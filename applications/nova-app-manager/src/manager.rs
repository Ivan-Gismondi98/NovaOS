//! Parte che usa i servizi di NOVA OS.

use std::collections::VecDeque;
use std::fs::{self, FileType};
use std::io;
use std::mem::{self, ManuallyDrop};
use std::os::nova::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

use nova_app_manifest::{Kind, Manifest, Platform};
use nova_app_protocol::{
    DESKTOP, Ended, FilesPage, MAX_LENGTH, MemoryAlert, OPEN, Opening, Outcome, PROTOCOL, Refusal,
    Reply, Request, SERVICE, SHOW_PAGE,
};
use nova_backup_control::{PARTIAL, RESTORED, free_name};
use nova_device_access_client::Cards;
use nova_display_client::{Error as DisplayError, Program, ProgramRights, Wish};
use nova_intelligence::Hub;
use nova_intelligence_protocol::Client;
use nova_launcher::{Application, OpenError};
use nova_permissions_client::{
    Error as PermissionError, Permissions, Refusal as PermissionRefusal, Request as Permission,
    Resource,
};
use nova_rt::ipc::{Channel, Handle, Message, wait_with};
use nova_rt::{CallError, Rights, process};
use nova_session_door::Suspension;
use nova_supervision::session::is_deliberate;
use nova_system_sounds_client::{Error as SoundError, SystemSounds};

use crate::channels::Channels;
use crate::controls;
use crate::display::{Display, Entrance};
use crate::file_chooser::{CHOOSER, SystemChooser};
use crate::fonts::Fonts;
use crate::password_chooser;
use crate::pressure::Pressure;
use crate::relay::Relay;
use crate::zone;

/// Cartella personale dell'utente.
const HOME: &str = "/dati";
/// La sua parte che l'utente vede e modifica: il resto sono i dati delle applicazioni.
pub(crate) const DOCUMENTS: &str = "/dati/documenti";
/// Nome della scrivania per l'utente.
const DESKTOP_NAME: &str = "Scrivania";
/// Impostazioni: l'unica applicazione che cambia le preferenze dell'utente e i permessi delle altre.
const SETTINGS: &str = "impostazioni";
/// Il programma con cui l'utente gestisce i file.
const FILES: &str = "rustyfiles";
/// Il programma che mostra le risorse in uso.
const MONITOR: &str = "rustymonitor";
/// Il programma con cui l'utente conserva un'immagine dello schermo.
const SHOT: &str = "rustyshot";
/// RustyTerminal con la shell del sistema.
const TERMINAL: &str = "rustyterminal";
/// Il programma che ripara i dischi esterni.
const DISKS: &str = "rustydisks";
/// Il programma che mostra le protezioni del computer e, a un amministratore, il registro delle operazioni.
const SECURITY: &str = "rustysecurity";
const IDENTITY: &str = "identita";
/// Installa le applicazioni degli archivi.
const STORE: &str = "rustystore";
/// Esegue i comandi scritti dall'utente, e ne passa le domande al modello locale.
const ASSISTANT: &str = "nova-assistant";
/// Conserva le password.
const VAULT: &str = "rustyvault";
/// Il solo programma che può chiedere all'utente una password dell'archivio.
const BROWSER: &str = "nova-browser";
/// Servizi della sessione che ricevono, oltre a quelli di ogni applicazione: preferenze, copie di sicurezza, VPN,
/// Wi-Fi e, per la password di chi le usa, identità.
const SETTINGS_SERVICES: [&str; 5] = [
    nova_preferences_client::SERVICE,
    IDENTITY,
    nova_backup_control::SERVICE,
    nova_vpn_client::SERVICE,
    nova_wifi_client::SERVICE,
];
/// Servizi della sessione che la scrivania non riceve.
const WITHOUT_DESKTOP: [&str; 1] = [nova_backup_control::SERVICE];
/// Il programma che mostra le immagini.
const PHOTOS: &str = "rustyphotos";
/// Cartella in cui RustyShot conserva le proprie, dentro ai documenti.
const PICTURES: &str = "Immagini";
/// Applicazioni avviate nello stesso momento.
const MAX_RUNNING: usize = 19;
const PAGE: u64 = 4096;
/// Memoria che deve restare libera per avviare un'altra applicazione. Una con una finestra ne usa circa 16 MiB: con
/// meno si aprirebbe solo per interrompersi.
const FREE_MEMORY: u64 = 32 << 20;
/// Con il motore delle pagine: quanto basta per aprire un sito. Ne può occupare di più, se c'è.
const ENGINE_MEMORY: u64 = 700 << 20;
/// Memoria che il motore lascia al browser e alle altre applicazioni, almeno: una pagina che ne chiede sempre di più
/// non deve chiuderli.
const SPARE_MEMORY: u64 = 60 << 20;
/// Con più memoria ne lascia una parte su tante: chi ha un computer più grande apre più applicazioni.
const SPARE_PART: u64 = 8;
/// Servizi della sessione, al massimo.
const MAX_SERVICES: usize = 7;
// Si attendono insieme, per ognuna, la sua fine e il suo ingresso, più la scrivania con i suoi canali, i sei delle
// impostazioni, i due di RustyFiles e di RustySecurity, quello di RustyMonitor, di RustyDisks, di RustyStore e di NOVA
// Assistant. La finestra per scegliere un file ne aggiunge tre, l'avviso della memoria uno, l'intelligenza artificiale uno.
const _: () = assert!(
    2 * MAX_RUNNING + 3 + MAX_SERVICES - WITHOUT_DESKTOP.len() + 14 + 3 + 1 + 1
        <= nova_rt::MAX_WAIT
);
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
/// Tempo concesso a un servizio che nessuno usa più, per concludere ciò che stava scrivendo.
const SERVICE_END: Duration = Duration::from_secs(5);
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Attesa prima di riprovare a scrivere alla scrivania, se non legge i messaggi.
const RETRY: Option<Duration> = Some(Duration::from_millis(100));
/// Attesa prima di riavviare la scrivania, che raddoppia a ogni interruzione ravvicinata.
const FIRST_DELAY: Duration = Duration::from_millis(250);
const MAX_FAILURES: u32 = 6;
/// Tempo concesso alla riparazione di un disco, quando l'utente esce, per concludere ciò che stava scrivendo.
const REPAIR_END: Duration = Duration::from_secs(60);
/// Una scrivania rimasta attiva così a lungo non conta le interruzioni precedenti.
const STABLE: Duration = Duration::from_secs(60);

struct Running {
    id: u32,
    name: String,
    child: Child,
    display: Option<Entrance>,
    /// All'avvio aveva il permesso di leggere i documenti.
    has_documents: bool,
    /// Può chiedere all'utente una password di RustyVault.
    is_browser: bool,
    /// Per alcune applicazioni del sistema, il canale con cui si rivolgono al gestore.
    requests: Option<(Asker, Channel)>,
    /// Applicazione del sistema che si apre una sola volta.
    is_single: bool,
    /// Ha un canale verso l'intelligenza artificiale.
    uses_intelligence: bool,
    /// L'utente ha chiesto di fermarla.
    is_stopped: bool,
    /// Servizi di altri pacchetti che ha ricevuto.
    services: Vec<String>,
    /// Presente se è a sua volta un servizio.
    offer: Option<Offer>,
}

impl Running {
    /// È il servizio di questo pacchetto.
    fn offers(&self, name: &str) -> bool {
        self.offer.is_some() && self.name == name
    }
}

/// Un servizio avviato, visto da qui.
enum Offer {
    /// Il canale con cui gli si presentano le applicazioni.
    Open(Channel),
    /// Nessuna lo usa più. Da allora ha poco tempo per finire.
    Closing(Instant),
}

/// Applicazione del sistema che può chiedere qualcosa al gestore.
#[derive(Clone, Copy)]
enum Asker {
    Settings,
    Monitor,
    Files,
    Security,
    Terminal,
    Intelligence,
    Assistant,
}

/// Servizio dell'intelligenza artificiale, uno per tutte le finestre che la usano.
struct Intelligence {
    child: Child,
    hub: Hub,
    /// Da cui chiede le misure. Assente se lo ha chiuso.
    requests: Option<Channel>,
}

impl Asker {
    /// Le impostazioni cambiano anche volume e scheda audio, ma non avviano né fermano le applicazioni. RustyMonitor può
    /// fermarle, ma non sa altro di loro.
    /// RustyFiles può soltanto aprire RustyDisks e un'immagine, RustySecurity sapere a quale rete si è collegati e
    /// se il firmware impone Secure Boot.
    /// La shell può chiedere alla scrivania di aprire un'applicazione, ma non RustyShot, che vedrebbe lo schermo senza che
    /// l'utente l'abbia scelto: uno script potrebbe usarlo di nascosto.
    /// L'intelligenza artificiale può soltanto misurare.
    /// NOVA Assistant può aprire ciò che l'utente può aprire da sé, e cercare tra i documenti senza vederne l'esito. Non
    /// ferma, non sceglie e non vede lo schermo: ciò che scrive il modello non deve poter cambiare nulla.
    fn can_ask(self, request: &Request<'_>) -> bool {
        match self {
            Self::Settings => matches!(
                request,
                Request::Evaluate(_)
                    | Request::Choose { .. }
                    | Request::GetNetwork
                    | Request::GetControls
                    | Request::SetVolume(_)
                    | Request::GetSoundDevice(_)
                    | Request::ChooseSoundDevice(..)
                    | Request::KeepRestored
            ),
            Self::Monitor => matches!(
                request,
                Request::GetRunning(_)
                    | Request::GetUsage(_)
                    | Request::GetMachineUsage
                    | Request::GetMemoryLevel
                    | Request::Stop(_)
            ),
            Self::Files => {
                matches!(request, Request::Launch(DISKS) | Request::ShowPicture(_))
            }
            Self::Security => matches!(
                request,
                Request::GetNetwork | Request::GetSecureBoot | Request::GetEncryption
            ),
            Self::Intelligence => matches!(
                request,
                Request::GetRunning(_)
                    | Request::GetUsage(_)
                    | Request::GetMachineUsage
                    | Request::GetMemoryLevel
            ),
            Self::Terminal => matches!(request, Request::Open(name) if *name != SHOT),
            Self::Assistant => match request {
                Request::Open(name) => *name != SHOT,
                request => matches!(
                    request,
                    Request::OpenSettings(_)
                        | Request::SearchDocuments(_)
                        | Request::TidyDocuments(..)
                ),
            },
        }
    }
}

/// Scrivania avviata.
struct Desktop {
    child: Child,
    started: Instant,
}

struct Manager {
    channels: Channels,
    /// Servizi della scrivania.
    relays: Vec<Relay>,
    /// Assente se la scrivania ha chiuso il canale, o non è in esecuzione.
    desktop: Option<Channel>,
    /// Copia dell'handle della scrivania, che ne permette solo la misura.
    desktop_usage: Option<Handle>,
    display: Option<Display>,
    /// Ingresso della scrivania.
    entrance: Option<Entrance>,
    /// Finestra con cui l'utente sta scegliendo un file per un'applicazione.
    chooser: Option<SystemChooser>,
    /// Quelli installati a parte.
    fonts: Fonts,
    /// In ordine di avvio.
    running: Vec<Running>,
    last_id: u32,
    /// Servizi che si stanno avviando, ognuno per quello che lo precede.
    starting: Vec<String>,
    /// Servizi che riparano un disco. Ognuno finisce da sé dopo la propria finestra.
    repairs: Vec<Child>,
    /// Presente finché una finestra lo usa.
    intelligence: Option<Intelligence>,
    pressure: Pressure,
    /// Da comunicare alla scrivania.
    ended: VecDeque<Ended>,
}

/// Avvia la scrivania, che usa anche i servizi in `services`, e ne esegue le richieste finché l'utente non esce.
/// Allora ferma le applicazioni e ne restituisce l'esito, con uno dei codici di [`nova_supervision::session`].
///
/// Se la scrivania si interrompe le applicazioni restano aperte e un'altra la sostituisce, che risponde alle sole
/// richieste nuove. Dopo troppe interruzioni ravvicinate la sessione finisce.
pub fn run(
    desktop: &Path,
    mut channels: Channels,
    services: Vec<(&'static str, Channel)>,
) -> io::Result<ExitStatus> {
    let display = channels.display.take().map(Display::new);
    if services.len() > MAX_SERVICES {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let services = services.into_iter();
    let mut manager = Manager {
        channels,
        relays: services
            .map(|(name, channel)| Relay::new(name, channel))
            .collect(),
        desktop: None,
        desktop_usage: None,
        display,
        entrance: None,
        chooser: None,
        fonts: Fonts::default(),
        running: Vec::new(),
        last_id: 0,
        starting: Vec::new(),
        repairs: Vec::new(),
        intelligence: None,
        pressure: Pressure::new(),
        ended: VecDeque::new(),
    };
    // Un ripristino finito quando le Impostazioni erano già chiuse.
    if let Err(error) = keep_restored() {
        eprintln!("Documenti ripristinati non spostati: {error}");
    }
    let mut failures = 0;
    loop {
        let mut current = manager.start(desktop)?;
        let status = loop {
            manager.wait(Some(&current.child), None)?;
            manager.pressure.update(manager.display.as_mut());
            manager.collect()?;
            manager.notify();
            if let Some(status) = current.child.try_wait()? {
                break status;
            }
            manager.answer();
            manager.answer_applications();
            manager.answer_entrances();
            for relay in &mut manager.relays {
                relay.forward();
            }
        };
        manager.desktop = None;
        for relay in &mut manager.relays {
            relay.close(DESKTOP);
        }
        manager.entrance = None;
        if current.started.elapsed() >= STABLE {
            failures = 0;
        }
        failures += 1;
        let code = status.code().and_then(|code| u32::try_from(code).ok());
        if code.is_some_and(is_deliberate) || failures > MAX_FAILURES {
            manager.stop_all();
            return Ok(status);
        }
        let delay = FIRST_DELAY * (1 << (failures - 1));
        eprintln!(
            "Scrivania interrotta ({status}): riparte tra {} ms",
            delay.as_millis()
        );
        manager.serve_applications(Instant::now() + delay)?;
    }
}

/// Ingresso per un programma, e la parte da consegnargli. Mancano entrambi se non ci sono schermi.
fn open_entrance(
    display: Option<&Display>,
    program: Program,
) -> (Option<Entrance>, Option<Channel>) {
    display.and_then(|_| Entrance::new(program)).unzip()
}

/// Ferma un'applicazione e i programmi che ha avviato, come i comandi di un terminale: senza di lei nessuno li vedrebbe più.
fn stop(child: &Child) -> io::Result<()> {
    let process = process::Process(ManuallyDrop::into_inner(handle(child)?));
    let result = process.stop_all();
    // Appartiene ancora a `child`.
    mem::forget(process);
    result.map_err(|error| io::Error::other(format!("{error:?}")))
}

/// Su NOVA OS l'identificativo di un processo è il numero del suo handle, che resta del processo.
fn handle(child: &Child) -> io::Result<ManuallyDrop<Handle>> {
    let handle = Handle::from_raw(child.id().into());
    handle
        .map(ManuallyDrop::new)
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

impl Manager {
    fn start(&mut self, desktop: &Path) -> io::Result<Desktop> {
        let [near, far] = Channel::pair().map_err(|_| io::ErrorKind::OutOfMemory)?;
        let program = Program {
            rights: ProgramRights {
                is_desktop: true,
                ..ProgramRights::default()
            },
            ..Program::new(DESKTOP_NAME)
        };
        let (entrance, channel) = open_entrance(self.display.as_ref(), program);
        let mut command = Command::new(desktop);
        command
            .folder(HOME, HOME, true)
            .folder("/programmi", "/programmi", false);
        // Con due versioni del sistema sta in un altro volume, e la cartella dei programmi non la comprende.
        let installed = nova_launcher::INSTALLED;
        if Path::new(installed).is_dir() {
            command.folder(installed, installed, false);
        }
        if channel.is_some() {
            command.max_memory(nova_launcher::DISPLAY_MEMORY);
        }
        if let Some(packages) = self
            .channels
            .packages
            .as_ref()
            .filter(|_| channel.is_some())
        {
            self.fonts.refresh(packages);
            self.fonts.give(&mut command);
        }
        let mut given = Vec::new();
        let relays = self.relays.iter_mut();
        for relay in relays.filter(|relay| !WITHOUT_DESKTOP.contains(&relay.name())) {
            let channel = relay
                .open(DESKTOP)
                .map_err(|_| io::ErrorKind::OutOfMemory)?;
            given.extend(channel);
        }
        given.push((SERVICE, far));
        given.extend(self.share_sounds(SystemSounds::share_service));
        given.extend(self.share_cards());
        given.extend(self.share_search());
        given.extend(channel.map(|channel| (nova_display_client::SERVICE, channel)));
        for (name, channel) in given {
            command.service(name, channel.0.raw());
            // Ora appartiene al comando.
            mem::forget(channel);
        }
        let child = command.spawn()?;
        self.desktop = Some(near);
        self.desktop_usage = handle(&child)?.duplicate(Rights::READ).ok();
        self.entrance = entrance;
        // Le applicazioni che ne restano le legge da sé.
        self.ended.clear();
        Ok(Desktop {
            child,
            started: Instant::now(),
        })
    }

    /// Mentre la scrivania non c'è, le applicazioni aperte possono ancora chiedere il servizio grafico.
    fn serve_applications(&mut self, end: Instant) -> io::Result<()> {
        loop {
            let rest = end.saturating_duration_since(Instant::now());
            if rest.is_zero() {
                return Ok(());
            }
            self.wait(None, Some(rest))?;
            self.pressure.update(self.display.as_mut());
            self.collect()?;
            self.ended.clear();
            self.answer_applications();
            self.answer_entrances();
            for relay in &mut self.relays {
                relay.forward();
            }
        }
    }

    /// Attende una richiesta, o la fine di un programma, al massimo per `limit`.
    fn wait(&self, desktop: Option<&Child>, limit: Option<Duration>) -> io::Result<()> {
        let mut children = Vec::new();
        if let Some(child) = desktop {
            children.push(handle(child)?);
        }
        for running in &self.running {
            children.push(handle(&running.child)?);
        }
        if let Some(chooser) = &self.chooser {
            children.push(handle(&chooser.child)?);
        }
        let mut handles: Vec<&Handle> = children.iter().map(|handle| &**handle).collect();
        handles.extend(self.desktop.iter().map(|channel| &channel.0));
        let displays = self.running.iter().map(|running| &running.display);
        let chooser = self.chooser.iter().map(|chooser| &chooser.entrance);
        let displays = displays.chain([&self.entrance]).chain(chooser).flatten();
        handles.extend(displays.map(Entrance::handle));
        let requests = self
            .running
            .iter()
            .filter_map(|running| running.requests.as_ref());
        handles.extend(requests.map(|(_, channel)| &channel.0));
        let intelligence = self.intelligence.as_ref();
        let requests = intelligence.and_then(|intelligence| intelligence.requests.as_ref());
        handles.extend(requests.map(|channel| &channel.0));
        handles.extend(self.relays.iter().flat_map(Relay::handles));
        handles.extend(self.pressure.handle());
        let closing = self.running.iter().filter_map(|running| {
            let Some(Offer::Closing(since)) = running.offer else {
                return None;
            };
            Some(SERVICE_END.saturating_sub(since.elapsed()))
        });
        let limit = [limit, self.pressure.alert_delay()]
            .into_iter()
            .flatten()
            .chain(closing)
            .min();
        let timeout = if self.ended.is_empty() { limit } else { RETRY };
        if handles.is_empty() {
            std::thread::sleep(timeout.unwrap_or_default());
            return Ok(());
        }
        match wait_with(&mut vec![0; handles.len()], &handles, timeout) {
            Ok(_) | Err(CallError::TimedOut) => Ok(()),
            Err(error) => Err(io::Error::other(format!("attesa fallita: {error:?}"))),
        }
    }

    /// Byte liberi per la sessione. Rifiuta un'altra applicazione se sono quasi finiti, anche dopo aver chiesto a quelle
    /// aperte di liberarne.
    fn check_memory(&mut self, manifest: &Manifest) -> Result<u64, Refusal> {
        let name = &manifest.name;
        let (needed, refusal) = if manifest.uses_engine {
            (ENGINE_MEMORY, Refusal::EngineMemory)
        } else {
            // Chi ne dichiara molta la usa quasi tutta per aprirsi: senza, si interromperebbe a metà.
            let own = manifest.memory.map_or(0, |memory| u64::from(memory) << 20);
            (own.max(FREE_MEMORY), Refusal::Memory)
        };
        let display = self.display.as_mut();
        let free = self.pressure.make_room(needed / PAGE, display);
        let free = free.map_err(|_| Refusal::Unavailable)? * PAGE;
        if free >= needed {
            return Ok(free);
        }
        eprintln!("{name} non avviata: liberi {free} byte, ne servono {needed}");
        Err(refusal)
    }

    /// Toglie le applicazioni finite, e chiude i servizi che usavano solo loro.
    fn collect(&mut self) -> io::Result<()> {
        if let Some(chooser) = &mut self.chooser
            && chooser.child.try_wait()?.is_some()
        {
            self.chooser = None;
            for relay in &mut self.relays {
                relay.close(CHOOSER);
            }
        }
        self.remove_ended()?;
        self.close_services();
        Ok(())
    }

    fn remove_ended(&mut self) -> io::Result<()> {
        let mut index = 0;
        while index < self.running.len() {
            let Some(status) = self.running[index].child.try_wait()? else {
                index += 1;
                continue;
            };
            let Running { id, is_stopped, .. } = self.running.remove(index);
            for relay in &mut self.relays {
                relay.close(id);
            }
            let outcome = match status.code() {
                Some(code) => Outcome::Exited(code),
                None if is_stopped => Outcome::Stopped,
                None => Outcome::Interrupted,
            };
            self.ended.push_back(Ended { id, outcome });
        }
        self.release_intelligence();
        Ok(())
    }

    /// Chiude il canale dei servizi che nessuna applicazione usa più: finiscono da soli. Ferma quelli che non lo fanno.
    fn close_services(&mut self) {
        for index in 0..self.running.len() {
            let name = &self.running[index].name;
            let is_used = self
                .running
                .iter()
                .any(|other| other.services.contains(name));
            let running = &mut self.running[index];
            match running.offer {
                Some(Offer::Open(_)) if !is_used => {
                    running.offer = Some(Offer::Closing(Instant::now()));
                }
                Some(Offer::Closing(since)) if since.elapsed() >= SERVICE_END => {
                    // Può essere già finito.
                    let _ = running.child.kill();
                }
                _ => {}
            }
        }
    }

    /// Avvia i servizi che un'applicazione richiede e che nessuna sta usando.
    fn start_services(&mut self, application: &Application) -> Result<(), Refusal> {
        for name in &application.services {
            // Due servizi che si richiedono a vicenda.
            if self.starting.contains(name) {
                return Err(Refusal::Application);
            }
            let old = self.running.iter_mut().find(|running| running.offers(name));
            if let Some(old) = old {
                let Some(Offer::Closing(since)) = old.offer else {
                    continue;
                };
                // Due insieme scriverebbero gli stessi file.
                finish(&mut old.child, since + SERVICE_END);
                self.remove_ended().map_err(|_| Refusal::Unavailable)?;
            }
            let service = open(name)?;
            self.starting.push(name.clone());
            let result = self.launch_open(service, None);
            self.starting.pop();
            result?;
        }
        Ok(())
    }

    /// Presenta un'applicazione ai servizi che richiede, già avviati, e glieli consegna.
    fn give_services(&self, command: &mut Command, application: &Application) -> io::Result<()> {
        for name in &application.services {
            let mut running = self.running.iter();
            let running = running.find(|running| running.offers(name));
            let Some(Offer::Open(door)) = running.and_then(|running| running.offer.as_ref()) else {
                return Err(io::ErrorKind::NotFound.into());
            };
            let failed = |error| io::Error::other(format!("servizio {name}: {error:?}"));
            let [near, far] = Channel::pair().map_err(failed)?;
            nova_app_service::introduce(door, &application.name, near).map_err(failed)?;
            // Ora appartiene al comando.
            let far = ManuallyDrop::new(far);
            command.service(&nova_app_service::service_name(name), far.0.raw());
        }
        Ok(())
    }

    /// Senza finestre che lo usano il servizio finisce, e il modello lascia la memoria.
    fn release_intelligence(&mut self) {
        if !self.running.iter().any(|running| running.uses_intelligence) {
            self.intelligence = None;
        }
    }

    fn notify(&mut self) {
        while let (Some(desktop), Some(ended)) = (&self.desktop, self.ended.front()) {
            match send(desktop, Ended::KIND, &ended.encode()) {
                Ok(()) => drop(self.ended.pop_front()),
                Err(CallError::TimedOut) => return,
                Err(_) => self.desktop = None,
            }
        }
        if self.pressure.take_alert()
            && let Some(desktop) = &self.desktop
        {
            let alert = MemoryAlert {
                heaviest: self.heaviest(),
            };
            // Se non legge i messaggi non mostrerebbe nemmeno l'avviso.
            let _ = send(desktop, MemoryAlert::KIND, &alert.encode());
        }
        if self.desktop.is_none() {
            self.ended.clear();
        }
    }

    /// Le applicazioni che usano più memoria.
    fn heaviest(&self) -> [u32; 2] {
        let mut all: Vec<_> = self
            .running
            .iter()
            .filter_map(|running| {
                let usage = process::usage(&*handle(&running.child).ok()?).ok()?;
                Some((usage.pages, running.id))
            })
            .collect();
        all.sort_unstable_by(|one, other| other.cmp(one));
        [0, 1].map(|index| all.get(index).map_or(0, |(_, id)| *id))
    }

    /// Apre il servizio grafico ai programmi che lo chiedono, e alle applicazioni la finestra per scegliere un file o dove salvarlo.
    fn answer_entrances(&mut self) {
        let Some(display) = &mut self.display else {
            return;
        };
        for running in &mut self.running {
            let has_documents = running.has_documents;
            let is_browser = running.is_browser;
            let mut open = |owner: &str, wish| {
                if wish == Wish::Password && !is_browser {
                    return Err(DisplayError::Unavailable);
                }
                if self.chooser.is_some() {
                    return Err(DisplayError::Full);
                }
                let (chooser, channel) = if wish == Wish::Password {
                    password_chooser::open(owner, &self.fonts)?
                } else {
                    let is_saving = wish == Wish::Place;
                    SystemChooser::open(
                        owner,
                        has_documents,
                        is_saving,
                        &mut self.relays,
                        &self.fonts,
                    )?
                };
                self.chooser = Some(chooser);
                Ok(channel)
            };
            let process = handle(&running.child).ok();
            let entrance = &mut running.display;
            entrance.take_if(|entrance| {
                !entrance.answer(display, process.as_deref(), |wish| {
                    open(entrance.name(), wish)
                })
            });
        }
        let chooser = self.chooser.as_mut().map(|chooser| &mut chooser.entrance);
        for entrance in [Some(&mut self.entrance), chooser].into_iter().flatten() {
            let refuse = |_| Err(DisplayError::Unavailable);
            entrance.take_if(|entrance| !entrance.answer(display, None, refuse));
        }
    }

    /// Vero se un servizio che ripara è ancora attivo.
    fn has_repairs(&mut self) -> bool {
        let repairs = &mut self.repairs;
        repairs.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
        !repairs.is_empty()
    }

    fn stop_all(&mut self) {
        if let Some(mut chooser) = self.chooser.take() {
            // Può essere già finita.
            let _ = stop(&chooser.child);
            let _ = chooser.child.wait();
        }
        for running in &mut self.running {
            // Può essere già finita.
            let _ = stop(&running.child);
            let _ = running.child.wait();
        }
        // I canali verso i servizi si sono chiusi con le finestre. Ciò che scrivono sul disco deve arrivare in fondo.
        let end = Instant::now() + REPAIR_END;
        while self.has_repairs() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Esegue al massimo una richiesta della scrivania.
    fn answer(&mut self) {
        if let Some(desktop) = self.desktop.take()
            && answer(&desktop, |request| self.execute(request))
        {
            self.desktop = Some(desktop);
        }
    }

    /// Esegue al massimo una richiesta di ogni applicazione che ne può fare.
    fn answer_applications(&mut self) {
        for index in 0..self.running.len() {
            let Some((asker, channel)) = self.running[index].requests.take() else {
                continue;
            };
            let is_open = answer(&channel, |request| self.execute_for(asker, request));
            self.running[index].requests = is_open.then_some((asker, channel));
        }
        let intelligence = self.intelligence.as_mut();
        let Some(channel) = intelligence.and_then(|intelligence| intelligence.requests.take())
        else {
            return;
        };
        let is_open = answer(&channel, |request| {
            self.execute_for(Asker::Intelligence, request)
        });
        if let Some(intelligence) = &mut self.intelligence {
            intelligence.requests = is_open.then_some(channel);
        }
    }

    fn execute(&mut self, request: Request<'_>) -> Result<Reply, Refusal> {
        if matches!(
            request,
            Request::Launch(_)
                | Request::ShowPicture(_)
                | Request::ShowDocument(_)
                | Request::SearchDocuments(_)
                | Request::TidyDocuments(..)
                | Request::GetNetwork
                | Request::GetControls
                | Request::SetVolume(_)
                | Request::GetSoundDevice(_)
                | Request::ChooseSoundDevice(..)
        ) {
            self.channels.renew();
        }
        match request {
            Request::Evaluate(name) => {
                let application = open(name)?;
                let evaluation = self.channels.permissions.evaluate(
                    application.identity(),
                    application.manifest.declared(),
                    TIMEOUT,
                );
                evaluation.map(Reply::Evaluation).map_err(permission_error)
            }
            Request::Choose {
                name,
                resource,
                is_allowed,
                is_permanent,
            } => {
                let application = open(name)?;
                if !application.manifest.declared().contains(resource) {
                    return Err(Refusal::Forbidden);
                }
                let request = Permission::Choose {
                    application: application.identity(),
                    resource,
                    is_allowed,
                    is_permanent,
                };
                let result = self.channels.permissions.perform(&request, TIMEOUT);
                result.map(|()| Reply::Done).map_err(permission_error)
            }
            Request::Launch(name) => self.launch(name, None).map(Reply::Started),
            Request::ShowPicture(path) => {
                let (picture, kind) = find_document(path).ok_or(Refusal::NotFound)?;
                if !kind.is_file() {
                    return Err(Refusal::NotFound);
                }
                self.launch(PHOTOS, Some(picture)).map(Reply::Started)
            }
            Request::Open(name) => self.ask_desktop(name, None),
            Request::OpenSettings(page) => self.open_page(SETTINGS, page).map(Reply::Started),
            Request::OpenTrash => {
                let page = FilesPage::Trash.to_string();
                self.open_page(FILES, &page).map(Reply::Started)
            }
            Request::ShowDocument(path) => {
                find_document(path).ok_or(Refusal::NotFound)?;
                let page = FilesPage::Document(path).to_string();
                self.open_page(FILES, &page).map(Reply::Started)
            }
            Request::SearchDocuments(text) => {
                let page = FilesPage::Search(text).to_string();
                self.open_page(FILES, &page).map(Reply::Started)
            }
            Request::TidyDocuments(order, folder) => {
                let page = FilesPage::Tidy(order, folder).to_string();
                self.open_page(FILES, &page).map(Reply::Started)
            }
            Request::GetRunning(index) => {
                let running = self.running.get(index as usize).ok_or(Refusal::NotFound)?;
                Ok(Reply::Running {
                    id: running.id,
                    name: running.name.clone(),
                })
            }
            Request::Stop(id) => {
                let mut running = self.running.iter_mut();
                let running = running.find(|running| running.id == id);
                let running = running.ok_or(Refusal::NotFound)?;
                stop(&running.child).map_err(|_| Refusal::Unavailable)?;
                running.is_stopped = true;
                Ok(Reply::Done)
            }
            Request::GetNetwork => {
                let network = self.channels.network.as_ref();
                let status = network.and_then(|network| network.status().ok());
                Ok(Reply::Network(status))
            }
            Request::GetMachineUsage => {
                let machine = self.channels.machine.as_ref();
                usage(machine.ok_or(Refusal::Unavailable)?)
            }
            Request::GetMemoryLevel => Ok(Reply::MemoryLevel(self.pressure.level())),
            Request::GetUsage(DESKTOP) => {
                usage(self.desktop_usage.as_ref().ok_or(Refusal::NotFound)?)
            }
            Request::GetUsage(id) => {
                let mut running = self.running.iter();
                let running = running.find(|running| running.id == id);
                let child = &running.ok_or(Refusal::NotFound)?.child;
                usage(&*handle(child).map_err(|_| Refusal::Unavailable)?)
            }
            Request::GetControls => Ok(Reply::Controls(controls::read(&self.channels))),
            Request::SetVolume(volume) => {
                controls::set_volume(&self.channels, volume)?;
                Ok(Reply::Controls(controls::read(&self.channels)))
            }
            Request::GetSoundDevice(index) => {
                let device = controls::sound_device(&self.channels, index);
                Ok(Reply::SoundDevice(device))
            }
            Request::GetEncryption => Ok(Reply::Encryption(self.channels.has_encrypted_data())),
            Request::GetSecureBoot => Ok(Reply::SecureBoot(self.channels.secure_boot())),
            Request::CanSuspend if self.channels.can_suspend() => Ok(Reply::Done),
            Request::CanSuspend => Err(Refusal::Unavailable),
            Request::Suspend => match self.channels.suspend() {
                Suspension::Accepted => Ok(Reply::Done),
                Suspension::ExternalDisk => Err(Refusal::ExternalDisk),
                Suspension::Unavailable => Err(Refusal::Unavailable),
            },
            Request::KeepRestored => match keep_restored() {
                Ok(()) => Ok(Reply::Done),
                Err(error) => {
                    eprintln!("Documenti ripristinati non spostati: {error}");
                    Err(Refusal::Unavailable)
                }
            },
            Request::ChooseSoundDevice(direction, number) => {
                controls::choose_sound_device(&self.channels, direction, number)?;
                Ok(Reply::Done)
            }
        }
    }

    /// Chiede alla scrivania di aprire qualcosa come se l'utente l'avesse scelto lì: con le stesse domande sui permessi, e
    /// davanti alle altre finestre.
    fn ask_desktop(&self, name: &str, page: Option<&str>) -> Result<Reply, Refusal> {
        open(name)?;
        let desktop = self.desktop.as_ref().ok_or(Refusal::Unavailable)?;
        let opening = Opening { name, page }.to_string();
        let sent = send(desktop, OPEN, opening.as_bytes());
        sent.map(|()| Reply::Done).map_err(|_| Refusal::Unavailable)
    }

    /// Le pagine le apre la scrivania anche per NOVA Assistant.
    fn execute_for(&mut self, asker: Asker, request: Request<'_>) -> Result<Reply, Refusal> {
        if !asker.can_ask(&request) {
            return Err(Refusal::Forbidden);
        }
        match (asker, request) {
            (Asker::Assistant, Request::OpenSettings(page)) => {
                self.ask_desktop(SETTINGS, Some(page))
            }
            (Asker::Assistant, Request::SearchDocuments(text)) => {
                let page = FilesPage::Search(text).to_string();
                self.ask_desktop(FILES, Some(&page))
            }
            (Asker::Assistant, Request::TidyDocuments(order, folder)) => {
                let page = FilesPage::Tidy(order, folder).to_string();
                self.ask_desktop(FILES, Some(&page))
            }
            (_, request) => self.execute(request),
        }
    }

    /// Apre su una pagina un'applicazione del sistema che ne ha più d'una. A quella già aperta lo comunica: se il nome è
    /// sbagliato lo ignora.
    fn open_page(&mut self, name: &str, page: &str) -> Result<u32, Refusal> {
        let open = |running: &&Running| running.is_single && running.name == name;
        let Some(running) = self.running.iter().find(open) else {
            return self.launch(name, Some(page.into()));
        };
        let (_, channel) = running.requests.as_ref().ok_or(Refusal::Unavailable)?;
        send(channel, SHOW_PAGE, page.as_bytes()).map_err(|_| Refusal::Unavailable)?;
        Ok(running.id)
    }

    /// `subject` è l'immagine da mostrare, o la pagina delle impostazioni o di RustyFiles: ha effetto solo per il programma che lo apre.
    fn launch(&mut self, name: &str, subject: Option<PathBuf>) -> Result<u32, Refusal> {
        let application = open(name)?;
        // Un servizio si avvia solo per chi lo richiede.
        if application.manifest.kind == Kind::Service {
            return Err(Refusal::Application);
        }
        self.launch_open(application, subject)
    }

    fn launch_open(
        &mut self,
        application: Application,
        subject: Option<PathBuf>,
    ) -> Result<u32, Refusal> {
        let name = &*application.name.clone();
        let is_service = application.manifest.kind == Kind::Service;
        let is_settings = application.is_system && name == SETTINGS;
        let is_files = application.is_system && name == FILES;
        let is_monitor = application.is_system && name == MONITOR;
        let is_shot = application.is_system && name == SHOT;
        let is_disks = application.is_system && name == DISKS;
        let is_security = application.is_system && name == SECURITY;
        let is_store = application.is_system && name == STORE;
        let is_vault = application.is_system && name == VAULT;
        let is_photos = application.is_system && name == PHOTOS;
        let is_terminal = application.is_system && name == TERMINAL;
        let is_assistant = application.is_system && name == ASSISTANT;
        // Una sola alla volta: due mostrerebbero le stesse scelte, o modificherebbero insieme gli stessi file.
        let is_single = is_settings
            || is_files
            || is_monitor
            || is_disks
            || is_security
            || is_store
            || is_vault
            || is_assistant
            || application.manifest.uses_engine;
        let same = |running: &&Running| is_single && running.is_single && running.name == name;
        if let Some(running) = self.running.iter().find(same) {
            return Ok(running.id);
        }
        self.start_services(&application)?;
        if self.running.len() >= MAX_RUNNING {
            return Err(Refusal::Limit);
        }
        let is_linux = application.manifest.platform == Platform::Linux;
        let uses_engine = application.manifest.uses_engine;
        let free = self.check_memory(&application.manifest)?;
        if (is_linux || uses_engine) && !nova_launcher::supports_linux() {
            return Err(Refusal::Compatibility);
        }
        let Channels {
            permissions,
            secrets,
            network,
            audio,
            sounds,
            ..
        } = &self.channels;
        let identity = application.identity();
        let evaluation = permissions.evaluate(identity, application.manifest.declared(), TIMEOUT);
        let allowed = evaluation.map_err(permission_error)?.allowed;
        let request = nova_secrets_client::Request::ShareApplication(identity);
        // Senza segreti o senza audio un'applicazione può comunque funzionare.
        let has_documents =
            allowed.contains(Resource::Documents) || allowed.contains(Resource::DocumentChanges);
        let secrets = secrets.share(&request, TIMEOUT).ok();
        let access = nova_launcher::audio_access(allowed);
        let audio = audio.as_ref().and_then(|audio| audio.share(access).ok());
        let id = self.last_id + 1;
        let mut program = Program {
            number: id,
            ..nova_launcher::display_access(&application, allowed)
        };
        // È l'utente ad aprirla per questo: solo la scrivania può avviare un'applicazione.
        program.rights.can_capture |= is_shot;
        let (display, channel) =
            open_entrance(self.display.as_ref().filter(|_| !is_service), program);
        let command = nova_launcher::command(
            &application,
            Path::new(HOME),
            allowed,
            secrets,
            network.as_ref(),
            audio.map(|(audio, _)| audio),
            sounds.as_ref(),
            channel,
        );
        let manifest = &application.manifest;
        // Una finestra di un programma per Linux usa i caratteri che porta con sé. Il terminale invece è di NOVA OS.
        let uses_fonts = manifest.uses_terminal || (manifest.has_window() && !is_linux);
        if let Some(packages) = self.channels.packages.as_ref().filter(|_| uses_fonts) {
            self.fonts.refresh(packages);
        }
        // Un programma per Linux, o la shell, non saprebbe usarla.
        let can_ask_model = allowed.contains(Resource::Intelligence)
            && !is_linux
            && !manifest.uses_terminal
            && !is_settings
            && !is_assistant;
        let mut requests = None;
        let mut offer = None;
        let command = command.and_then(|mut command| {
            self.give_services(&mut command, &application)?;
            if is_service {
                let [near, far] = Channel::pair().map_err(|_| io::ErrorKind::OutOfMemory)?;
                // Ora appartiene al comando.
                let far = ManuallyDrop::new(far);
                command.service(nova_app_service::SERVICE, far.0.raw());
                offer = Some(Offer::Open(near));
            }
            if can_ask_model {
                self.give_intelligence(&mut command, Client::Application);
            }
            if uses_fonts {
                self.fonts.give(&mut command);
            }
            if uses_engine {
                command.arg((free - SPARE_MEMORY.max(free / SPARE_PART)).to_string());
                // Le pagine mostrano l'ora dell'utente. Un cambio vale dalla prossima apertura.
                command.env("TZ", zone::name(&mut self.relays));
            }
            if is_settings {
                command.args(&subject);
                requests = Some((Asker::Settings, self.give_settings(&mut command, id)?));
            } else if is_monitor {
                requests = Some((Asker::Monitor, give_requests(&mut command)?));
                // I nomi per l'utente sono nei manifesti.
                for folder in [nova_launcher::SYSTEM, nova_launcher::INSTALLED] {
                    command.folder(folder, folder, false);
                }
            } else if is_files {
                command.args(&subject);
                self.give_files(&mut command, id)?;
                requests = Some((Asker::Files, give_requests(&mut command)?));
            } else if is_disks {
                self.give_disks(&mut command, id);
                self.give_repairs(&mut command);
            } else if is_security {
                self.give_security(&mut command, id);
                requests = Some((Asker::Security, give_requests(&mut command)?));
            } else if is_store {
                self.give_installation(&mut command, id);
            } else if is_shot {
                // Degli altri documenti non ha bisogno.
                let pictures = Path::new(DOCUMENTS).join(PICTURES);
                fs::create_dir_all(&pictures)?;
                command.folder("/immagini", pictures, true);
            } else if is_photos {
                give_pictures(&mut command, subject.as_deref())?;
            } else if is_terminal {
                requests = Some((Asker::Terminal, give_requests(&mut command)?));
            } else if is_assistant {
                requests = Some((Asker::Assistant, give_requests(&mut command)?));
                self.give_intelligence(&mut command, Client::Assistant);
                // I nomi per l'utente sono nei manifesti.
                for folder in [nova_launcher::SYSTEM, nova_launcher::INSTALLED] {
                    command.folder(folder, folder, false);
                }
            }
            Ok(command)
        });
        let child = command.and_then(|mut command| command.spawn());
        let child = child.map_err(|error| {
            eprintln!("{name} non avviata: {error}");
            for relay in &mut self.relays {
                relay.close(id);
            }
            self.release_intelligence();
            Refusal::Unavailable
        })?;
        self.last_id = id;
        self.running.push(Running {
            id,
            name: application.name,
            child,
            display,
            has_documents,
            is_browser: uses_engine && name == BROWSER,
            requests,
            is_single,
            uses_intelligence: is_settings || is_assistant || can_ask_model,
            is_stopped: false,
            services: application.services,
            offer,
        });
        Ok(id)
    }

    /// Canale dei suoni con i diritti scelti da `share`. Senza suoni i programmi funzionano lo stesso.
    fn share_sounds(
        &self,
        share: fn(&SystemSounds, Option<Duration>) -> Result<SystemSounds, SoundError>,
    ) -> Option<(&'static str, Channel)> {
        let sounds = share(self.channels.sounds.as_ref()?, TIMEOUT).ok()?;
        Some((nova_system_sounds_client::SERVICE, sounds.0))
    }

    /// Consegna i documenti, che l'utente può modificare, e i dischi esterni. Il resto della cartella personale, come i
    /// dati delle applicazioni, non si vede.
    fn give_files(&mut self, command: &mut Command, id: u32) -> io::Result<()> {
        fs::create_dir_all(DOCUMENTS)?;
        command.folder("/documenti", DOCUMENTS, true);
        if let Some((name, channel)) = self.share_sounds(SystemSounds::share_files) {
            // Ora appartiene al comando.
            command.service(name, ManuallyDrop::new(channel).0.raw());
        }
        self.give_disks(command, id);
        Ok(())
    }

    /// Consegna le applicazioni installate e l'identità. Per installare serve comunque la password di un
    /// amministratore. Senza, la finestra si apre e lo dice.
    fn give_installation(&mut self, command: &mut Command, id: u32) {
        self.give_relayed(command, id, IDENTITY);
        let packages = self.channels.packages.as_ref();
        if let Some(packages) = packages.and_then(|packages| packages.share(TIMEOUT).ok()) {
            // Ora appartiene al comando.
            let channel = ManuallyDrop::new(packages.0);
            command.service(nova_package_client::SERVICE, channel.0.raw());
        }
    }

    /// Consegna i dischi esterni, senza il diritto di ripararli. Un programma ne può fare a meno.
    fn give_disks(&mut self, command: &mut Command, id: u32) {
        self.give_relayed(command, id, nova_external_disks::SERVICE);
    }

    /// Consegna un servizio della sessione, se c'è.
    fn give_relayed(&mut self, command: &mut Command, id: u32, service: &str) {
        let mut relays = self.relays.iter_mut();
        let relay = relays.find(|relay| relay.name() == service);
        let opened = relay.map_or(Ok(None), |relay| relay.open(id));
        if let Ok(Some((name, channel))) = opened {
            // Ora appartiene al comando.
            command.service(name, ManuallyDrop::new(channel).0.raw());
        }
    }

    /// Consegna ciò da cui si leggono le protezioni, e il servizio delle identità, che apre il registro delle operazioni
    /// a chi scrive la password di un amministratore. Senza, la finestra si apre e lo dice.
    fn give_security(&mut self, command: &mut Command, id: u32) {
        self.give_relayed(command, id, IDENTITY);
        let firewall = self.channels.permissions.share_firewall(TIMEOUT).ok();
        let updates = self.channels.updates.as_ref();
        let updates = updates.and_then(|updates| updates.share(TIMEOUT).ok());
        for (name, channel) in [
            firewall.map(|firewall| (nova_permissions_client::SERVICE, firewall.0)),
            updates.map(|updates| (nova_update_client::SERVICE, updates.0)),
        ]
        .into_iter()
        .flatten()
        {
            // Ora appartiene al comando.
            command.service(name, ManuallyDrop::new(channel).0.raw());
        }
    }

    /// Avvia il servizio che ripara e ne consegna il canale. Senza, la finestra si apre e lo dice.
    fn give_repairs(&mut self, command: &mut Command) {
        self.has_repairs();
        let Some(disks) = &self.channels.repairs else {
            return;
        };
        let documents = Path::new(HOME).join("documenti");
        let started = fs::create_dir_all(&documents)
            .map_err(Into::into)
            .and_then(|()| nova_disk_repair::client::command(disks, &documents))
            .and_then(|(mut service, repairs)| Ok((service.spawn()?, repairs)));
        match started {
            Ok((child, repairs)) => {
                self.repairs.push(child);
                // Ora appartiene al comando.
                let channel = ManuallyDrop::new(repairs.0);
                command.service(nova_disk_repair::protocol::SERVICE, channel.0.raw());
            }
            Err(error) => eprintln!("Riparazione dei dischi non avviata: {error}"),
        }
    }

    /// Consegna un canale verso l'intelligenza artificiale, il cui servizio si avvia con la prima finestra. Senza, la
    /// finestra si apre e lo dice.
    fn give_intelligence(&mut self, command: &mut Command, client: Client) {
        match self.open_intelligence(client) {
            Ok(intelligence) => {
                // Ora appartiene al comando.
                let channel = ManuallyDrop::new(intelligence.0);
                command.service(nova_intelligence_protocol::SERVICE, channel.0.raw());
            }
            Err(error) => eprintln!("Intelligenza artificiale non avviata: {error}"),
        }
    }

    fn open_intelligence(&mut self, client: Client) -> io::Result<nova_intelligence::Intelligence> {
        // Se si è interrotto, se ne avvia un altro: le finestre già aperte lo diranno.
        self.intelligence
            .take_if(|intelligence| !matches!(intelligence.child.try_wait(), Ok(None)));
        if self.intelligence.is_none() {
            let data = Path::new(HOME).join("intelligenza");
            let started = nova_intelligence::start(&data, Path::new(DOCUMENTS))?;
            self.intelligence = Some(Intelligence {
                child: started.child,
                hub: started.hub,
                requests: Some(started.requests),
            });
        }
        let intelligence = self.intelligence.as_ref();
        let intelligence = intelligence.ok_or(io::ErrorKind::NotFound)?;
        intelligence.hub.open(client)
    }

    /// Le schede si possono autorizzare soltanto dalle impostazioni; la scrivania avvisa.
    fn share_cards(&self) -> Option<(&'static str, Channel)> {
        let cards = self.channels.cards.as_ref()?.share().ok()?;
        Some((nova_device_access_client::SERVICE, cards.0))
    }

    /// La ricerca delle nuove versioni si comanda dalle impostazioni; la scrivania chiede la prima volta e avvisa.
    fn share_search(&self) -> Option<(&'static str, Channel)> {
        let search = self.channels.search.as_ref()?.share().ok()?;
        Some((nova_update_search_control::SERVICE, search.0))
    }

    /// Consegna ciò che serve solo alle impostazioni, e restituisce il canale da cui arriveranno le loro richieste.
    fn give_settings(&mut self, command: &mut Command, id: u32) -> io::Result<Channel> {
        let no_memory = |_| io::Error::from(io::ErrorKind::OutOfMemory);
        let near = give_requests(command)?;
        // Per i profili di interazione salvati. Degli altri documenti non hanno bisogno.
        let profiles = Path::new(DOCUMENTS).join("Profili");
        // Con il disco pieno le impostazioni si devono aprire comunque.
        if fs::create_dir_all(&profiles).is_ok() {
            command.folder("/profili", profiles, true);
        }
        let mut given = Vec::new();
        let relays = self.relays.iter_mut();
        for relay in relays.filter(|relay| SETTINGS_SERVICES.contains(&relay.name())) {
            given.extend(relay.open(id).map_err(no_memory)?);
        }
        given.extend(self.share_sounds(SystemSounds::share_settings));
        // Senza, le impostazioni non mostrano il firewall.
        let firewall = self.channels.permissions.share_firewall(TIMEOUT).ok();
        given.extend(firewall.map(|firewall| (nova_permissions_client::SERVICE, firewall.0)));
        let clock = self.channels.clock.as_ref();
        let clock = clock.and_then(|clock| clock.share(TIMEOUT).ok());
        given.extend(clock.map(|clock| (nova_clock_client::SERVICE, clock.0)));
        let packages = self.channels.packages.as_ref();
        let packages = packages.and_then(|packages| packages.share(TIMEOUT).ok());
        given.extend(packages.map(|packages| (nova_package_client::SERVICE, packages.0)));
        // Presente solo se il disco può contenere due versioni.
        let updates = self.channels.updates.as_ref();
        let updates = updates.and_then(|updates| updates.share(TIMEOUT).ok());
        given.extend(updates.map(|updates| (nova_update_client::SERVICE, updates.0)));
        given.extend(self.share_cards());
        given.extend(self.share_search());
        self.give_intelligence(command, Client::Settings);
        for (name, channel) in given {
            command.service(name, channel.0.raw());
            // Ora appartiene al comando.
            mem::forget(channel);
        }
        // Nomi e permessi richiesti sono nei manifesti.
        for folder in [nova_launcher::SYSTEM, nova_launcher::INSTALLED] {
            command.folder(folder, folder, false);
        }
        Ok(near)
    }
}

/// Porta tra i documenti ciò che le copie di sicurezza hanno ripristinato per intero. Chi ripristina non può scrivere
/// tra i documenti.
fn keep_restored() -> io::Result<()> {
    let source = Path::new(HOME).join(RESTORED);
    let entries = match fs::read_dir(source) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| *name != PARTIAL) else {
            continue;
        };
        let target = Path::new(DOCUMENTS).join("Ripristinati");
        fs::create_dir_all(&target)?;
        fs::rename(entry.path(), free_name(&target, name)?)?;
    }
    Ok(())
}

/// Attende la fine di un servizio che non serve più, al massimo fino a `end`. Poi lo ferma.
fn finish(child: &mut Child, end: Instant) {
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() >= end {
            // Può essere già finito.
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Percorso e tipo di ciò che la scrivania o un'applicazione chiede di mostrare. Assente se non è un file o una cartella
/// dei documenti: il percorso arriva da un altro programma, e potrebbe indicare altro.
fn find_document(path: &str) -> Option<(PathBuf, FileType)> {
    let path = Path::new(path);
    let is_inside = path
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    if !is_inside {
        return None;
    }
    let document = Path::new(DOCUMENTS).join(path);
    let kind = fs::symlink_metadata(&document).ok()?.file_type();
    (kind.is_file() || kind.is_dir()).then_some((document, kind))
}

/// Consegna la cartella dell'immagine da mostrare, senza poterla cambiare: così si passa alle altre che contiene. Degli
/// altri documenti non ha bisogno. Senza un'immagine è la cartella di quelle dello schermo.
fn give_pictures(command: &mut Command, picture: Option<&Path>) -> io::Result<()> {
    let folder = match picture.and_then(Path::parent) {
        Some(folder) => folder.to_path_buf(),
        None => {
            let folder = Path::new(DOCUMENTS).join(PICTURES);
            fs::create_dir_all(&folder)?;
            folder
        }
    };
    if let Some(name) = picture.and_then(Path::file_name) {
        command.arg(name);
    }
    command.folder("/immagini", folder, false);
    Ok(())
}

/// Consegna un canale verso il gestore, e ne restituisce l'altra parte.
fn give_requests(command: &mut Command) -> io::Result<Channel> {
    let pair = Channel::pair();
    let [near, far] = pair.map_err(|_| io::Error::from(io::ErrorKind::OutOfMemory))?;
    // Ora appartiene al comando.
    command.service(SERVICE, ManuallyDrop::new(far).0.raw());
    Ok(near)
}

fn usage(handle: &Handle) -> Result<Reply, Refusal> {
    match process::usage(handle) {
        Ok(usage) => Ok(Reply::Usage(usage)),
        // È appena finita.
        Err(CallError::Closed) => Err(Refusal::NotFound),
        Err(_) => Err(Refusal::Unavailable),
    }
}

/// Un'applicazione del sistema, o una installata.
fn open(name: &str) -> Result<Application, Refusal> {
    Application::available(name).map_err(open_error)
}

/// Esegue al massimo una richiesta. Falso se il canale non serve più.
fn answer(channel: &Channel, execute: impl FnOnce(Request<'_>) -> Result<Reply, Refusal>) -> bool {
    let mut data = [0; MAX_LENGTH];
    let request = match channel.receive(&mut data, NOW) {
        Ok(received) if received.protocol == PROTOCOL => {
            Request::decode(received.kind, &data[..received.length])
        }
        Err(CallError::TimedOut) => return true,
        _ => return false,
    };
    let result = request.map_or(Err(Refusal::Request), execute);
    let reply = result.unwrap_or_else(Reply::Refused);
    let mut data = [0; MAX_LENGTH];
    // Ogni nome accettato rispetta i limiti.
    let (kind, length) = reply.encode(&mut data).unwrap_or_default();
    send(channel, kind, &data[..length]).is_ok()
}

fn send(channel: &Channel, kind: u32, data: &[u8]) -> Result<(), CallError> {
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data,
        ..Message::default()
    };
    channel.send(&mut message, NOW)
}

fn open_error(error: OpenError) -> Refusal {
    match error {
        OpenError::Name => Refusal::Request,
        OpenError::File(error) if error.kind() == io::ErrorKind::NotFound => Refusal::NotFound,
        OpenError::File(_) => Refusal::Unavailable,
        OpenError::Manifest(_) | OpenError::Mismatch | OpenError::Requirement | OpenError::Root => {
            Refusal::Application
        }
        OpenError::Signature => Refusal::Signature,
    }
}

fn permission_error(error: PermissionError) -> Refusal {
    match error {
        PermissionError::Refused(PermissionRefusal::Forbidden | PermissionRefusal::SessionOnly) => {
            Refusal::Forbidden
        }
        PermissionError::Refused(PermissionRefusal::Limit) => Refusal::Limit,
        _ => Refusal::Unavailable,
    }
}
