//! Salvataggio in una cartella.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

/// Inizio del nome di un'immagine non ancora completa. È quello di RustyFiles, che non le mostra e che elimina quelle
/// rimaste dopo uno spegnimento.
const PARTIAL: &str = ".rustyfiles-incompleto-schermo-";

/// Salva un'immagine con il primo nome libero, per esempio `Schermo 3.png`, e restituisce quel nome. Un'immagine
/// scritta solo in parte non prende mai un nome visibile, e una che esiste già non viene sostituita.
pub fn save(folder: &Path, file: &[u8]) -> io::Result<String> {
    let mut numbers = 1_u32..;
    // Chi riesce a creare il nome provvisorio ha riservato il numero, anche se un'altra finestra salva insieme.
    let (name, partial, mut target) = loop {
        let number = numbers.next().ok_or(ErrorKind::StorageFull)?;
        let name = format!("Schermo {number}.png");
        if fs::exists(folder.join(&name))? {
            continue;
        }
        let partial = folder.join(format!("{PARTIAL}{number}"));
        match File::create_new(&partial) {
            Ok(target) => break (name, partial, target),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    };
    let written = target.write_all(file).and_then(|()| target.sync_all());
    drop(target);
    let result = written
        .and_then(|()| fs::rename(&partial, folder.join(&name)))
        // Senza, il nome nuovo può perdersi se il computer si spegne.
        .and_then(|()| File::open(folder)?.sync_all());
    if let Err(error) = result {
        // Lo spazio serve a chi riprova.
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    Ok(name)
}
