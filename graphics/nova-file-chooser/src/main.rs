//! Finestra per scegliere un file: `/programmi/scelta-file`, avviata dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;

    use nova_display_client::Door;
    use nova_file_choice::Asker;
    use nova_file_chooser::{Chooser, Client};
    use nova_rt::ipc::{Channel, Handle};
    use rusty_files::System;

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    // Il nome lo stabilisce il gestore: l'applicazione non può presentarsi come un'altra.
    let owner = std::env::args().nth(1).ok_or("nessuna applicazione")?;
    let asker = service(nova_file_choice::SERVICE).ok_or("nessuna richiesta")?;
    let Some((asker, request)) = Asker::new(asker) else {
        // L'applicazione è già finita, o non segue il protocollo.
        return Ok(());
    };
    // Lo dice il gestore: senza permesso l'applicazione non deve sapere che cosa c'è nei documenti.
    let has_documents = std::env::args().nth(2).as_deref() == Some(nova_file_choice::DOCUMENTS);
    if request.wants_path() && !has_documents {
        return Err("percorso chiesto senza il permesso di usare i documenti".into());
    }
    let display = service(nova_display_client::SERVICE).ok_or("nessuno schermo")?;
    // Non apre altri programmi.
    let disks = System::new(service(nova_external_disks::SERVICE), None);
    let documents = "/documenti".into();
    let options = nova_file_chooser::options(&request)?;
    let asker = Box::new(Client::new(asker));
    let mut chooser = Chooser::new(documents, Box::new(disks), &owner, request, asker);
    let door = Door(display);
    nova_ui::run(&mut || door.open(), &options, &mut chooser, &mut |_| {})?;
    chooser.serve();
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
