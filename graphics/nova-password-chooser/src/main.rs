//! Finestra per scegliere una password: `/programmi/scelta-password`, avviata dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;

    use nova_display_client::Door;
    use nova_password_choice::Asker;
    use nova_password_chooser::{Archives, Chooser, Client};
    use nova_rt::ipc::{Channel, Handle};

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    // Il nome lo stabilisce il gestore: il programma non può presentarsi come un altro.
    let owner = std::env::args().nth(1).ok_or("nessuna applicazione")?;
    let asker = service(nova_password_choice::SERVICE).ok_or("nessuna richiesta")?;
    let Some((asker, origin)) = Asker::new(asker) else {
        // Il programma è già finito, o non segue il protocollo.
        return Ok(());
    };
    let display = service(nova_display_client::SERVICE).ok_or("nessuno schermo")?;
    let options = nova_password_chooser::options()?;
    let asker = Box::new(Client(asker));
    let chooser = Chooser::new(Box::new(Archives), &owner, &origin, asker);
    let mut chooser = chooser.ok_or("l'indirizzo non è di un sito")?;
    let door = Door(display);
    nova_ui::run(&mut || door.open(), &options, &mut chooser, &mut |_| {})?;
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
