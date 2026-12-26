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

mod child;
mod devices;
mod resources;
mod session;
mod volumes;

use core::arch::naked_asm;

use nova_program::files;
use nova_rt::CallError;
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::process::Outcome;
use nova_supervision::Failures;
use nova_volumes::Refusal;

use devices::Devices;
use resources::Resources;
use session::Session;
use volumes::Volumes;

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
        #[expect(dead_code, reason = "compare nel registro")] Outcome,
    ),
    /// Il gestore dei volumi ha rifiutato una richiesta.
    Refused(#[expect(dead_code, reason = "compare nel registro")] Refusal),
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
    loop {
        let started = nova_rt::now();
        let problem = match run(&resources) {
            Ok(()) => {
                log!("Sistema chiuso");
                nova_rt::exit(0)
            }
            Err(problem) => problem,
        };
        let active = nova_rt::now().saturating_sub(started);
        let Some(delay) = failures.record(active) else {
            log!("Sistema abbandonato: {problem:?}");
            nova_rt::exit(1)
        };
        log!("Sistema interrotto: {problem:?}, riavvio tra {delay:?}");
        let _ = nova_rt::sleep(delay);
    }
}

/// Avvia tutto e attende la fine della sessione. All'uscita i componenti si chiudono nell'ordine
/// inverso, così le modifiche ai file raggiungono il disco.
fn run(resources: &Resources) -> Result<(), Problem> {
    let devices = Devices::start(resources)?;
    let volumes = Volumes::start(resources, devices.connect_disk()?)?;
    let mut session = Session::start(resources, &volumes)?;
    log!("Sistema avviato");
    loop {
        let [device_process, device_channel] = devices.0.handles();
        let [volume_process, volume_channel] = volumes.0.handles();
        let mut handles = [device_process; 6];
        handles[1] = device_channel;
        handles[2] = volume_process;
        handles[3] = volume_channel;
        handles[4] = session.process();
        let mut count = 5;
        if let Some(output) = session.output() {
            handles[count] = output;
            count += 1;
        }
        wait(&handles[..count], None)?;

        session.log_output();
        devices.check()?;
        volumes.check()?;
        if let Some(outcome) = session.outcome() {
            return match outcome {
                Outcome::Exited(0) => Ok(()),
                other => Err(Problem::Ended("sessione", other)),
            };
        }
    }
}
