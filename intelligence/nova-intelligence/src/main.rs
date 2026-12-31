//! Servizio dell'intelligenza artificiale locale, avviato quando si apre la prima finestra che la usa.
//!
//! Riceve i modelli installati e i documenti, in sola lettura, una cartella per le scelte dell'utente e un canale con
//! cui misura il computer. Non ha rete. Ciò che riguarda l'utente lo legge solo con il suo permesso.
//! Le finestre lo condividono, così una revoca vale ovunque. Finisce quando si chiude l'ultima, e con lui il modello.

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

    use nova_intelligence::{Assistant, Computer, Window};
    use nova_intelligence_protocol::{
        CONNECT, Client, Failure, MAX_LENGTH, PROTOCOL, Reply, Request, SERVICE,
    };
    use nova_rt::CallError;
    use nova_rt::ipc::{Channel, Handle, Message, wait_with};

    /// Ogni quanto si controlla se il modello può lasciare la memoria, senza richieste.
    const PAUSE: Option<Duration> = Some(Duration::from_secs(5));
    const NOW: Option<Duration> = Some(Duration::ZERO);

    /// `None` se manca il canale.
    pub(crate) fn run() -> Option<()> {
        let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
        let manager = service(SERVICE)?;
        let computer = Computer::new(service(nova_app_client::SERVICE));
        let mut assistant = Assistant::new(computer, Instant::now());
        let mut windows: Vec<(Window, Channel)> = Vec::new();
        let mut last = 0;
        loop {
            let handles: Vec<_> = [&manager.0]
                .into_iter()
                .chain(windows.iter().map(|(_, channel)| &channel.0))
                .collect();
            match wait_with(&mut vec![0; handles.len()], &handles, PAUSE) {
                Ok(_) | Err(CallError::TimedOut) => {}
                Err(_) => return None,
            }
            assistant.work(Instant::now());
            match connect(&manager) {
                // Il gestore non ha più finestre da servire.
                Err(()) => return Some(()),
                Ok(Some((client, channel))) => {
                    last += 1;
                    let number = last;
                    windows.push((Window { number, client }, channel));
                }
                Ok(None) => {}
            }
            windows.retain(|(window, channel)| {
                let is_open = answer(&mut assistant, *window, channel);
                if !is_open {
                    assistant.leave(window.number);
                }
                is_open
            });
        }
    }

    /// La finestra che il gestore consegna, se c'è.
    fn connect(manager: &Channel) -> Result<Option<(Client, Channel)>, ()> {
        let mut data = [0; 1];
        let received = match manager.receive(&mut data, NOW) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return Ok(None),
            Err(_) => return Err(()),
        };
        if (received.protocol, received.kind, received.length) != (PROTOCOL, CONNECT, 1) {
            return Err(());
        }
        let channel = received.handles.into_iter().flatten().next().ok_or(())?;
        let client = Client::from_byte(data[0]).ok_or(())?;
        Ok(Some((client, Channel(channel))))
    }

    /// Esegue al massimo una richiesta. Falso se la finestra non c'è più.
    fn answer(assistant: &mut Assistant<Computer>, window: Window, channel: &Channel) -> bool {
        let mut data = [0; MAX_LENGTH];
        let received = match channel.receive(&mut data, NOW) {
            Ok(received) if received.protocol == PROTOCOL => received,
            Err(CallError::TimedOut) => return true,
            Ok(_) | Err(_) => return false,
        };
        let request = Request::decode(received.kind, &data[..received.length]);
        let reply = match request {
            Some(request) => assistant.answer(window, request, Instant::now()),
            None => Reply::Failed(Failure::Request),
        };
        let (kind, data) = reply.encode();
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data,
            ..Message::default()
        };
        // Chi non legge le risposte non deve fermare le altre finestre.
        channel.send(&mut message, NOW).is_ok()
    }
}
