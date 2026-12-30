//! `zenity`, il programma con cui su Linux si sceglie un file. Al suo posto si apre la finestra di NOVA OS.
//!
//! Il processo che dovrebbe eseguirlo attende la scelta e scrive il percorso, come farebbe lui. La finestra la chiede chi
//! lo avvia, che ha l'ingresso al servizio grafico. Vale solo per chi ha il permesso di usare i documenti: dagli altri la
//! finestra non riceve risposta.

use alloc::string::String;
use alloc::vec::Vec;

use nova_file_choice::{Pending, Wanted};
use nova_linux_abi::Dialog;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, wait};
use nova_rt::log_format;

use crate::files::Files;

/// Dove il programma vede i documenti.
pub(crate) const DOCUMENTS: &[u8] = b"/documenti";

/// Codici di uscita di `zenity`.
const CHOSEN: u32 = 0;
const CANCELLED: u32 = 1;

/// Attende la scelta dell'utente, la scrive e finisce.
pub(crate) fn run(channel: Channel, arguments: &[Vec<u8>], files: &mut Files) -> ! {
    let path = Dialog::parse(arguments).and_then(|dialog| match ask(channel, &dialog) {
        Ok(path) => path,
        Err(error) => {
            let _ = log_format(format_args!("Scelta di un file non riuscita: {error:?}"));
            None
        }
    });
    let Some(path) = path else {
        nova_rt::exit(CANCELLED);
    };
    let mut line = place(&path);
    line.push(b'\n');
    let is_written = files.write(1, &line) == Ok(line.len());
    nova_rt::exit(if is_written { CHOSEN } else { CANCELLED })
}

fn ask(channel: Channel, dialog: &Dialog) -> Result<Option<String>, CallError> {
    let pending = open(channel, dialog)?;
    loop {
        if let Some(path) = pending.path() {
            return Ok(path);
        }
        wait(&[pending.handle()], None)?;
    }
}

/// Dice alla finestra che cosa deve scegliere l'utente.
pub(crate) fn open(channel: Channel, dialog: &Dialog) -> Result<Pending, CallError> {
    match dialog {
        Dialog::Open(endings) => {
            let endings: Vec<_> = endings.iter().map(|ending| ending.as_str()).collect();
            // Con estensioni troppo lunghe o troppo numerose si vedono tutti i file.
            let wanted = Wanted::new(&endings, nova_file_choice::MAX_FILE);
            Pending::path_to_open(channel, &wanted.unwrap_or_else(Wanted::any))
        }
        Dialog::Save(name) => Pending::path_to_save(channel, name),
        Dialog::Folder => Pending::path_of_folder(channel),
    }
}

/// Un file o una cartella dei documenti, come li vede il programma.
pub(crate) fn place(path: &str) -> Vec<u8> {
    if path == "." {
        return DOCUMENTS.to_vec();
    }
    [DOCUMENTS, b"/", path.as_bytes()].concat()
}
