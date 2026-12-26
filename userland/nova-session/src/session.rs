//! Parte che usa i servizi di NOVA OS.

use std::error::Error;
use std::fs::File;
use std::io::Write;
use std::os::nova::take_service;
use std::thread;
use std::time::Duration;

use nova_identity_client::{Identity, Reply, Request, Role};
use nova_rt::ipc::{Channel, Handle};

/// Permette alle prove di interrompere il sistema mentre la sessione è attiva.
const DURATION: Duration = Duration::from_secs(1);
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

pub(crate) fn run() -> Result<(), Box<dyn Error>> {
    let identity = take_service("identita").and_then(Handle::from_raw);
    let identity = Identity(Channel(identity.ok_or("servizio di identità assente")?));
    let user = match identity.ask(&Request::WhoAmI, TIMEOUT) {
        Ok((Reply::User(user), _)) => user,
        other => return Err(format!("utente sconosciuto: {other:?}").into()),
    };
    println!("Sessione avviata per {}", user.name);
    if user.role == Role::Guest {
        // Fallisce se la cartella contiene ancora ciò che ha lasciato un ospite precedente.
        let mut file = File::create_new("/dati/appunti.txt")?;
        writeln!(file, "Appunti temporanei")?;
        file.sync_all()?;
    }
    thread::sleep(DURATION);
    println!("Sessione terminata");
    Ok(())
}
