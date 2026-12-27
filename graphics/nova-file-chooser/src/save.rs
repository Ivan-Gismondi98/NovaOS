//! Salvataggio di un file nuovo.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::Path;

use rusty_files::about;

/// Nome di un file non ancora completo. RustyFiles non mostra quelli che iniziano così, ed elimina quelli rimasti dopo
/// uno spegnimento.
const PARTIAL: &str = ".rustyfiles-incompleto-scelta";

/// Salva un file che non esiste ancora. Il suo nome compare solo quando è completo.
pub(crate) fn save(folder: &Path, name: &str, content: &[u8]) -> Result<(), String> {
    let target = folder.join(name);
    let failed = |error| about(&target, &error);
    if fs::exists(&target).map_err(failed)? {
        return Err(format!("«{name}» esiste già: scrivi un altro nome."));
    }
    let partial = folder.join(PARTIAL);
    // La finestra è una sola: se c'è già, appartiene a un salvataggio interrotto.
    match fs::remove_file(&partial) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(failed(error)),
        _ => {}
    }
    let written = File::create_new(&partial)
        .and_then(|mut file| {
            file.write_all(content)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&partial, &target))
        // Senza, il nome nuovo può perdersi se il computer si spegne.
        .and_then(|()| File::open(folder)?.sync_all());
    written.map_err(|error| {
        // Lo spazio serve a chi riprova.
        let _ = fs::remove_file(&partial);
        failed(error)
    })
}
