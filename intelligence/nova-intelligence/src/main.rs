//! Servizio dell'intelligenza artificiale locale, avviato quando si aprono le Impostazioni.
//!
//! Riceve i modelli installati, in sola lettura, e una cartella per le scelte dell'utente. Non ha rete né documenti.
//! Finisce quando la finestra chiude il canale, e con lui il modello.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    if program::run().is_none() {
        println!("Intelligenza artificiale interrotta");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

#[cfg(target_os = "nova")]
mod program {
    use std::os::nova::take_service;
    use std::time::{Duration, Instant};

    use nova_intelligence::{Assistant, Computer};
    use nova_intelligence_protocol::{Failure, MAX_LENGTH, PROTOCOL, Reply, Request, SERVICE};
    use nova_rt::CallError;
    use nova_rt::ipc::{Channel, Handle, Message};

    /// Ogni quanto si controlla se il modello può lasciare la memoria, senza richieste.
    const PAUSE: Option<Duration> = Some(Duration::from_secs(5));

    /// `None` se manca il canale.
    pub(crate) fn run() -> Option<()> {
        let window = take_service(SERVICE)
            .and_then(Handle::from_raw)
            .map(Channel)?;
        let mut assistant = Assistant::new(Computer, Instant::now());
        let mut data = [0; MAX_LENGTH];
        loop {
            let received = match window.receive(&mut data, PAUSE) {
                Ok(received) if received.protocol == PROTOCOL => received,
                Err(CallError::TimedOut) => {
                    assistant.work(Instant::now());
                    continue;
                }
                // Senza la finestra non c'è più nulla da fare.
                Ok(_) | Err(_) => return Some(()),
            };
            let request = Request::decode(received.kind, &data[..received.length]);
            let reply = match request {
                Some(request) => assistant.answer(request, Instant::now()),
                None => Reply::Failed(Failure::Request),
            };
            let (kind, data) = reply.encode();
            let mut message = Message {
                protocol: PROTOCOL,
                kind,
                data: &data,
                ..Message::default()
            };
            if window.send(&mut message, None).is_err() {
                return Some(());
            }
        }
    }
}
