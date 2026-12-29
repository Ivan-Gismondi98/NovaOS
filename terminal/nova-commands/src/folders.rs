//! `mkdir`, `rmdir` e `touch`.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::path::Path;
use std::time::SystemTime;

use crate::arguments::Arguments;
use crate::{Context, Outcome};

/// `mkdir [-p] [-v] CARTELLA...`
pub fn mkdir(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    let choices = [('p', "parents", false), ('v', "verbose", false)];
    let arguments = Arguments::parse(arguments, &choices)?;
    for name in arguments.some_names()? {
        let path = Path::new(name);
        let result = if arguments.has('p') {
            fs::create_dir_all(path)
        } else {
            fs::create_dir(path)
        };
        match result {
            Ok(()) if arguments.has('v') => {
                writeln!(context.output, "creata la cartella {}", path.display())?;
            }
            Ok(()) => {}
            Err(error) => context.report_file(path, &error),
        }
    }
    Ok(())
}

/// `rmdir CARTELLA...`
pub fn rmdir(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    let arguments = Arguments::parse(arguments, &[])?;
    for name in arguments.some_names()? {
        if let Err(error) = fs::remove_dir(name) {
            context.report_file(name, &error);
        }
    }
    Ok(())
}

/// `touch [-c] FILE...`
pub fn touch(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    let arguments = Arguments::parse(arguments, &[('c', "no-create", false)])?;
    for name in arguments.some_names()? {
        let path = Path::new(name);
        let result = if arguments.has('c') && !path.exists() {
            Ok(())
        } else {
            update(path)
        };
        if let Err(error) = result {
            context.report_file(path, &error);
        }
    }
    Ok(())
}

/// Crea un file vuoto, o dà a uno che esiste la data di adesso.
fn update(path: &Path) -> io::Result<()> {
    match File::create_new(path) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        result => return result.map(drop),
    }
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    match file.set_modified(SystemTime::now()) {
        Err(error) if error.kind() == ErrorKind::Unsupported => {}
        result => return result,
    }
    // NOVA OS non permette di scegliere la data, ma la aggiorna a ogni scrittura: si riscrive lo stesso primo byte.
    let mut first = [0];
    if file.read(&mut first)? == 0 {
        file.write_all(&first)?;
        return file.set_len(0);
    }
    file.rewind()?;
    file.write_all(&first)
}
