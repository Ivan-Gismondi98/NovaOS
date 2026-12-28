//! I motori veri.

use std::time::Duration;

#[cfg(target_os = "nova")]
use nova_engine_client::Engine;
#[cfg(target_os = "linux")]
use nova_engine_client::Local as Engine;
use nova_engine_client::{Broken, Command, Event, Size};

use crate::browser::Motor;

/// Avvia un motore isolato, contenuto nel pacchetto del browser. Vedere [`crate::Start`].
#[cfg(target_os = "nova")]
pub fn start(size: Size, largest: Size) -> std::io::Result<Box<dyn Motor>> {
    let place = nova_engine_client::Place {
        // In sola lettura.
        root: "/applicazione/motore".into(),
        // Nella cartella privata, svuotata a ogni avvio.
        temporary: "/dati/motore".into(),
        limit: nova_engine_client::LIMIT,
    };
    Ok(Box::new(Engine::start(&place, size, largest)?))
}

impl Motor for Engine {
    fn send(&mut self, command: Command) -> Result<(), Broken> {
        self.send(command)
    }

    fn next(&mut self) -> Result<Option<Event>, Broken> {
        self.next(Duration::ZERO)
    }

    fn take_image(&mut self, size: Size, target: &mut Vec<u8>) -> Result<(), Broken> {
        self.take_image(size, target)
    }

    #[cfg(target_os = "nova")]
    fn arrived(&self) -> &nova_rt::ipc::Handle {
        self.arrived()
    }
}
