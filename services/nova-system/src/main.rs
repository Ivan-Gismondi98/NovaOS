//! Programma iniziale: riceve dal kernel programmi e dispositivi e avvia il resto del sistema.
//!
//! È l'unico a possedere ogni risorsa, quindi fa il meno possibile: avvia i gestori, consegna a
//! ciascuno solo ciò che gli serve e, se uno si interrompe, fa ripartire tutto in ordine. Termina con
//! codice zero quando l'ultima sessione finisce da sola.

#![no_std]
#![no_main]

extern crate alloc;

macro_rules! log {
    ($($argument:tt)*) => {
        // Il registro serve a capire che cosa è successo: un errore non deve fermare il sistema.
        let _ = nova_rt::log_format(format_args!($($argument)*));
    };
}

mod audit;
mod cards;
mod devices;
mod diagnostics;
mod external;
mod homes;
mod lock;
mod login;
mod look;
mod programs;
mod services;
mod session;
mod signals;
mod slots;
mod volumes;

use alloc::string::String;
use alloc::vec::Vec;
use core::arch::naked_asm;
use core::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_device_access_client::{self as access, Failure};
use nova_identity_client::{Error, Identity, Reply, Request, Role, Ticket, User};
use nova_permissions_client::{Owner, Permissions, Reply as Allowed, Request as Question};
use nova_program::files::{self, Access, Folder};
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Event, Handle, wait};
use nova_rt::process;
use nova_rt::{CallError, Rights};
use nova_secrets_client::{Request as Secret, Secrets};
use nova_service_declaration::Device as Kind;
use nova_startup::{DEVICE_PAGES, Resources};
use nova_supervision::{Failures, session as session_codes, system};
use nova_system_sounds_client::Request as Sound;
use nova_volumes::Refusal;
use nova_vpn_client::Vpn;

use devices::Devices;
use external::{Change, External};
use lock::Lock;
use login::{Answer, Guard};
use look::Look;
use services::{Services, SoundAnswer};
use session::{Launch, Session};
use slots::{Disk, Slots};
use volumes::Volumes;

/// Byte di una pagina.
const PAGE: u64 = 4096;
/// Pagine che restano al programma iniziale. Circa 2300 servono a lui e alle copie dei programmi dei servizi, che tiene
/// per riavviarli. Le altre servono quando avvia un programma, che per un momento sta due volte in memoria: quello che
/// ha letto e la copia del kernel. Con il massimo bastano per 8 MiB ciascuna, con il minimo per circa 5: su un computer
/// con poca memoria le finestre non trovano comunque posto.
const MINIMUM_OWN_PAGES: u64 = 4900;
const MAXIMUM_OWN_PAGES: u64 = 6400;
/// Parte della memoria del computer da cui si calcolano: un trentaduesimo.
const OWN_SHARE: u64 = 32;
/// Pagine che i servizi devono lasciare alla sessione.
const SESSION_PAGES: u64 = 4000;
/// Thread della sessione e di tutte le applicazioni: la metà di quelli del kernel. Gli altri restano ai
/// servizi, qualunque cosa faccia l'utente.
const SESSION_THREADS: u32 = 128;
/// Pagine che la sessione lascia alla schermata di sblocco.
const GUARD_PAGES: u64 = 8000;
/// Parte della memoria della sessione che possono occupare: un quarto.
const GUARD_SHARE: u64 = 4;
const LOGIN_THREADS: u32 = 16;

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Motivo per cui il sistema non parte o si interrompe.
#[derive(Debug)]
enum Problem {
    Call(CallError),
    File(files::Error),
    /// Un componente è finito prima del previsto.
    Ended(
        #[expect(dead_code, reason = "compare nel registro")] &'static str,
        #[expect(dead_code, reason = "compare nel registro")] process::Outcome,
    ),
    /// Il gestore dei volumi ha rifiutato una richiesta.
    Refused(Refusal),
    /// Il servizio di identità ha rifiutato una richiesta o non risponde.
    Identity(nova_identity_client::Error),
    /// Il servizio dei permessi ha rifiutato una richiesta o non risponde.
    Permissions(nova_permissions_client::Error),
    /// Il servizio dei segreti ha rifiutato una richiesta o non risponde.
    Secrets(nova_secrets_client::Error),
    /// Come [`Self::Secrets`], per il servizio dei pacchetti.
    Packages(nova_package_client::Error),
    /// Come [`Self::Secrets`], per il servizio degli aggiornamenti.
    Updates(nova_update_client::Error),
    /// Come [`Self::Secrets`], per il servizio dell'orologio.
    Clock(nova_clock_client::Error),
    /// Il servizio di rete ha rifiutato una richiesta o non risponde.
    Network(#[expect(dead_code, reason = "compare nel registro")] nova_net_client::Error),
    /// Come [`Self::Network`], per il servizio audio.
    Audio(#[expect(dead_code, reason = "compare nel registro")] nova_audio_client::Error),
    /// Come [`Self::Network`], per la VPN.
    Vpn(#[expect(dead_code, reason = "compare nel registro")] nova_vpn_client::Error),
    /// Come [`Self::Network`], per il servizio grafico.
    Display(#[expect(dead_code, reason = "compare nel registro")] nova_display_client::Error),
    /// Come [`Self::Secrets`], per i suoni di sistema.
    Sounds(nova_system_sounds_client::Error),
    /// Come [`Self::Network`], per le preferenze.
    Preferences(nova_preferences_client::Error),
    /// Un componente non segue il protocollo.
    Reply,
    /// Manca un programma o un parametro di avvio.
    Missing(#[expect(dead_code, reason = "compare nel registro")] &'static str),
    /// Il driver del disco non è pronto o è stato abbandonato.
    NoDisk,
    DiskLost,
}

impl From<CallError> for Problem {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

impl From<nova_startup::Error> for Problem {
    fn from(error: nova_startup::Error) -> Self {
        match error {
            nova_startup::Error::Call(error) => Self::Call(error),
            nova_startup::Error::Ended(name, outcome) => Self::Ended(name, outcome),
            nova_startup::Error::Reply => Self::Reply,
            nova_startup::Error::Missing(name) => Self::Missing(name),
        }
    }
}

impl From<nova_identity_client::Error> for Problem {
    fn from(error: nova_identity_client::Error) -> Self {
        Self::Identity(error)
    }
}

impl From<nova_permissions_client::Error> for Problem {
    fn from(error: nova_permissions_client::Error) -> Self {
        Self::Permissions(error)
    }
}

impl From<nova_secrets_client::Error> for Problem {
    fn from(error: nova_secrets_client::Error) -> Self {
        Self::Secrets(error)
    }
}

impl From<nova_package_client::Error> for Problem {
    fn from(error: nova_package_client::Error) -> Self {
        Self::Packages(error)
    }
}

impl From<nova_update_client::Error> for Problem {
    fn from(error: nova_update_client::Error) -> Self {
        Self::Updates(error)
    }
}

impl From<nova_clock_client::Error> for Problem {
    fn from(error: nova_clock_client::Error) -> Self {
        Self::Clock(error)
    }
}

impl From<nova_preferences_client::Error> for Problem {
    fn from(error: nova_preferences_client::Error) -> Self {
        Self::Preferences(error)
    }
}

impl From<files::Error> for Problem {
    fn from(error: files::Error) -> Self {
        Self::File(error)
    }
}

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, channel: u64) -> ! {
    let Some(kernel) = Handle::from_raw(channel).map(Channel) else {
        panic!("canale iniziale assente");
    };
    let resources = match Resources::receive(kernel) {
        Ok(resources) => resources,
        Err(problem) => panic!("risorse non ricevute: {problem:?}"),
    };
    let mut failures = Failures::default();
    let mut action = STARTED;
    loop {
        let started = nova_rt::now();
        let mut is_trial = false;
        let problem = match run(&resources, action, &mut is_trial) {
            Ok(end) => {
                log!("Sistema chiuso");
                nova_rt::exit(match end {
                    End::Closed => 0,
                    End::Restart => system::RESTART_CODE,
                })
            }
            Err(problem) => problem,
        };
        if is_trial {
            // Una versione nuova deve riuscire subito. Al prossimo avvio si riprova o si torna a quella di
            // prima.
            log!("Versione in prova interrotta: {problem:?}");
            nova_rt::exit(system::RESTART_CODE)
        }
        action = "sistema-ripartito";
        let active = nova_rt::now().saturating_sub(started);
        let Some(delay) = failures.record(active) else {
            log!("Sistema abbandonato: {problem:?}");
            nova_rt::exit(1)
        };
        log!("Sistema interrotto: {problem:?}, riavvio tra {delay:?}");
        let _ = nova_rt::sleep(delay);
    }
}

/// Operazione da registrare al primo avvio.
const STARTED: &str = "sistema-avviato";

/// Che cosa fare dopo aver chiuso tutto.
enum End {
    Closed,
    Restart,
}

/// Avvia tutto e gestisce le sessioni, una alla volta. `action` è l'operazione da registrare.
/// All'uscita i componenti si chiudono nell'ordine inverso, così le modifiche ai file raggiungono il
/// disco. `is_trial` resta vero finché la versione del sistema non ha superato la prova.
fn run(resources: &Resources, action: &'static str, is_trial: &mut bool) -> Result<End, Problem> {
    let own = (resources.pages / OWN_SHARE).clamp(MINIMUM_OWN_PAGES, MAXIMUM_OWN_PAGES);
    let used = own + DEVICE_PAGES + volumes::PAGES;
    let pages = resources.pages.saturating_sub(used);
    let mut devices = Devices::start(resources)?;
    // Un controller USB può arrivare in seguito.
    let can_grow = devices.can_grow();
    let pages = if devices.usb_controllers() > 0 || can_grow {
        pages.saturating_sub(external::PAGES)
    } else {
        pages
    };
    // Con due versioni il volume dipende da quella avviata, indicata dalla partizione di avvio.
    let known = resources.volume.or(resources.boot);
    let disk = Disk::find(
        &mut devices,
        resources,
        known.ok_or(Problem::Missing("volume="))?,
    )?;
    let slots = match resources.boot {
        Some(boot) => Slots::find(&disk, boot)?,
        None => None,
    };
    let (system_volume, data_volume) = match &slots {
        Some(slots) => (slots.system().volume, slots.data()),
        None => {
            let volume = resources.volume.ok_or(Problem::Missing("volume="))?;
            (volume, volume)
        }
    };
    if let Some(slots) = &slots {
        let [major, minor, patch] = slots.system().version;
        *is_trial = slots.is_trial();
        let note = if *is_trial { ", in prova" } else { "" };
        log!("Versione del sistema: {major}.{minor}.{patch}{note}");
    }
    let volumes = Volumes::start(resources, disk.share_all()?, system_volume, data_volume)?;
    let limit = pages.saturating_sub(SESSION_PAGES);
    let clock = resources.machine.as_ref().map(|machine| {
        let rights = Rights::WRITE | Rights::TRANSFER | Rights::DUPLICATE;
        machine.duplicate(rights)
    });
    let base = Base {
        volumes,
        devices,
        disk,
        slots,
        clock: clock.transpose()?,
    };
    let mut services = Services::start(resources, &base, limit)?;
    services.audit.record(action, "sistema", Outcome::Success);
    let mut system = System {
        pages: pages.saturating_sub(services.pages),
        resources,
        external: External::new(can_grow),
        base,
        services,
        vpn_secrets: None,
        card_news: None,
    };
    if action != STARTED {
        system.services.signals.send(signals::FAILED);
    } else if !*is_trial {
        // Per una versione in prova si attende l'esito, che ha un proprio suono.
        // Come l'esito, un fallimento non ancora segnalato prende il posto del suono di avvio.
        let has_failed = diagnostics::take_update_failure(&system.base);
        let sound = if has_failed {
            signals::UPDATE_FAILED
        } else {
            signals::STARTED
        };
        system.services.signals.send(sound);
    }
    diagnostics::save(&system.base, &mut system.services, resources.pages * PAGE);
    log!("Sistema avviato");
    if *is_trial {
        system.check_health()?;
        if let Some(slots) = &mut system.base.slots {
            slots.confirm(&system.base.disk)?;
        }
        *is_trial = false;
        log!("Versione confermata");
        let audit = &mut system.services.audit;
        audit.record("versione-confermata", "sistema", Outcome::Success);
        system.services.signals.send(signals::UPDATED);
    }
    let end = loop {
        let (user, identity, has_login) = match system.log_in()? {
            Login::Entered(user, identity) => (user, identity, true),
            Login::Absent => {
                let (user, identity) = system.open(&Request::OpenGuest)?;
                (user, identity, false)
            }
            Login::Rejected => continue,
            Login::Finished => break End::Closed,
            Login::Restart => break End::Restart,
        };
        let outcome = system.run_session(&user, identity, has_login)?;
        match outcome {
            process::Outcome::Exited(session_codes::RESTART_CODE) => break End::Restart,
            process::Outcome::Exited(session_codes::SHUT_DOWN_CODE) => break End::Closed,
            _ if has_login => {}
            process::Outcome::Exited(session_codes::LOG_OUT_CODE) => break End::Closed,
            _ => return Err(Problem::Ended("sessione", outcome)),
        }
        // Con un programma di accesso una sessione interrotta riguarda solo il suo utente.
    };
    system.services.finish(&system.base)?;
    system.services.say_goodbye(&system.base)?;
    Ok(end)
}

enum Login {
    Entered(User, Identity),
    /// Il biglietto è falso, scaduto o già usato.
    Rejected,
    /// Il programma di accesso non è sul disco.
    Absent,
    /// È terminato senza aprire una sessione.
    Finished,
    /// Ha chiesto di riavviare il computer.
    Restart,
}

/// Componenti da cui i servizi ricevono le loro risorse. Si chiudono nell'ordine in cui compaiono qui.
struct Base {
    volumes: Volumes,
    devices: Devices,
    disk: Disk,
    /// Assente se sul disco non ci sono due versioni del sistema.
    slots: Option<Slots>,
    /// Permette di correggere la data. Assente se il kernel non lo ha consegnato.
    clock: Option<Handle>,
}

impl Base {
    /// Vero se un servizio può ricevere questa risorsa.
    fn has(&self, kind: Kind) -> bool {
        match kind {
            Kind::Versions => self.slots.is_some(),
            Kind::Clock => self.clock.is_some(),
            kind => self.devices.has(kind),
        }
    }

    /// Canali verso una risorsa, vedere [`Devices::connect_service`].
    fn connect_service(&self, kind: Kind, can_wait: bool) -> Result<Vec<Channel>, Problem> {
        match (kind, &self.slots, &self.clock) {
            (Kind::Versions, Some(slots), _) => Ok(slots.free_partitions(&self.disk)?.into()),
            // Non è un canale, ma si consegna allo stesso modo: per il kernel sono entrambi handle.
            (Kind::Clock, _, Some(clock)) => {
                let clock = clock.duplicate(Rights::WRITE | Rights::TRANSFER)?;
                Ok([Channel(clock)].into())
            }
            _ => self.devices.connect_service(kind, can_wait),
        }
    }
}

/// Componenti in esecuzione. Si chiudono nell'ordine in cui compaiono qui.
struct System<'a> {
    resources: &'a Resources,
    services: Services,
    external: External,
    base: Base,
    /// Pagine per il programma di un utente.
    pages: u64,
    /// Segreti consegnati al servizio della VPN, se la sessione lo ha raggiunto.
    vpn_secrets: Option<u32>,
    /// Avvisa la sessione che l'elenco delle schede è cambiato, se lo ha chiesto.
    card_news: Option<Event>,
}

/// Ciò che una sessione può chiedere mentre è aperta.
struct Desk {
    /// Ingressi al servizio grafico e alle preferenze.
    display: Option<Channel>,
    preferences: Option<Channel>,
    /// Ingresso al servizio della VPN, che senza richieste non occupa memoria.
    vpn: Option<Channel>,
    /// Schede in attesa. Un ospite non le vede, perché non può decidere.
    cards: Option<Channel>,
    user: User,
    look: Option<Look>,
    lock: Lock,
}

impl System<'_> {
    /// Esegue il programma che chiede nome e password.
    fn log_in(&mut self) -> Result<Login, Problem> {
        let Some(mut guard) = Guard::start(self, "", self.pages)? else {
            return Ok(Login::Absent);
        };
        let answer = loop {
            self.check()?;
            guard.update(self)?;
            if let Some((outcome, answer)) = guard.outcome()? {
                if outcome != process::Outcome::Exited(0) {
                    return Err(Problem::Ended("accesso", outcome));
                }
                break answer;
            }
            self.wait(guard.handles(), None)?;
        };
        let ticket = match answer {
            Answer::Ticket(ticket) => ticket,
            Answer::Restart => return Ok(Login::Restart),
            Answer::Nothing => return Ok(Login::Finished),
        };
        match self.open(&Request::Redeem(ticket)) {
            Ok((user, identity)) => Ok(Login::Entered(user, identity)),
            Err(Problem::Identity(Error::Refused(refusal))) => {
                log!("Accesso non valido: {refusal:?}");
                Ok(Login::Rejected)
            }
            Err(problem) => Err(problem),
        }
    }

    /// Prova ciò che serve per usare il computer: i servizi indispensabili rispondono e un utente può
    /// entrare.
    fn check_health(&mut self) -> Result<(), Problem> {
        let user = User {
            id: 0,
            role: Role::Guest,
            name: String::new(),
        };
        self.services
            .ask_identity(&self.base, &Request::ShareLogin)?;
        let (permissions, _) = self.open_permissions(&user)?;
        self.close_permissions(permissions)?;
        let (secrets, _) = self.open_secrets(&user)?;
        self.close_secrets(secrets)?;
        homes::open(&self.base.volumes, &user)?;
        homes::close(&self.base.volumes, &user)?;
        let mut programs = Folder::new(
            self.base.volumes.open(Access::READ, volumes::PROGRAMS)?,
            programs::TRANSFER,
        )?;
        programs::load(&mut programs, session::SESSION)?;
        Ok(())
    }

    /// Apre una sessione nel servizio di identità.
    fn open(&mut self, request: &Request<'_>) -> Result<(User, Identity), Problem> {
        match self.services.ask_identity(&self.base, request)? {
            (Reply::Session(user), Some(identity)) => Ok((user, identity)),
            _ => Err(Problem::Reply),
        }
    }

    /// Apre una sessione nel servizio dei permessi e ne restituisce il numero.
    fn open_permissions(&mut self, user: &User) -> Result<(u32, Permissions), Problem> {
        let question = Question::OpenSession(owner(user));
        match self.services.ask_permissions(&self.base, &question)? {
            (Allowed::Session(id), Some(permissions)) => Ok((id, permissions)),
            _ => Err(Problem::Reply),
        }
    }

    /// Dimentica le scelte che valevano per la sessione.
    fn close_permissions(&mut self, id: u32) -> Result<(), Problem> {
        let question = Question::CloseSession(id);
        match self.services.ask_permissions(&self.base, &question) {
            // Se il servizio è ripartito le ha già dimenticate.
            Ok(_) | Err(Problem::Permissions(nova_permissions_client::Error::Refused(_))) => Ok(()),
            Err(problem) => Err(problem),
        }
    }

    /// Come [`Self::open_permissions`], per il servizio dei segreti.
    fn open_secrets(&mut self, user: &User) -> Result<(u32, Secrets), Problem> {
        let request = Secret::OpenSession(owner(user));
        let session = self.services.ask_secrets(&self.base, &request)?;
        session.ok_or(Problem::Reply)
    }

    /// Azzera le chiavi dell'utente.
    fn close_secrets(&mut self, id: u32) -> Result<(), Problem> {
        let request = Secret::CloseSession(id);
        match self.services.ask_secrets(&self.base, &request) {
            // Se il servizio è ripartito non ne ha più.
            Ok(_) | Err(Problem::Secrets(nova_secrets_client::Error::Refused(_))) => Ok(()),
            Err(problem) => Err(problem),
        }
    }

    /// Pagine della schermata di sblocco.
    fn guard_pages(&self) -> u64 {
        GUARD_PAGES.min(self.pages / GUARD_SHARE)
    }

    /// `has_login` è vero se l'utente è entrato con la schermata di accesso, che può anche sbloccare lo schermo.
    fn run_session(
        &mut self,
        user: &User,
        identity: Identity,
        has_login: bool,
    ) -> Result<process::Outcome, Problem> {
        let (permissions_id, permissions) = self.open_permissions(user)?;
        let (secrets_id, secrets) = self.open_secrets(user)?;
        let packages = self.services.open_packages(&self.base)?;
        let updates = self.services.open_updates(&self.base)?;
        let clock = self.services.open_clock(&self.base)?;
        let network = self.services.open_network(&self.base)?;
        let audio = self.services.open_audio(&self.base)?;
        let has_display = self.services.has_display;
        self.check_external()?;
        let external = self.external.open()?;
        // La sessione non riceve direttamente il canale: dopo un'interruzione ne può chiedere un altro.
        let [display_door, display] = Channel::pair()?;
        let can_lock = has_login && has_display && user.role != Role::Guest;
        let lock = Lock::new(user, can_lock)?;
        // Prima che si apra una finestra.
        let look = Look::open(&mut self.services, &self.base, owner(user))?;
        let [preferences_door, preferences] = Channel::pair()?;
        let has_vpn = self.services.has_vpn && network.is_some() && user.role != Role::Guest;
        let [vpn_door, vpn] = Channel::pair()?;
        let [cards_near, cards] = Channel::pair()?;
        let has_cards = self.base.devices.can_grow() && user.role != Role::Guest;
        let sound = Sound::OpenSession(match user.role {
            Role::Guest => None,
            Role::Standard | Role::Administrator => Some(user.id),
        });
        let (sounds_id, sounds) = match self.services.ask_sounds(&self.base, &sound)? {
            SoundAnswer::Session(id, sounds) => (Some(id), Some(sounds)),
            _ => (None, None),
        };
        // Non è un canale, ma si consegna allo stesso modo: per il kernel sono entrambi handle.
        let machine = self.resources.machine.as_ref();
        let machine = machine.map(|machine| machine.duplicate(Rights::READ | Rights::TRANSFER));
        let machine = machine.transpose()?;
        let launch = Launch {
            name: session::SESSION,
            pages: self.pages - if can_lock { self.guard_pages() } else { 0 },
            threads: SESSION_THREADS,
            home: Some(homes::open(&self.base.volumes, user)?),
            services: [
                Some((nova_identity_protocol::SERVICE, identity.0)),
                Some((nova_permissions_client::SERVICE, permissions.0)),
                Some((nova_secrets_client::SERVICE, secrets.0)),
                packages.map(|packages| (nova_package_client::SERVICE, packages.0)),
                updates.map(|updates| (nova_update_client::SERVICE, updates.0)),
                clock.map(|clock| (nova_clock_client::SERVICE, clock.0)),
                network.map(|network| (nova_net_client::SERVICE, network.0)),
                audio.map(|audio| (nova_audio_client::SERVICE, audio.0)),
                has_display.then_some((nova_display_client::SERVICE, display)),
                sounds.map(|sounds| (nova_system_sounds_client::SERVICE, sounds.0)),
                look.is_some()
                    .then_some((nova_preferences_client::SERVICE, preferences)),
                external.map(|disks| (nova_external_disks::SERVICE, disks)),
                machine.map(|machine| (session_codes::MACHINE, Channel(machine))),
                has_vpn.then_some((nova_vpn_client::SERVICE, vpn)),
                has_cards.then_some((access::SERVICE, cards)),
            ],
        };
        let program = Session::start(&self.base.volumes, launch)?;
        let program = program.ok_or(Problem::Missing(session::SESSION))?;
        let desk = Desk {
            display: has_display.then_some(display_door),
            preferences: look.as_ref().map(|_| preferences_door),
            vpn: has_vpn.then_some(vpn_door),
            cards: has_cards.then_some(cards_near),
            user: user.clone(),
            look,
            lock,
        };
        let audit = &mut self.services.audit;
        audit.record("sessione-avviata", &user.name, Outcome::Success);
        self.services.signals.send(signals::LOGGED_IN);
        let outcome = self.attend(program, desk)?;
        let result = match outcome {
            process::Outcome::Exited(code) if session_codes::is_deliberate(code) => {
                Outcome::Success
            }
            _ => Outcome::Failure,
        };
        self.card_news = None;
        // Le chiavi e la rete non restano a chi entra dopo.
        if let Some(id) = self.vpn_secrets.take() {
            self.services.close_vpn(&self.base)?;
            self.close_secrets(id)?;
        }
        let audit = &mut self.services.audit;
        audit.record("sessione-terminata", &user.name, result);
        self.services.signals.send(signals::LOGGED_OUT);
        // Parte con le preferenze della sessione.
        self.services.check(&self.base)?;
        if let Some(id) = sounds_id {
            let close = Sound::CloseSession(id);
            self.services.ask_sounds(&self.base, &close)?;
        }
        self.close_secrets(secrets_id)?;
        self.close_permissions(permissions_id)?;
        homes::close(&self.base.volumes, user)?;
        Ok(outcome)
    }

    /// Risponde alla sessione, se ha chiesto un canale verso il servizio grafico. Falso se non può più farlo.
    fn answer_door(&mut self, door: &Channel) -> Result<bool, Problem> {
        let mut problem = None;
        let is_open = nova_display_client::answer_door(door, |wish| {
            // Senza una sessione non ci sono documenti da cui scegliere.
            if wish != nova_display_client::Wish::Display {
                return Err(nova_display_client::Error::Unavailable);
            }
            match self.services.open_display(&self.base) {
                Ok(Some(control)) => Ok(control.0),
                Ok(None) => Err(nova_display_client::Error::Unavailable),
                Err(error) => {
                    problem = Some(error);
                    Err(nova_display_client::Error::Unavailable)
                }
            }
        });
        problem.map_or(Ok(is_open), Err)
    }

    /// Come [`Self::answer_door`], per la VPN.
    fn answer_vpn_door(&mut self, door: &Channel, user: &User) -> Result<bool, Problem> {
        let mut problem = None;
        let is_open = nova_vpn_client::answer_door(door, || match self.open_vpn(user) {
            Ok(vpn) => vpn,
            Err(error) => {
                problem = Some(error);
                None
            }
        });
        problem.map_or(Ok(is_open), Err)
    }

    /// Canale verso il servizio della VPN, che riceve le configurazioni conservate dall'utente. La sessione non può
    /// leggerle.
    fn open_vpn(&mut self, user: &User) -> Result<Option<Vpn>, Problem> {
        if self.vpn_secrets.is_some()
            && let Some(vpn) = self.services.share_vpn(&self.base)?
        {
            return Ok(Some(vpn));
        }
        // È la prima richiesta, o il servizio è ripartito.
        if let Some(id) = self.vpn_secrets.take() {
            self.close_secrets(id)?;
        }
        let request = Secret::OpenService {
            user: user.id,
            name: nova_vpn_client::SERVICE,
        };
        let session = self.services.ask_secrets(&self.base, &request)?;
        let (id, secrets) = session.ok_or(Problem::Reply)?;
        self.vpn_secrets = Some(id);
        self.services.open_vpn(&self.base, &user.name, secrets)
    }

    /// Risponde alla sessione sulle schede in attesa. Falso se non può più farlo.
    fn answer_cards(
        &mut self,
        channel: &Channel,
        user: &User,
        is_locked: bool,
    ) -> Result<bool, Problem> {
        let mut problem = None;
        let is_open = access::answer(channel, |request| {
            match self.answer_card(request, user, is_locked) {
                Ok(answer) => answer,
                Err(error) => {
                    problem = Some(error);
                    (access::Reply::Refused(Failure::NotFound), None)
                }
            }
        });
        problem.map_or(Ok(is_open), Err)
    }

    fn answer_card(
        &mut self,
        request: access::Request,
        user: &User,
        is_locked: bool,
    ) -> Result<(access::Reply, Option<Handle>), Problem> {
        let result = match request {
            access::Request::Watch => {
                let event = Event::new()?;
                let copy = event.0.duplicate(Rights::WAIT | Rights::TRANSFER)?;
                self.card_news = Some(event);
                return Ok((access::Reply::Watching, Some(copy)));
            }
            access::Request::GetCard(index) => {
                let card = self.base.devices.cards.get(index);
                let reply = card.map_or(
                    access::Reply::Refused(Failure::NotFound),
                    access::Reply::Card,
                );
                return Ok((reply, None));
            }
            _ if is_locked => Err(Failure::Locked),
            access::Request::Allow { ticket, card } => self.allow_card(user, ticket, card)?,
            access::Request::Refuse(card) => {
                let result = self.base.devices.refuse(card);
                if result.is_ok() {
                    let audit = &mut self.services.audit;
                    audit.record("scheda-rifiutata", &user.name, Outcome::Success);
                }
                result
            }
        };
        if result.is_ok() {
            self.tell_cards();
        }
        let reply = result.map_or_else(access::Reply::Refused, |()| access::Reply::Done);
        Ok((reply, None))
    }

    /// Attiva una scheda, se il biglietto è di un amministratore.
    fn allow_card(
        &mut self,
        user: &User,
        ticket: [u8; 16],
        card: u32,
    ) -> Result<Result<(), Failure>, Problem> {
        let request = Request::RedeemDevice(Ticket(ticket));
        let administrator = match self.services.ask_identity(&self.base, &request) {
            Ok((Reply::User(administrator), _)) => Some(administrator),
            Err(Problem::Identity(Error::Refused(_))) => None,
            Ok(_) => return Err(Problem::Reply),
            Err(problem) => return Err(problem),
        };
        let result = match administrator {
            Some(_) => self.base.devices.allow(self.resources, card)?,
            None => Err(Failure::Denied),
        };
        let name =
            administrator.map_or_else(|| user.name.clone(), |administrator| administrator.name);
        let outcome = match result {
            Ok(()) => Outcome::Success,
            Err(Failure::Denied) => Outcome::Denied,
            Err(_) => Outcome::Failure,
        };
        let audit = &mut self.services.audit;
        audit.record("scheda-autorizzata", &name, outcome);
        Ok(result)
    }

    /// Avvisa la sessione che l'elenco delle schede è cambiato.
    fn tell_cards(&self) {
        if let Some(news) = &self.card_news {
            let _ = news.signal();
        }
    }

    /// Registra i dischi esterni collegati e tolti.
    fn check_external(&mut self) -> Result<(), Problem> {
        while let Some(change) = self.external.check(self.resources, &self.base.devices)? {
            let (action, sound) = match change {
                Change::Connected {
                    is_readable,
                    is_new,
                } => {
                    let sound = if is_readable {
                        signals::DISK_CONNECTED
                    } else {
                        signals::DISK_REJECTED
                    };
                    ("disco-esterno-collegato", is_new.then_some(sound))
                }
                Change::Removed => ("disco-esterno-tolto", Some(signals::DISK_REMOVED)),
            };
            if let Some(sound) = sound {
                self.services.signals.send(sound);
            }
            let audit = &mut self.services.audit;
            audit.record(action, "sistema", Outcome::Success);
        }
        Ok(())
    }

    /// Accoglie le schede collegate a computer acceso, che restano ferme, e consegna a chi li usa i dispositivi di quelle
    /// autorizzate, quando il loro driver è pronto.
    fn check_devices(&mut self) -> Result<(), Problem> {
        let has_new = self.base.devices.receive(self.resources);
        let (added, has_removed) = self.base.devices.check()?;
        for added in &added {
            self.services
                .renew(&self.base, Devices::kinds(&added.driver))?;
        }
        let has_lost = self.base.devices.cards.forget_removed(self.resources);
        let has_removed = has_removed || has_lost;
        if has_removed {
            self.resources.forget_removed();
        }
        if has_new || has_lost {
            self.tell_cards();
        }
        let audit = &mut self.services.audit;
        if has_new {
            audit.record("scheda-in-attesa", "sistema", Outcome::Success);
        }
        for _ in added.iter().filter(|added| added.is_new) {
            audit.record("dispositivo-collegato", "sistema", Outcome::Success);
        }
        if has_removed {
            audit.record("dispositivo-tolto", "sistema", Outcome::Success);
        }
        Ok(())
    }

    /// Controlla tutti i componenti.
    fn check(&mut self) -> Result<(), Problem> {
        // Prima dei servizi, a cui consegna operazioni da registrare e suoni.
        self.check_external()?;
        self.services.check(&self.base)?;
        self.check_devices()?;
        if self.base.devices.has_new_disks() {
            self.check_external()?;
        }
        self.base.volumes.check()
    }

    /// Attende un avviso dai componenti o da `others`, di cui restituisce la posizione.
    fn wait<'a>(
        &self,
        others: impl Iterator<Item = &'a Handle>,
        deadline: Option<Duration>,
    ) -> Result<Option<usize>, Problem> {
        let devices = self.resources.devices();
        let handles = self.base.devices.manager.handles().into_iter();
        let handles = handles.chain(self.base.volumes.manager.handles());
        let handles = handles.chain(self.services.handles());
        let handles = handles.chain(self.resources.news());
        let handles = handles.chain(self.base.devices.cards.handles(&devices));
        let mut handles: Vec<&Handle> = handles.chain(self.external.handles()).collect();
        let first = handles.len();
        // Durano più dei precedenti, che `extend` vorrebbe uguali.
        for other in others {
            handles.push(other);
        }
        let external = self.external.deadline(&self.base.devices);
        let deadline = deadline.into_iter().chain(external).min();
        let timeout = deadline.map(|deadline| deadline.saturating_sub(nova_rt::now()));
        match wait(&handles, timeout) {
            Ok(ready) => Ok(ready.checked_sub(first)),
            Err(CallError::TimedOut) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Attende la fine della sessione, controllando gli altri componenti. All'uscita gli schermi tornano bloccati e
    /// con l'aspetto iniziale.
    fn attend(
        &mut self,
        mut program: Session,
        mut desk: Desk,
    ) -> Result<process::Outcome, Problem> {
        let [mut has_changed, mut has_new_date, mut has_news] = [false; 3];
        loop {
            self.check()?;
            // Prima degli ingressi: un programma che ne usa uno perché un servizio è ripartito deve già trovare
            // l'aspetto giusto.
            if let Some(look) = &mut desk.look {
                look.update(&mut self.services, &self.base, has_changed, has_new_date)?;
            }
            desk.lock.update(self, has_news)?;
            [has_changed, has_new_date, has_news] = [false; 3];
            let links = self.services.look_links();
            if let Some(channel) = &desk.display
                && !self.answer_door(channel)?
            {
                desk.display = None;
            }
            if let (Some(channel), Some(look)) = (&desk.preferences, &desk.look)
                && !look.answer_door(&mut self.services, &self.base, channel)?
            {
                desk.preferences = None;
            }
            if let Some(channel) = &desk.vpn
                && !self.answer_vpn_door(channel, &desk.user)?
            {
                desk.vpn = None;
            }
            if let Some(channel) = &desk.cards
                && !self.answer_cards(channel, &desk.user, desk.lock.is_locked())?
            {
                desk.cards = None;
            }
            if self.services.look_links() != links {
                // È ripartito proprio per rispondere: non sa ancora se lo schermo è bloccato, e nasconde le finestre.
                continue;
            }
            program.log_output();
            if let Some(outcome) = program.outcome() {
                desk.lock.close(&mut self.services, &self.base)?;
                if let Some(look) = &mut desk.look {
                    look.close(&mut self.services, &self.base)?;
                }
                return Ok(outcome);
            }
            // Chi attende questi avvisi li consuma: vanno riconosciuti dalla posizione.
            let changes = desk.look.as_ref().and_then(Look::changes);
            let date = desk.look.as_ref().and_then(Look::date);
            let signals = [changes, date, desk.lock.news()];
            let doors = [&desk.display, &desk.preferences, &desk.vpn, &desk.cards]
                .into_iter()
                .flatten();
            let handles = signals.into_iter().flatten();
            let handles = handles.chain(doors.map(|door| &door.0));
            let handles = handles.chain(program.handles()).chain(desk.lock.handles());
            let handles = handles.chain(self.services.look_handles());
            let ready = self.wait(handles, desk.lock.deadline())?;
            let mut signals = signals.into_iter();
            let mut place = 0;
            [has_changed, has_new_date, has_news] = [(); 3].map(|()| {
                let is_present = signals.next().flatten().is_some();
                let is_ready = is_present && ready == Some(place);
                place += usize::from(is_present);
                is_ready
            });
        }
    }
}

/// Vero se manca soltanto lo schermo: il resto del sistema funziona comunque.
fn is_display_problem(problem: &Problem) -> bool {
    matches!(problem, Problem::Missing(_) | Problem::Display(_))
}

/// Per chi valgono permessi e segreti di una sessione.
fn owner(user: &User) -> Owner {
    match user.role {
        Role::Guest => Owner::Guest,
        Role::Standard | Role::Administrator => Owner::User(user.id),
    }
}
