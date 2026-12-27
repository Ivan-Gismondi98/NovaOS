//! Copia in una cartella le regole e i suoni dell'italiano, presi dalle librerie indicate in `Cargo.lock`.
//!
//! eSpeak NG prepara i dati di tutte le lingue; qui restano solo i file che servono.

use std::path::{Path, PathBuf};
use std::{env, fs, io, process};

const FILES: [&str; 6] = [
    "intonations",
    "it_dict",
    "lang/roa/it",
    "phondata",
    "phonindex",
    "phontab",
];

fn main() -> io::Result<()> {
    let Some(target) = env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("Uso: dati <cartella>");
        process::exit(2);
    };
    let complete = target.with_extension("completa");
    espeak_ng::install_bundled_languages(&complete, &["it"])?;
    for file in FILES {
        let to = target.join(file);
        fs::create_dir_all(to.parent().unwrap_or(Path::new("")))?;
        fs::copy(complete.join(file), to)?;
    }
    fs::remove_dir_all(complete)
}
