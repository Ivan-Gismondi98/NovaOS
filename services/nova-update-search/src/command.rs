//! Avvio del programma da parte della sessione.

use std::fs;
use std::io;
use std::mem::ManuallyDrop;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use nova_net_client::Network;
use nova_rt::ipc::Channel;
use nova_update_client::Updates;
use nova_update_search_control::{SERVICE, Search};

const PROGRAM: &str = "/programmi/ricerca-aggiornamenti";
/// Indirizzo e chiave delle nuove versioni. Assente se questa copia di NOVA OS non ne riceve.
const SOURCE: &str = "/programmi/aggiornamenti.txt";
/// Cartella del programma tra i dati dell'utente, che l'utente non vede.
const DATA: &str = "/dati/aggiornamenti";
/// La stessa, come la vede il programma.
pub const FOLDER: &str = "/stato";
/// Memoria del programma, al massimo.
const MEMORY: u64 = 64 << 20;

/// Avvia il programma, che finisce quando si chiudono i suoi canali. `network` deve dare solo i diritti che gli servono.
pub fn start(network: Network, updates: Updates) -> io::Result<(Child, Search)> {
    let source = match fs::read_to_string(SOURCE) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    fs::create_dir_all(DATA)?;
    let [near, far] = Channel::pair().map_err(|_| io::ErrorKind::OutOfMemory)?;
    let mut command = Command::new(PROGRAM);
    command
        .arg(source.trim())
        .env_clear()
        .stdin(Stdio::null())
        .folder(FOLDER, Path::new(DATA), true)
        .share_memory(MEMORY)
        .in_background();
    for (name, channel) in [
        (nova_net_client::SERVICE, network.0),
        (nova_update_client::SERVICE, updates.0),
        (SERVICE, far),
    ] {
        // Il canale passa al comando.
        command.service(name, ManuallyDrop::new(channel).0.raw());
    }
    Ok((command.spawn()?, Search(near)))
}
