//! `rm`.

use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Component, Path};

use crate::arguments::Arguments;
use crate::{Context, Outcome};

/// Con `-I` fino a tanti file si eliminano senza chiedere.
const MANY: usize = 3;

/// Quando chiedere conferma. Tra le opzioni scritte vale l'ultima.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Never,
    /// Per ogni elemento.
    Always,
}

/// `rm [-f | -i | -I] [-r] [-d] [-v] FILE...`
pub fn rm(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    let choices = [
        ('f', "force", false),
        ('i', "", false),
        ('I', "", false),
        ('r', "recursive", false),
        ('R', "", false),
        ('d', "dir", false),
        ('v', "verbose", false),
    ];
    let arguments = Arguments::parse(arguments, &choices)?;
    let is_forced = arguments.has('f');
    if is_forced && arguments.names.is_empty() {
        return Ok(());
    }
    let names = arguments.some_names()?;
    let is_recursive = arguments.has('r') || arguments.has('R');
    let ask = match arguments.last(&['f', 'i', 'I']) {
        Some('i') => Ask::Always,
        Some('I') if is_recursive || names.len() > MANY => {
            let question = match names {
                [name] => format!("eliminare per sempre {}?", Path::new(name).display()),
                _ => format!("eliminare per sempre {} elementi?", names.len()),
            };
            let details = if is_recursive {
                "Le cartelle si eliminano con tutto ciò che contengono."
            } else {
                "Non vanno nel Cestino."
            };
            if !context.confirm(format_args!("{question} {details}")) {
                return Ok(());
            }
            Ask::Never
        }
        _ => Ask::Never,
    };
    for name in names {
        let path = Path::new(name);
        if let Some(reason) = refusal(path) {
            context.report(format_args!("{}: {reason}", path.display()));
            continue;
        }
        let is_folder = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata.is_dir(),
            Err(error) if error.kind() == ErrorKind::NotFound && is_forced => continue,
            Err(error) => {
                context.report_file(path, &error);
                continue;
            }
        };
        if is_folder && !is_recursive && !arguments.has('d') {
            context.report(format_args!(
                "{}: è una cartella; per eliminarla con ciò che contiene serve -r",
                path.display()
            ));
            continue;
        }
        let is_whole = is_recursive && is_folder;
        remove(context, path, is_folder, is_whole, ask, arguments.has('v'))?;
    }
    Ok(())
}

/// Percorsi che quasi sempre sono un errore di battitura.
fn refusal(path: &Path) -> Option<&'static str> {
    // `Path` toglie da sé un punto finale, quindi si guarda il testo.
    let text = path.to_string_lossy();
    let last = text.trim_end_matches('/').rsplit('/').next();
    if matches!(last, Some("." | "..")) {
        return Some("la cartella corrente e quella che la contiene non si eliminano");
    }
    let full = std::path::absolute(path).ok()?;
    let mut depth = 0_usize;
    for part in full.components() {
        match part {
            Component::Normal(_) => depth += 1,
            Component::ParentDir => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let is_granted = depth == 0 || (depth == 1 && full.is_dir());
    is_granted.then_some("non si elimina intera: indica ciò che contiene")
}

/// Vero se non c'è più.
fn remove(
    context: &mut Context,
    path: &Path,
    is_folder: bool,
    is_whole: bool,
    ask: Ask,
    is_verbose: bool,
) -> io::Result<bool> {
    if is_whole {
        let mut is_empty = true;
        let entries = fs::read_dir(path).and_then(Iterator::collect::<io::Result<Vec<_>>>);
        let mut entries = match entries {
            Ok(entries) => entries,
            Err(error) => {
                context.report_file(path, &error);
                return Ok(false);
            }
        };
        let question = format_args!("entrare nella cartella {}?", path.display());
        if !entries.is_empty() && ask == Ask::Always && !context.confirm(question) {
            return Ok(false);
        }
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            // Un collegamento si elimina senza seguirlo.
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            is_empty &= remove(
                context,
                &entry.path(),
                is_folder,
                is_folder,
                ask,
                is_verbose,
            )?;
        }
        if !is_empty {
            return Ok(false);
        }
    }
    if ask == Ask::Always && !context.confirm(format_args!("eliminare {}?", path.display())) {
        return Ok(false);
    }
    let result = if is_folder {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    };
    match result {
        Ok(()) if is_verbose => writeln!(context.output, "eliminato {}", path.display())?,
        Ok(()) => {}
        Err(error) => {
            context.report_file(path, &error);
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prova solo la regola: nessun comando viene eseguito su questi percorsi.
    #[test]
    fn whole_folders_are_refused() {
        for path in [
            "/",
            "//",
            "/tmp",
            "/tmp/",
            "/tmp/a/..",
            ".",
            "./",
            "..",
            "a/..",
            "a/.",
            "/..",
        ] {
            assert!(refusal(Path::new(path)).is_some(), "{path}");
        }
        for path in [
            "a",
            "a/",
            "a/b",
            "/tmp/a",
            "/tmp/a/../b",
            "...",
            ".nascosto",
            "/inesistente",
        ] {
            assert!(refusal(Path::new(path)).is_none(), "{path}");
        }
    }
}
