//! La finestra di sistema con cui l'utente consegna al browser una password di `RustyVault`.
//!
//! È un programma a parte: riceve in sola lettura la cartella con l'archivio cifrato, e un canale verso il browser, che
//! dell'archivio non sa nulla. Da qui non passano né l'origine della pagina né la password.

use std::mem::ManuallyDrop;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::Command;

use nova_display_client::{Error, Program};
use nova_password_choice::SERVICE;
use nova_rt::ipc::Channel;

use crate::display::Entrance;
use crate::file_chooser::SystemChooser;
use crate::fonts::Fonts;

const PROGRAM: &str = "/programmi/scelta-password";
/// Cartella dei dati di `RustyVault`, dove la mette `nova_launcher::command`.
const VAULT: &str = "/dati/applicazioni/standard/rustyvault";

/// Apre la finestra per l'applicazione `owner` e restituisce il canale da consegnarle. Se l'applicazione finisce prima il
/// canale si chiude, e la finestra termina da sola.
pub(crate) fn open(owner: &str, fonts: &Fonts) -> Result<(SystemChooser, Channel), Error> {
    let [near, far] = Channel::pair()?;
    let (entrance, display) = Entrance::new(Program::new("Password")).ok_or(Error::Memory)?;
    let mut command = Command::new(PROGRAM);
    command
        .arg(owner)
        .share_memory(nova_launcher::DISPLAY_MEMORY);
    // Manca finché l'utente non apre RustyVault: allora un archivio non c'è, e la finestra lo dice.
    if Path::new(VAULT).is_dir() {
        command.folder("/archivio", VAULT, false);
    }
    for (name, channel) in [(nova_display_client::SERVICE, display), (SERVICE, far)] {
        // Ora appartiene al comando.
        command.service(name, ManuallyDrop::new(channel).0.raw());
    }
    fonts.give(&mut command);
    let child = command.spawn().map_err(|error| {
        eprintln!("Finestra per scegliere una password non avviata: {error}");
        Error::Unavailable
    })?;
    let chooser = SystemChooser {
        child,
        entrance: Some(entrance),
    };
    Ok((chooser, near))
}
