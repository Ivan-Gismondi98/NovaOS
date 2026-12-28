//! I motori veri, ciascuno con la propria rete.

use std::io;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

#[cfg(target_os = "nova")]
use nova_browser_network::Internet;
use nova_browser_network::{Report, Stopper, System, start as start_network};
#[cfg(target_os = "nova")]
use nova_engine_client::Engine;
#[cfg(target_os = "linux")]
use nova_engine_client::Local as Engine;
use nova_engine_client::{Broken, Command, Event, Replies, Request, Size};

use crate::browser::Motor;

/// Un motore, e le connessioni che il browser apre per lui.
struct Connected {
    engine: Engine,
    stopper: Stopper,
    reports: Receiver<Report>,
}

type Handler = Box<dyn FnMut(u32, Request) + Send>;

fn connect<S: System>(
    system: S,
    authorities: &[&[u8]],
    begin: impl FnOnce(&mut dyn FnMut(Replies) -> io::Result<Handler>) -> io::Result<Engine>,
) -> io::Result<Box<dyn Motor>> {
    let (sender, reports) = channel();
    let mut system = Some((system, sender));
    let mut stopper = None;
    let engine = begin(&mut |replies| {
        let (system, sender) = system.take().ok_or(io::ErrorKind::InvalidInput)?;
        let report = move |report| {
            // La finestra può aver già lasciato questo motore.
            let _ = sender.send(report);
        };
        let (handler, own) = start_network(system, authorities, replies, report)?;
        stopper = Some(own);
        Ok(Box::new(handler))
    })?;
    Ok(Box::new(Connected {
        engine,
        stopper: stopper.ok_or(io::ErrorKind::InvalidInput)?,
        reports,
    }))
}

/// Avvia un motore isolato, contenuto nel pacchetto del browser. Vedere [`crate::Start`]. `network` manca se l'utente non
/// ha dato il permesso. `memory` sono i byte che il motore può usare, al massimo.
///
/// # Errors
///
/// Il motore non si avvia, o manca la memoria.
#[cfg(target_os = "nova")]
pub fn start(
    network: Option<&nova_net_client::Network>,
    memory: u64,
    size: Size,
    largest: Size,
) -> io::Result<Box<dyn Motor>> {
    /// Presente solo nei pacchetti preparati per le prove: vedere `docs/browser/nova-browser.md`.
    const AUTHORITY: &str = "/applicazione/autorita-di-prova.der";

    let place = nova_engine_client::Place {
        // In sola lettura.
        root: "/applicazione/motore".into(),
        // Nella cartella privata, svuotata a ogni avvio.
        temporary: "/dati/motore".into(),
        memory,
        limit: nova_engine_client::LIMIT,
    };
    let authority = std::fs::read(AUTHORITY).ok();
    let authorities: Vec<&[u8]> = authority.as_deref().into_iter().collect();
    connect(Internet::new(network)?, &authorities, |connect| {
        Engine::start(&place, size, largest, connect)
    })
}

/// Avvia un motore come normale programma di Linux, con questa rete: solo per le prove.
///
/// # Errors
///
/// Il motore non si avvia.
#[cfg(target_os = "linux")]
pub fn start_local<S: System>(
    program: &std::path::Path,
    size: Size,
    system: S,
    authorities: &[&[u8]],
) -> io::Result<Box<dyn Motor>> {
    connect(system, authorities, |connect| {
        Engine::start(program, size, connect)
    })
}

impl Motor for Connected {
    fn send(&mut self, command: Command) -> Result<(), Broken> {
        self.engine.send(command)
    }

    fn next(&mut self) -> Result<Option<Event>, Broken> {
        self.engine.next(Duration::ZERO)
    }

    fn take_image(&mut self, size: Size, target: &mut Vec<u8>) -> Result<(), Broken> {
        self.engine.take_image(size, target)
    }

    fn report(&mut self) -> Option<Report> {
        self.reports.try_recv().ok()
    }

    fn stop(&mut self) {
        self.stopper.stop();
    }

    #[cfg(target_os = "nova")]
    fn arrived(&self) -> &nova_rt::ipc::Handle {
        self.engine.arrived()
    }
}
