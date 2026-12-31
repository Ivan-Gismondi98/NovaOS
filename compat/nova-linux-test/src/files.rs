//! File e cartelle con la libreria standard. La cartella corrente è `/dati`, modificabile; `/programmi` è in
//! sola lettura.

use std::ffi::{CStr, c_long};
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{
    BufRead, BufReader, BufWriter, ErrorKind, IoSlice, IoSliceMut, Read, Seek, SeekFrom, Write,
};
use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{self, Command};
use std::{env, io, ptr};

use crate::{EXECUTE, PAGE, Pages, READ, WRITE, by_machine, code, syscall};

const LINES: usize = 20_000;
const PRIVATE: i32 = 2;
const SHARED: i32 = 1;
/// Errori di Linux.
const NOT_FOUND: i32 = 2;
const EXISTS: i32 = 17;
const IN_USE: i32 = 98;
const REFUSED: i32 = 111;

/// Una presa con un nome esiste come file, e lo stesso programma può raggiungerla.
fn check_offered_socket() -> io::Result<()> {
    let path = "lavoro/presa";
    assert_eq!(code(UnixStream::connect(path)), NOT_FOUND);
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, Permissions::from_mode(0o600))?;
    assert_eq!(code(UnixListener::bind(path)), IN_USE);
    let mut near = UnixStream::connect(path)?;
    let (mut far, _) = listener.accept()?;
    near.write_all(b"prova")?;
    let mut text = [0; 5];
    far.read_exact(&mut text)?;
    assert_eq!(&text, b"prova");
    // Uno spostamento che non deve sostituire nulla.
    fs::write("lavoro/altro", "")?;
    let move_new = |to: &CStr| {
        const RENAMEAT2: c_long = by_machine(316, 276);
        const CURRENT: i64 = -100;
        let from = c"lavoro/altro".as_ptr();
        // SAFETY: i due percorsi finiscono con uno zero e restano validi.
        code(crate::done(unsafe {
            syscall(RENAMEAT2, CURRENT, from, CURRENT, to.as_ptr(), 1_i64) as i32
        }))
    };
    assert_eq!(move_new(c"lavoro/presa"), EXISTS);
    assert_eq!(move_new(c"lavoro/libero"), 0);
    fs::remove_file("lavoro/libero")?;
    // Lo stesso file, dal numero della cartella aperta.
    let folder = File::open("lavoro")?;
    let same = format!("/proc/self/fd/{}/presa", folder.as_raw_fd());
    assert_eq!(code(UnixListener::bind(same)), IN_USE);
    listener.set_nonblocking(true)?;
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    drop(listener);
    assert_eq!(code(UnixStream::connect(path)), REFUSED);
    fs::remove_file(path)
}

/// Un file riceve e consegna un elenco di parti in una volta sola: certi programmi non ripetono la chiamata.
fn check_parts(path: &Path) -> io::Result<()> {
    const WRITE_AT: c_long = by_machine(296, 70);
    let mut file = OpenOptions::new();
    let mut file = file.read(true).write(true).create_new(true).open(path)?;
    let parts = ["uno", "", "due", "tre"].map(|part| IoSlice::new(part.as_bytes()));
    assert_eq!(file.write_vectored(&parts)?, 9);
    // SAFETY: `IoSlice` ha la forma che la chiamata si aspetta.
    let written = unsafe {
        syscall(
            WRITE_AT,
            file.as_raw_fd(),
            parts.as_ptr(),
            4_usize,
            3_usize,
            0_usize,
        )
    };
    assert_eq!(written, 9);
    file.seek(SeekFrom::Start(0))?;
    let (mut first, mut rest) = ([0; 4], [0; 20]);
    let mut parts = [IoSliceMut::new(&mut first), IoSliceMut::new(&mut rest)];
    assert_eq!(file.read_vectored(&mut parts)?, 12);
    assert_eq!((&first, &rest[..8]), (b"unou", &b"noduetre"[..]));
    fs::remove_file(path)
}

/// Un programma può elencare i propri descrittori, anche a partire dalla cartella dei processi.
fn check_own_files() -> io::Result<()> {
    let processes = File::open("/proc")?;
    let file = File::open("/dev/null")?;
    let numbers = fs::read_dir(format!("/proc/self/fd/{}/self/fd", processes.as_raw_fd()))?
        .map(|entry| Ok(entry?.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    for file in [&processes, &file] {
        assert!(numbers.contains(&file.as_raw_fd().to_string().into()));
    }
    assert!(fs::metadata("/proc/self/fd")?.is_dir());
    assert!(fs::metadata("/proc/self/task")?.nlink() >= 3);
    Ok(())
}

pub(crate) fn check() -> io::Result<()> {
    assert_eq!(env::current_dir()?, Path::new("/dati"));
    fs::create_dir_all("lavoro/interna")?;
    fs::create_dir_all("/dati/lavoro/interna")?;
    check_offered_socket()?;
    check_own_files()?;
    check_parts("lavoro/parti.txt".as_ref())?;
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
    // Dove le librerie si cercano su x86-64.
    let mut folders = vec!["dati", "lib", "lib64", "programmi"];
    if cfg!(target_arch = "aarch64") {
        folders.remove(2);
    }
    assert_eq!(names("/")?, folders);
    env::set_current_dir("lavoro")?;
    assert_eq!(fs::read_dir("..")?.count(), names("/dati")?.len());
    assert!(fs::exists("interna/copia.txt")?);
    env::set_current_dir("/dati")?;

    check_errors();
    check_attributes();
    check_descriptors()?;
    map_files()?;

    // Più file di quanti un programma ne possa tenere aperti insieme: l'errore è quello di Linux.
    let files: Vec<_> = (0..1100).map(|_| File::open("lavoro/uno.txt")).collect();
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

/// Ciò che un programma sa di sé e dei propri file aperti.
fn check_descriptors() -> io::Result<()> {
    const STATFS: c_long = by_machine(137, 43);
    const PREADV2: c_long = by_machine(327, 286);
    const PWRITEV2: c_long = by_machine(328, 287);
    const CLOSE_RANGE: c_long = 436;
    const CONTROL: c_long = by_machine(72, 25);
    const GET_DESCRIPTOR: c_long = 1;
    const CURRENT: c_long = -1;

    let path = Path::new("/dati/lavoro/uno.txt");
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    let number = c_long::from(file.as_raw_fd());
    let link = format!("/proc/self/fd/{number}");
    assert_eq!(fs::read_link(&link)?, path);
    assert!(fs::symlink_metadata(&link)?.is_symlink());
    assert_eq!(fs::read(&link)?, b"UNO E");
    let link = format!("/proc/{}/fd/{number}", process::id());
    assert_eq!(fs::read(link)?, b"UNO E");
    let missing = fs::read_link("/proc/self/fd/900").unwrap_err();
    assert_eq!(missing.kind(), ErrorKind::NotFound);
    // Un flusso non ha un nome, ma si apre dallo stesso posto.
    let (mut reader, writer) = io::pipe()?;
    let link = format!("/dev/fd/{}", writer.as_raw_fd());
    let mut other = OpenOptions::new().write(true).open(link)?;
    other.write_all(b"ciao")?;
    drop((writer, other));
    let mut text = String::new();
    reader.read_to_string(&mut text)?;
    assert_eq!(text, "ciao");

    let mut text = [0_u8; 3];
    let list = [text.as_mut_ptr().expose_provenance(), text.len()];
    let list = list.as_ptr();
    // SAFETY: l'elenco indica `text`, con la sua lunghezza.
    unsafe {
        assert_eq!(
            syscall(PREADV2, number, list, 1_i64, 2_i64, 0_i64, 0_i64),
            3
        );
        for expected in [3, 2, 0] {
            let count = syscall(PREADV2, number, list, 1_i64, CURRENT, 0_i64, 0_i64);
            assert_eq!(count, expected);
        }
        assert_eq!(
            syscall(PWRITEV2, number, list, 1_i64, 0_i64, 0_i64, 0_i64),
            3
        );
    }
    // Le ultime due letture hanno dato « E», e la terza lettera è rimasta.
    assert_eq!(fs::read(path)?, b" EO E");
    file.write_all_at(b"UNO E", 0)?;

    // Linux guarda solo 32 bit di un descrittore.
    let wide = number | 0x7fff_0000_0000_0000;
    let copy = c_long::from(file.try_clone()?.into_raw_fd());
    let mut space = [0_u64; 15];
    // SAFETY: la seconda chiamata scrive in `space`, e la terza chiude solo una copia.
    unsafe {
        assert!(syscall(CONTROL, wide, GET_DESCRIPTOR, 0_i64) >= 0);
        assert_eq!(syscall(STATFS, c"/dati".as_ptr(), space.as_mut_ptr()), 0);
        assert_eq!(syscall(CLOSE_RANGE, copy, copy, 0_i64), 0);
        assert_eq!(syscall(CONTROL, copy, GET_DESCRIPTOR, 0_i64), -1);
    }
    assert_eq!(space[1], PAGE as u64);
    // Spazio totale e libero, in pagine.
    assert!(
        space[2] > space[3] && space[3] > 0,
        "spazio del disco: {space:?}"
    );

    // I dischi non hanno collegamenti. Uno verso ciò che non esiste è un appunto, e dura quanto il programma.
    use std::os::unix::fs::symlink;
    for result in [
        fs::hard_link(path, "lavoro/altro"),
        symlink(path, "lavoro/altro"),
    ] {
        assert_eq!(result.unwrap_err().kind(), ErrorKind::PermissionDenied);
    }
    // Chromium pretende che la sua cartella temporanea sia privata.
    assert_eq!(fs::metadata("lavoro")?.permissions().mode() & 0o777, 0o700);
    let link = "lavoro/blocco";
    symlink("nova-1", link)?;
    assert_eq!(fs::read_link(link)?.to_str(), Some("nova-1"));
    let again = symlink("nova-2", link).unwrap_err();
    assert_eq!(again.kind(), ErrorKind::AlreadyExists);
    assert!(fs::symlink_metadata(link)?.is_symlink());
    assert_eq!(fs::read(link).unwrap_err().kind(), ErrorKind::NotFound);
    let is_link = |entry: std::io::Result<fs::DirEntry>| entry.unwrap().file_name() == "blocco";
    assert!(fs::read_dir("lavoro")?.any(is_link));
    fs::remove_file(link)?;
    assert!(fs::symlink_metadata(link).is_err());

    let pages = fs::read_to_string("/proc/self/statm")?;
    let pages: Vec<u64> = pages
        .split_whitespace()
        .map(|word| word.parse().unwrap())
        .collect();
    assert!(pages.len() == 7 && pages[0] >= pages[1] && pages[1] > 0);
    let status = fs::read_to_string("/proc/self/stat")?;
    assert!(status.starts_with(&format!("{} (", process::id())));
    assert!(fs::write("/proc/self/statm", "0").is_err());
    // Un indirizzo dello stack sta in una delle parti che si possono modificare.
    let place = (&raw const status).addr();
    let map = fs::read_to_string("/proc/self/maps")?;
    let found = map.lines().find(|line| {
        let range = line
            .split(' ')
            .next()
            .and_then(|range| range.split_once('-'));
        let (start, end) = range.unwrap();
        let [start, end] = [start, end].map(|text| usize::from_str_radix(text, 16).unwrap());
        (start..end).contains(&place)
    });
    assert!(found.unwrap().contains(" rw-p "));
    let program = Command::new("/proc/self/exe").arg("codice").status()?;
    assert_eq!(program.code(), Some(7));
    Ok(())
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
    const LIST: c_long = by_machine(194, 11);
    const GET: c_long = by_machine(191, 8);
    const SET: c_long = by_machine(188, 5);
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
    // Le modifiche condivise non sono possibili: meglio un errore che dati persi. Chi può scrivere nel file con altre
    // chiamate non lo vedrebbe cambiare.
    assert_eq!(code(map(READ | WRITE, SHARED, 0)), 19);
    let writable = File::options()
        .read(true)
        .write(true)
        .open("lavoro/righe.txt")?;
    let place = writable.as_raw_fd();
    let shared = Pages::map(ptr::null_mut(), PAGE, READ, SHARED, place, 0);
    assert_eq!(code(shared), 19);
    assert_eq!(code(map(READ | WRITE | EXECUTE, PRIVATE, 0)), 13);
    assert_eq!(code(map(READ, PRIVATE, 100)), 22);
    Ok(())
}
