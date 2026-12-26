//! Programma iniziale: riceve dal kernel programmi e dispositivi e avvia il resto del sistema.
//!
//! È l'unico a possedere ogni risorsa, quindi fa il meno possibile: avvia i gestori, consegna a
//! ciascuno solo ciò che gli serve e, se uno si interrompe, fa ripartire tutto in ordine. Termina con
//! codice zero quando la sessione finisce da sola.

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
mod programs;
mod resources;
mod services;
mod session;
mod volumes;

use alloc::vec::Vec;
use core::arch::naked_asm;

use nova_audit_log::Result as Outcome;
use nova_program::files;
use nova_rt::CallError;
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::process;
use nova_supervision::Failures;
use nova_volumes::Refusal;

use devices::Devices;
use resources::Resources;
use services::Services;
use session::Session;
use volumes::Volumes;

/// Pagine che restano al programma iniziale, che deve leggere i programmi prima di avviarli.
const OWN_PAGES: u64 = 3000;
/// Pagine che i servizi devono lasciare alla sessione.
const SESSION_PAGES: u64 = 4000;

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Motivo per cui il sistema non parte o si interrompe.
#[derive(Debug)]
enum Problem {
    Call(#[expect(dead_code, reason = "compare nel registro")] CallError),
    File(#[expect(dead_code, reason = "compare nel registro")] files::Error),
    /// Un componente è finito prima del previsto.
    Ended(
        #[expect(dead_code, reason = "compare nel registro")] &'static str,
        #[expect(dead_code, reason = "compare nel registro")] process::Outcome,
    ),
    /// Il gestore dei volumi ha rifiutato una richiesta.
    Refused(Refusal),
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

/// Avvia tutto e attende la fine della sessione. `action` è l'operazione da registrare. All'uscita i
/// componenti si chiudono nell'ordine inverso, così le modifiche ai file raggiungono il disco.
fn run(resources: &Resources, action: &'static str) -> Result<(), Problem> {
    let used = OWN_PAGES + devices::PAGES + volumes::PAGES;
    let pages = resources.pages.saturating_sub(used);
    let devices = Devices::start(resources)?;
    let volumes = Volumes::start(resources, devices.connect_disk()?)?;
    let limit = pages.saturating_sub(SESSION_PAGES);
    let mut services = Services::start(resources, &volumes, limit)?;
    services.audit.record(action, "sistema", Outcome::Success);
    let mut session = Session::start(&volumes, pages.saturating_sub(services.pages))?;
    let audit = &mut services.audit;
    audit.record("sessione-avviata", session::NAME, Outcome::Success);
    services.check(&volumes)?;
    log!("Sistema avviato");
    loop {
        let handles = devices.0.handles().into_iter().chain(volumes.0.handles());
        let handles = handles.chain(services.handles()).chain(session.handles());
        wait(&handles.collect::<Vec<_>>(), None)?;

        session.log_output();
        devices.check()?;
        volumes.check()?;
        services.check(&volumes)?;
        if let Some(outcome) = session.outcome() {
            let result = services::result(Some(outcome));
            let audit = &mut services.audit;
            audit.record("sessione-terminata", session::NAME, result);
            services.finish(&volumes)?;
            return match outcome {
                process::Outcome::Exited(0) => Ok(()),
                other => Err(Problem::Ended("sessione", other)),
            };
        }
    }
}
