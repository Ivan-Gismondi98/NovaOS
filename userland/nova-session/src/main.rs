//! Primo programma che il sistema legge dal disco e avvia.
//!
//! Tiene il posto della sessione dell'utente, che arriverà con identità e interfaccia: conta gli avvii
//! nella cartella dei dati e termina, chiudendo il sistema.

#![forbid(unsafe_code)]

use std::error::Error;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::thread;
use std::time::Duration;

const COUNTER: &str = "/dati/avvii.txt";
/// Permette alle prove di interrompere il sistema mentre la sessione è attiva.
const DURATION: Duration = Duration::from_secs(1);

fn main() -> Result<(), Box<dyn Error>> {
    let previous = match fs::read_to_string(COUNTER) {
        Ok(text) => text.trim().parse()?,
        Err(error) if error.kind() == ErrorKind::NotFound => 0_u64,
        Err(error) => return Err(error.into()),
    };
    // Un'interruzione a metà non deve lasciare un contatore illeggibile.
    let partial = format!("{COUNTER}.nuovo");
    let mut file = File::create(&partial)?;
    writeln!(file, "{}", previous + 1)?;
    file.sync_all()?;
    drop(file);
    fs::rename(partial, COUNTER)?;
    println!("Sessione avviata, numero {}", previous + 1);
    thread::sleep(DURATION);
    println!("Sessione terminata");
    Ok(())
}
