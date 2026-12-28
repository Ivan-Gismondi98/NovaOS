//! Programma che ripara un disco esterno, avviato quando l'utente apre la finestra di riparazione.
//!
//! Riceve i dischi esterni, con il diritto di ripararli, e una cartella per rapporti e file recuperati. Non vede altri
//! documenti. Finisce quando la finestra chiude il canale.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    if program::run().is_none() {
        println!("Riparazione dei dischi interrotta");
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

    use nova_disk_repair::Service;
    use nova_disk_repair::disks::System;
    use nova_disk_repair::protocol::{Failure, MAX_LENGTH, PROTOCOL, Reply, Request, SERVICE};
    use nova_external_disks::ExternalDisks;
    use nova_rt::ipc::{Channel, Handle, Message};

    fn service(name: &str) -> Option<Channel> {
        take_service(name).and_then(Handle::from_raw).map(Channel)
    }

    /// `None` se manca qualcosa, o se il lavoro si è interrotto.
    pub(crate) fn run() -> Option<()> {
        let disks = service(nova_external_disks::SERVICE).map(ExternalDisks)?;
        let window = service(SERVICE)?;
        let service = Service::new(System::new(disks)).ok()?;
        let mut data = [0; MAX_LENGTH];
        // Senza la finestra non c'è più nulla da fare.
        while let Ok(received) = window.receive(&mut data, None) {
            if received.protocol != PROTOCOL {
                break;
            }
            let request = Request::decode(received.kind, &data[..received.length]);
            let reply = match request {
                Some(request) => service.answer(&request)?,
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
                break;
            }
        }
        Some(())
    }
}
