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
mod child;
mod devices;
mod homes;
mod programs;
mod resources;
mod services;
mod session;
mod volumes;

use alloc::vec::Vec;
use core::arch::naked_asm;
use core::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_identity_client::{Error, Identity, Reply, Request, Role, Ticket, User};
use nova_permissions_client::{Owner, Permissions, Reply as Answer, Request as Question};
use nova_program::files;
use nova_rt::CallError;
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::process;
use nova_secrets_client::{Request as Secret, Secrets};
use nova_supervision::{Failures, system};
use nova_volumes::Refusal;

use devices::Devices;
use resources::Resources;
use services::Services;
use session::{Launch, Session};
use volumes::Volumes;

/// Pagine che restano al programma iniziale, che deve leggere i programmi prima di avviarli.
const OWN_PAGES: u64 = 3000;
/// Pagine che i servizi devono lasciare alla sessione.
const SESSION_PAGES: u64 = 4000;
/// Thread della sessione e di tutte le applicazioni: la metà di quelli del kernel. Gli altri restano ai
/// servizi, qualunque cosa faccia l'utente.
const SESSION_THREADS: u32 = 128;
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
    /// Il servizio di rete ha rifiutato una richiesta o non risponde.
    Network(#[expect(dead_code, reason = "compare nel registro")] nova_net_client::Error),
    /// Come [`Self::Network`], per il servizio audio.
    Audio(#[expect(dead_code, reason = "compare nel registro")] nova_audio_client::Error),
    /// Come [`Self::Network`], per il servizio grafico.
    Display(#[expect(dead_code, reason = "compare nel registro")] nova_display_client::Error),
    /// Come [`Self::Network`], per i suoni di sistema.
    Sounds(#[expect(dead_code, reason = "compare nel registro")] nova_system_sounds_client::Error),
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
    let resources = match Resources::receive(&kernel) {
        Ok(resources) => resources,
        Err(problem) => panic!("risorse non ricevute: {problem:?}"),
    };
    let mut failures = Failures::default();
    let mut action = "sistema-avviato";
    loop {
        let started = nova_rt::now();
        let problem = match run(&resources, action) {
            Ok(()) => {
                log!("Sistema chiuso");
                nova_rt::exit(0)
            }
            Err(problem) => problem,
        };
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

/// Avvia tutto e gestisce le sessioni, una alla volta. `action` è l'operazione da registrare.
/// All'uscita i componenti si chiudono nell'ordine inverso, così le modifiche ai file raggiungono il
/// disco.
fn run(resources: &Resources, action: &'static str) -> Result<(), Problem> {
    let used = OWN_PAGES + devices::PAGES + volumes::PAGES;
    let pages = resources.pages.saturating_sub(used);
    let devices = Devices::start(resources)?;
    let volumes = Volumes::start(resources, devices.connect_disk()?)?;
    let limit = pages.saturating_sub(SESSION_PAGES);
    let base = Base { volumes, devices };
    let mut services = Services::start(resources, &base, limit)?;
    services.audit.record(action, "sistema", Outcome::Success);
    let mut system = System {
        pages: pages.saturating_sub(services.pages),
        base,
        services,
    };
    log!("Sistema avviato");
    loop {
        let (user, identity, has_login) = match system.log_in()? {
            Login::Entered(user, identity) => (user, identity, true),
            Login::Absent => {
                let (user, identity) = system.open(&Request::OpenGuest)?;
                (user, identity, false)
            }
            Login::Rejected => continue,
            Login::Finished => break,
        };
        let outcome = system.run_session(&user, identity)?;
        if !has_login {
            if outcome != process::Outcome::Exited(0) {
                return Err(Problem::Ended("sessione", outcome));
            }
            break;
        }
        // Con un programma di accesso una sessione interrotta riguarda solo il suo utente.
    }
    system.services.finish(&system.base)
}

enum Login {
    Entered(User, Identity),
    /// Il biglietto è falso, scaduto o già usato.
    Rejected,
    /// Il programma di accesso non è sul disco.
    Absent,
    /// È terminato senza aprire una sessione.
    Finished,
}

/// Componenti da cui i servizi ricevono le loro risorse. Si chiudono nell'ordine in cui compaiono qui.
struct Base {
    volumes: Volumes,
    devices: Devices,
}

/// Componenti in esecuzione. Si chiudono nell'ordine in cui compaiono qui.
struct System {
    services: Services,
    base: Base,
    /// Pagine per il programma di un utente.
    pages: u64,
}

impl System {
    /// Esegue il programma che chiede nome e password.
    fn log_in(&mut self) -> Result<Login, Problem> {
        let (reply, channel) = self
            .services
            .ask_identity(&self.base, &Request::ShareLogin)?;
        let (Reply::Shared, Some(identity)) = (reply, channel) else {
            return Err(Problem::Reply);
        };
        let [near, far] = Channel::pair()?;
        let launch = Launch {
            name: session::LOGIN,
            pages: self.pages,
            threads: LOGIN_THREADS,
            home: None,
            services: [
                Some((nova_identity_protocol::SERVICE, identity.0)),
                Some((system::SERVICE, far)),
                None,
                None,
                None,
                None,
                None,
                None,
            ],
        };
        let Some(program) = Session::start(&self.base.volumes, launch)? else {
            return Ok(Login::Absent);
        };
        match self.attend(program)? {
            process::Outcome::Exited(0) => {}
            other => return Err(Problem::Ended("accesso", other)),
        }
        let mut ticket = [0; 16];
        let received = match near.receive(&mut ticket, Some(Duration::ZERO)) {
            Ok(received) => received,
            Err(CallError::Closed) => return Ok(Login::Finished),
            Err(error) => return Err(error.into()),
        };
        let expected = (system::PROTOCOL, system::OPEN_SESSION, ticket.len());
        if (received.protocol, received.kind, received.length) != expected {
            return Err(Problem::Reply);
        }
        match self.open(&Request::Redeem(Ticket(ticket))) {
            Ok((user, identity)) => Ok(Login::Entered(user, identity)),
            Err(Problem::Identity(Error::Refused(refusal))) => {
                log!("Accesso non valido: {refusal:?}");
                Ok(Login::Rejected)
            }
            Err(problem) => Err(problem),
        }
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
            (Answer::Session(id), Some(permissions)) => Ok((id, permissions)),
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

    fn run_session(
        &mut self,
        user: &User,
        identity: Identity,
    ) -> Result<process::Outcome, Problem> {
        let (permissions_id, permissions) = self.open_permissions(user)?;
        let (secrets_id, secrets) = self.open_secrets(user)?;
        let packages = self.services.open_packages(&self.base)?;
        let network = self.services.open_network(&self.base)?;
        let audio = self.services.open_audio(&self.base)?;
        let display = self.services.open_display(&self.base)?;
        let sounds = self.services.open_sounds(&self.base)?;
        let launch = Launch {
            name: session::SESSION,
            pages: self.pages,
            threads: SESSION_THREADS,
            home: Some(homes::open(&self.base.volumes, user)?),
            services: [
                Some((nova_identity_protocol::SERVICE, identity.0)),
                Some((nova_permissions_client::SERVICE, permissions.0)),
                Some((nova_secrets_client::SERVICE, secrets.0)),
                packages.map(|packages| (nova_package_client::SERVICE, packages.0)),
                network.map(|network| (nova_net_client::SERVICE, network.0)),
                audio.map(|audio| (nova_audio_client::SERVICE, audio.0)),
                display.map(|display| (nova_display_client::SERVICE, display.0)),
                sounds.map(|sounds| (nova_system_sounds_client::SERVICE, sounds.0)),
            ],
        };
        let program = Session::start(&self.base.volumes, launch)?;
        let program = program.ok_or(Problem::Missing(session::SESSION))?;
        let audit = &mut self.services.audit;
        audit.record("sessione-avviata", &user.name, Outcome::Success);
        let outcome = self.attend(program)?;
        let result = services::result(Some(outcome));
        let audit = &mut self.services.audit;
        audit.record("sessione-terminata", &user.name, result);
        self.close_secrets(secrets_id)?;
        self.close_permissions(permissions_id)?;
        homes::close(&self.base.volumes, user)?;
        Ok(outcome)
    }

    /// Attende la fine di un programma, controllando gli altri componenti.
    fn attend(&mut self, mut program: Session) -> Result<process::Outcome, Problem> {
        loop {
            self.services.check(&self.base)?;
            self.base.devices.check()?;
            self.base.volumes.check()?;
            program.log_output();
            if let Some(outcome) = program.outcome() {
                return Ok(outcome);
            }
            let handles = self.base.devices.manager.handles().into_iter();
            let handles = handles.chain(self.base.volumes.0.handles());
            let handles = handles.chain(self.services.handles());
            wait(&handles.chain(program.handles()).collect::<Vec<_>>(), None)?;
        }
    }
}

/// Per chi valgono permessi e segreti di una sessione.
fn owner(user: &User) -> Owner {
    match user.role {
        Role::Guest => Owner::Guest,
        Role::Standard | Role::Administrator => Owner::User(user.id),
    }
}
