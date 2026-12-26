//! Avvio su NOVA OS.

use std::fs;
use std::io;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::Command;

use nova_permissions::{Resource, Resources};

use crate::application::{Application, PROGRAM};

/// Prepara l'avvio. `home` è la cartella personale dell'utente e `allowed` ciò che il servizio dei
/// permessi ha concesso.
///
/// L'applicazione vede `/dati`, una cartella soltanto sua, e `/documenti` se concessi. Non riceve altre
/// cartelle, né i canali di chi la avvia, né le sue variabili.
pub fn command(application: &Application, home: &Path, allowed: Resources) -> io::Result<Command> {
    let private = home
        .join("applicazioni")
        .join(application.profile.name())
        .join(&application.name);
    fs::create_dir_all(&private)?;
    let mut command = Command::new(application.directory.join(PROGRAM));
    command.env_clear().folder("/dati", private, true);
    let can_change = allowed.contains(Resource::DocumentChanges);
    if can_change || allowed.contains(Resource::Documents) {
        let documents = home.join("documenti");
        fs::create_dir_all(&documents)?;
        command.folder("/documenti", documents, can_change);
    }
    Ok(command)
}
