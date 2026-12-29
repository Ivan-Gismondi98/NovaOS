//! File e cartelle con la libreria standard. La cartella corrente è `/dati`, modificabile; `/programmi` è in
//! sola lettura.

use std::ffi::{CStr, c_long};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;
use std::{env, io, ptr};

use crate::{EXECUTE, PAGE, Pages, READ, WRITE, code, syscall};

const LINES: usize = 20_000;
const PRIVATE: i32 = 2;
const SHARED: i32 = 1;

pub(crate) fn check() -> io::Result<()> {
    assert_eq!(env::current_dir()?, Path::new("/dati"));
    fs::create_dir_all("lavoro/interna")?;
    fs::create_dir_all("/dati/lavoro/interna")?;
    fs::write("lavoro/uno.txt", "uno")?;
    assert_eq!(
        fs::read_to_string("/dati/./lavoro/interna/../uno.txt")?,
        "uno"
    );

    let mut writer = BufWriter::new(File::create("lavoro/righe.txt")?);
    for line in 0..LINES {
        writeln!(writer, "riga {line}")?;
    }
    writer.into_inner()?.sync_all()?;
    let lines = BufReader::new(File::open("lavoro/righe.txt")?).lines();
    let mut count = 0;
    for (index, line) in lines.enumerate() {
        assert_eq!(line?, format!("riga {index}"));
        count += 1;
    }
    assert_eq!(count, LINES);

    let mut end = OpenOptions::new().append(true).open("lavoro/uno.txt")?;
    end.write_all(b" e due")?;
    assert_eq!(end.stream_position()?, 9);
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open("lavoro/uno.txt")?;
    file.seek(SeekFrom::End(-3))?;
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    assert_eq!(text, "due");
    file.rewind()?;
    file.write_all(b"UNO")?;
    // Le copie condividono la posizione, che le letture a un punto preciso non cambiano.
    file.write_all_at(b"E", 4)?;
    assert_eq!(file.try_clone()?.stream_position()?, 3);
    file.set_len(5)?;
    assert_eq!((file.metadata()?.len(), file.metadata()?.uid()), (5, 1000));
    drop((file, end));
    assert_eq!(fs::read("lavoro/uno.txt")?, b"UNO E");

    fs::copy("lavoro/uno.txt", "lavoro/copia.txt")?;
    fs::rename("lavoro/copia.txt", "lavoro/interna/copia.txt")?;
    assert!(!fs::exists("lavoro/copia.txt")?);
    assert!(fs::metadata("lavoro/interna")?.is_dir());
    assert_eq!(names("lavoro")?, ["interna", "righe.txt", "uno.txt"]);
    assert_eq!(names("/")?, ["dati", "lib", "lib64", "programmi"]);
    env::set_current_dir("lavoro")?;
    assert_eq!(fs::read_dir("..")?.count(), names("/dati")?.len());
    assert!(fs::exists("interna/copia.txt")?);
    env::set_current_dir("/dati")?;

    check_errors();
    check_attributes();
    map_files()?;

    // Più file di quanti il servizio ne tenga aperti insieme: l'errore è quello di Linux.
    let files: Vec<_> = (0..100).map(|_| File::open("lavoro/uno.txt")).collect();
    let refused = files.iter().filter_map(|file| file.as_ref().err());
    assert!(refused.clone().count() > 0);
    assert!(
        refused
            .into_iter()
            .all(|error| error.raw_os_error() == Some(24))
    );
    drop(files);

    let program = env::current_exe()?;
    assert!(program.starts_with("/programmi") && fs::metadata(&program)?.is_file());
    assert_eq!(fs::read("/dev/null")?, b"");
    let mut random = [0; 32];
    File::open("/dev/urandom")?.read_exact(&mut random)?;
    assert_ne!(random, [0; 32]);

    fs::remove_dir_all("lavoro")?;
    assert!(!fs::exists("lavoro")?);
    leave_mark()?;
    println!("File provati");
    Ok(())
}

/// File che `tools/nova-dev` cerca sul disco alla fine della prova.
pub(crate) fn leave_mark() -> io::Result<()> {
    fs::write("linux.txt", "scritto da un programma per Linux\n")
}

fn names(folder: &str) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        assert_eq!(entry.file_type()?.is_dir(), entry.metadata()?.is_dir());
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

fn check_errors() {
    let kind = |result: io::Result<()>| result.map_err(|error| error.kind());
    for (result, expected) in [
        (File::open("assente").map(drop), ErrorKind::NotFound),
        // Fuori dalle cartelle ricevute non esiste nulla, comunque sia scritto il percorso.
        (File::open("/etc/passwd").map(drop), ErrorKind::NotFound),
        (
            File::open("/documenti/linux.txt").map(drop),
            ErrorKind::NotFound,
        ),
        (
            File::open("../documenti/linux.txt").map(drop),
            ErrorKind::NotFound,
        ),
        (
            File::open("/dati/../../servizi").map(drop),
            ErrorKind::NotFound,
        ),
        (fs::write("/segreto", ""), ErrorKind::PermissionDenied),
        (
            fs::write("/programmi/nuovo", ""),
            ErrorKind::PermissionDenied,
        ),
        (
            fs::remove_file("/programmi/linux"),
            ErrorKind::PermissionDenied,
        ),
        (fs::create_dir("lavoro"), ErrorKind::AlreadyExists),
        (
            File::create_new("lavoro/uno.txt").map(drop),
            ErrorKind::AlreadyExists,
        ),
        (fs::remove_dir("lavoro"), ErrorKind::DirectoryNotEmpty),
        (fs::write("lavoro", ""), ErrorKind::IsADirectory),
        (
            fs::read_dir("lavoro/uno.txt").map(drop),
            ErrorKind::NotADirectory,
        ),
        (
            fs::rename("lavoro/uno.txt", "/programmi/uno.txt"),
            ErrorKind::CrossesDevices,
        ),
        (fs::read_link("lavoro").map(drop), ErrorKind::InvalidInput),
        (
            File::open("a".repeat(5000)).map(drop),
            ErrorKind::InvalidFilename,
        ),
    ] {
        assert_eq!(kind(result), Err(expected));
    }
}

/// I file non hanno attributi: è diverso da una chiamata sconosciuta, davanti alla quale un programma non salva.
fn check_attributes() {
    const LIST: c_long = 194;
    const GET: c_long = 191;
    const SET: c_long = 188;
    let call = |number, path: &CStr, value: &[u8]| {
        let name = c"user.prova".as_ptr();
        // SAFETY: le stringhe finiscono con uno zero, e la lunghezza è quella di `value`, che il kernel legge soltanto o,
        // essendo vuoto, non tocca.
        let result =
            unsafe { syscall(number, path.as_ptr(), name, value.as_ptr(), value.len(), 0) };
        let error = io::Error::last_os_error().raw_os_error();
        if result < 0 { Err(error) } else { Ok(result) }
    };
    let file = c"lavoro/uno.txt";
    // SAFETY: con una lunghezza di zero l'elenco non si scrive.
    let listed = unsafe { syscall(LIST, file.as_ptr(), ptr::null::<u8>(), 0_usize) };
    assert_eq!(listed, 0);
    assert_eq!(call(GET, file, b""), Err(Some(95)));
    assert_eq!(call(SET, file, b"x"), Err(Some(95)));
    assert_eq!(call(GET, c"lavoro/assente", b""), Err(Some(2)));
}

fn map_files() -> io::Result<()> {
    let file = File::open("lavoro/righe.txt")?;
    let expected = fs::read("lavoro/righe.txt")?;
    let map = |protection, flags, position| {
        Pages::map(
            ptr::null_mut(),
            2 * PAGE,
            protection,
            flags,
            file.as_raw_fd(),
            position,
        )
    };
    let mut pages = map(READ | WRITE, PRIVATE, PAGE)?;
    assert_eq!(pages.content(), &expected[PAGE..3 * PAGE]);
    pages.content().fill(0);
    drop(pages);
    // La modifica riguardava solo la copia in memoria.
    assert_eq!(fs::read("lavoro/righe.txt")?, expected);
    drop(map(READ | EXECUTE, PRIVATE, 0)?);
    drop(map(READ, SHARED, 0)?);
    // Oltre la fine del file la memoria vale zero.
    let end = expected.len() / PAGE * PAGE;
    let mut pages = map(READ | WRITE, PRIVATE, end)?;
    let (used, rest) = pages.content().split_at(expected.len() - end);
    assert!(used == &expected[end..] && rest.iter().all(|byte| *byte == 0));
    drop(pages);
    // Le modifiche condivise non sono possibili: meglio un errore che dati persi.
    assert_eq!(code(map(READ | WRITE, SHARED, 0)), 19);
    assert_eq!(code(map(READ | WRITE | EXECUTE, PRIVATE, 0)), 13);
    assert_eq!(code(map(READ, PRIVATE, 100)), 22);
    Ok(())
}
