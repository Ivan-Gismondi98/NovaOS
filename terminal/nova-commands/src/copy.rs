//! `cp` e `mv`.
//!
//! Come in RustyFiles, una copia ha il proprio nome solo quando è completa: fino ad allora ne ha uno provvisorio e
//! nascosto, che RustyFiles elimina se resta dopo un'interruzione. Un originale spostato su un altro disco si elimina solo
//! dopo aver riletto e confrontato la copia.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use crate::arguments::{Arguments, usage};
use crate::{Context, Failure, Outcome};

/// Come in `graphics/rusty-files`.
const PARTIAL: &str = ".rustyfiles-incompleto-";
/// Cartelle una dentro l'altra, al massimo.
const MAX_DEPTH: usize = 64;
const CHUNK: usize = 256 << 10;

struct Choices {
    is_recursive: bool,
    /// Che cosa fare se il nome è occupato: `f`, `i` o `n`.
    replaces: char,
    is_verbose: bool,
}

/// Un problema con un file. Il testo è completo.
type Step<T = ()> = Result<T, String>;

fn at<T>(path: &Path, result: io::Result<T>) -> Step<T> {
    result.map_err(|error| format!("{}: {}", path.display(), crate::describe(&error)))
}

/// `cp [-r] [-f | -i | -n] [-v] ORIGINALE... DESTINAZIONE`
pub fn cp(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    each(context, arguments, true, |context, from, to, choices| {
        copy(context, from, to, choices, 0)
    })
}

/// `mv [-f | -i | -n] [-v] ORIGINALE... DESTINAZIONE`
pub fn mv(context: &mut Context, arguments: Vec<OsString>) -> Outcome {
    each(context, arguments, false, move_to)
}

fn each(
    context: &mut Context,
    arguments: Vec<OsString>,
    is_copy: bool,
    action: fn(&mut Context, &Path, &Path, &Choices) -> Step,
) -> Outcome {
    let choices = [
        ('f', "force", false),
        ('i', "interactive", false),
        ('n', "no-clobber", false),
        ('v', "verbose", false),
        ('r', "recursive", false),
        ('R', "", false),
    ];
    let known = if is_copy { &choices[..] } else { &choices[..4] };
    let arguments = Arguments::parse(arguments, known)?;
    let choices = Choices {
        is_recursive: arguments.has('r') || arguments.has('R'),
        replaces: arguments.last(&['f', 'i', 'n']).unwrap_or('f'),
        is_verbose: arguments.has('v'),
    };
    let Some((target, sources @ [_, ..])) = arguments.names.split_last() else {
        return Err(usage("servono un originale e una destinazione"));
    };
    let target = Path::new(target);
    let is_folder = target.is_dir();
    if !is_folder && sources.len() > 1 {
        return Err(Failure::Usage(format!(
            "{}: non è una cartella",
            target.display()
        )));
    }
    for source in sources {
        let from = Path::new(source);
        let result = destination(from, target, is_folder).and_then(|to| {
            check(from, &to, is_copy)?;
            action(context, from, &to, &choices)
        });
        if let Err(text) = result {
            context.report(text);
        }
    }
    Ok(())
}

fn destination(from: &Path, target: &Path, is_folder: bool) -> Step<PathBuf> {
    if !is_folder {
        return Ok(target.to_owned());
    }
    // Il nome vero, anche per `.` e `cartella/..`.
    let name = match from.file_name() {
        Some(name) => name.to_owned(),
        None => at(from, from.canonicalize())?
            .file_name()
            .ok_or_else(|| format!("{}: non ha un nome", from.display()))?
            .to_owned(),
    };
    Ok(target.join(name))
}

/// L'originale non deve coincidere con la destinazione né contenerla.
fn check(from: &Path, to: &Path, is_copy: bool) -> Step {
    let source = at(from, from.canonicalize())?;
    let parent = to.parent().filter(|parent| !parent.as_os_str().is_empty());
    let parent = parent.unwrap_or(Path::new("."));
    let target = match to.canonicalize() {
        Ok(target) => target,
        Err(_) => at(parent, parent.canonicalize())?.join(to.file_name().unwrap_or_default()),
    };
    if source == target {
        let (from, to) = (from.display(), to.display());
        return Err(format!("{from} e {to} sono lo stesso file"));
    }
    if source.is_dir() && target.starts_with(&source) {
        let action = if is_copy { "copiare" } else { "spostare" };
        return Err(format!(
            "{}: non si può {action} una cartella dentro a sé stessa",
            from.display()
        ));
    }
    // Per esempio un file al posto della cartella che lo contiene.
    if !source.is_dir() && target.is_dir() {
        return Err(format!("{}: è una cartella", to.display()));
    }
    Ok(())
}

/// Vero se si può scrivere in `to`.
fn is_allowed(context: &mut Context, to: &Path, choices: &Choices) -> bool {
    if fs::symlink_metadata(to).is_err() {
        return true;
    }
    match choices.replaces {
        'n' => false,
        'i' => context.confirm(format_args!("sostituire {}?", to.display())),
        _ => true,
    }
}

fn copy(context: &mut Context, from: &Path, to: &Path, choices: &Choices, depth: usize) -> Step {
    let metadata = at(from, fs::metadata(from))?;
    if metadata.is_dir() {
        if !choices.is_recursive {
            return Err(format!(
                "{}: è una cartella; per copiarla serve -r",
                from.display()
            ));
        }
        return copy_folder(context, from, to, choices, depth);
    }
    if !metadata.is_file() {
        return Err(format!("{}: non è un file né una cartella", from.display()));
    }
    if !is_allowed(context, to, choices) {
        return Ok(());
    }
    let partial = partial(to);
    let result = write(from, &partial).and_then(|()| at(to, fs::rename(&partial, to)));
    if result.is_err() {
        // Non è mai arrivata a destinazione: non serve a nessuno.
        let _ = fs::remove_file(&partial);
    }
    result?;
    announce(context, from, to, choices)
}

fn copy_folder(
    context: &mut Context,
    from: &Path,
    to: &Path,
    choices: &Choices,
    depth: usize,
) -> Step {
    if depth >= MAX_DEPTH {
        return Err(format!("{}: troppe cartelle annidate", from.display()));
    }
    // Una cartella che esiste si unisce a questa.
    if !to.is_dir() {
        at(to, fs::create_dir(to))?;
        announce(context, from, to, choices)?;
    }
    for name in names(from)? {
        let from = from.join(&name);
        let is_link = at(&from, fs::symlink_metadata(&from))?.is_symlink();
        let result = if is_link {
            Err(format!(
                "{}: è un collegamento, non copiato",
                from.display()
            ))
        } else {
            copy(context, &from, &to.join(&name), choices, depth + 1)
        };
        // Un file che non si legge non impedisce di copiare gli altri.
        if let Err(text) = result {
            context.report(text);
        }
    }
    Ok(())
}

fn announce(context: &mut Context, from: &Path, to: &Path, choices: &Choices) -> Step {
    if choices.is_verbose {
        let (from, to) = (from.display(), to.display());
        let written = writeln!(context.output, "{from} -> {to}");
        written.map_err(|error| crate::describe(&error))?;
    }
    Ok(())
}

/// In ordine, così ciò che si vede non dipende dal disco.
fn names(folder: &Path) -> Step<Vec<OsString>> {
    let entries = at(folder, fs::read_dir(folder))?;
    let names = entries.map(|entry| at(folder, entry).map(|entry| entry.file_name()));
    let mut names = names.collect::<Step<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

/// Un nome provvisorio libero, accanto a quello definitivo.
fn partial(to: &Path) -> PathBuf {
    let mut names = (0_u32..).map(|number| to.with_file_name(format!("{PARTIAL}{number}")));
    let is_free = |path: &PathBuf| fs::symlink_metadata(path).is_err();
    names
        .find(is_free)
        .unwrap_or_else(|| unreachable!("i nomi non finiscono"))
}

/// Copia un file e attende che sia sul disco.
fn write(from: &Path, to: &Path) -> Step {
    let mut source = at(from, File::open(from))?;
    let mut target = at(to, File::create_new(to))?;
    let mut buffer = vec![0; CHUNK];
    loop {
        match at(from, source.read(&mut buffer))? {
            0 => break,
            count => at(to, target.write_all(&buffer[..count]))?,
        }
    }
    at(to, target.sync_all())
}

fn move_to(context: &mut Context, from: &Path, to: &Path, choices: &Choices) -> Step {
    let is_folder = at(from, fs::symlink_metadata(from))?.is_dir();
    if is_folder && to.exists() && !to.is_dir() {
        return Err(format!("{}: non è una cartella", to.display()));
    }
    // Come `mv`: una cartella prende il posto solo di una vuota.
    if is_folder && to.is_dir() && !names(to)?.is_empty() {
        return Err(format!("{}: la cartella non è vuota", to.display()));
    }
    if !is_allowed(context, to, choices) {
        return Ok(());
    }
    if is_folder && to.is_dir() {
        at(to, fs::remove_dir(to))?;
    }
    match fs::rename(from, to) {
        Err(error) if error.kind() == ErrorKind::CrossesDevices => carry(from, to)?,
        result => at(from, result)?,
    }
    announce(context, from, to, choices)
}

/// Sposta su un altro disco: copia tutto, confronta, e solo allora elimina gli originali.
fn carry(from: &Path, to: &Path) -> Step {
    let partial = partial(to);
    let result = duplicate(from, &partial, 0).and_then(|()| at(to, fs::rename(&partial, to)));
    if result.is_err() {
        let _ = if partial.is_dir() {
            fs::remove_dir_all(&partial)
        } else {
            fs::remove_file(&partial)
        };
    }
    result?;
    erase(from, to)
}

fn duplicate(from: &Path, to: &Path, depth: usize) -> Step {
    let metadata = at(from, fs::symlink_metadata(from))?;
    if metadata.is_file() {
        write(from, to)?;
        return compare(from, to);
    }
    if !metadata.is_dir() {
        return Err(format!("{}: non è un file né una cartella", from.display()));
    }
    if depth >= MAX_DEPTH {
        return Err(format!("{}: troppe cartelle annidate", from.display()));
    }
    at(to, fs::create_dir(to))?;
    for name in names(from)? {
        duplicate(&from.join(&name), &to.join(&name), depth + 1)?;
    }
    Ok(())
}

fn compare(from: &Path, to: &Path) -> Step {
    let mut files = [at(from, File::open(from))?, at(to, File::open(to))?];
    let mut buffers = [vec![0; CHUNK], vec![0; CHUNK]];
    loop {
        let [source, copy] = &mut files;
        let [first, second] = &mut buffers;
        let counts = (at(from, fill(source, first))?, at(to, fill(copy, second))?);
        if first[..counts.0] != second[..counts.1] {
            return Err(format!("{}: è cambiato durante la copia", from.display()));
        }
        if counts.0 == 0 {
            return Ok(());
        }
    }
}

/// Legge finché la memoria non è piena o il file non finisce.
fn fill(file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut length = 0;
    while length < buffer.len() {
        match file.read(&mut buffer[length..])? {
            0 => break,
            count => length += count,
        }
    }
    Ok(length)
}

/// Elimina ciò che è stato copiato. Ciò che nel frattempo è arrivato o cambiato resta dov'era.
fn erase(from: &Path, copy: &Path) -> Step {
    if !at(from, fs::symlink_metadata(from))?.is_dir() {
        compare(from, copy)?;
        return at(from, fs::remove_file(from));
    }
    for name in names(from)? {
        let (from, copy) = (from.join(&name), copy.join(&name));
        if fs::symlink_metadata(&copy).is_err() {
            return Err(format!(
                "{}: è arrivato durante lo spostamento",
                from.display()
            ));
        }
        erase(&from, &copy)?;
    }
    at(from, fs::remove_dir(from))
}
