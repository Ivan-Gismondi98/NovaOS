//! Blocchi con cui programmi diversi si coordinano su un file.

use std::ffi::c_int;
use std::fs::{self, File, TryLockError};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::processes::command;

const ASK: c_int = 5;
const SET: c_int = 6;
const WAIT: c_int = 7;

const SHARED: i16 = 0;
const EXCLUSIVE: i16 = 1;
const FREE: i16 = 2;

/// Opzioni di apertura.
const CREATE: c_int = 0o100;
const NEW: c_int = 0o200;

const TRY_AGAIN: i32 = 11;
const BAD_FILE: i32 = 9;

/// `struct flock`.
#[repr(C)]
struct Part {
    kind: i16,
    base: i16,
    start: i64,
    length: i64,
    process: i32,
}

unsafe extern "C" {
    fn fcntl(file: c_int, command: c_int, ...) -> c_int;
}

/// Restituisce il tipo di blocco lasciato dal sistema nella richiesta.
fn lock(file: &File, action: c_int, kind: i16, start: i64, length: i64) -> io::Result<i16> {
    let mut part = Part {
        kind,
        base: 0,
        start,
        length,
        process: 0,
    };
    // SAFETY: la struttura è quella attesa e resta valida per tutta la chiamata.
    crate::done(unsafe { fcntl(file.as_raw_fd(), action, &raw mut part) })?;
    Ok(part.kind)
}

fn refusal<T: std::fmt::Debug>(result: io::Result<T>) -> Option<i32> {
    result.unwrap_err().raw_os_error()
}

fn open() -> io::Result<File> {
    File::options().read(true).write(true).open("bloccato")
}

/// Tiene bloccati i primi dieci byte, e poi il file intero, finché riceve una riga.
pub(crate) fn hold() -> io::Result<()> {
    let file = open()?;
    lock(&file, SET, EXCLUSIVE, 0, 10)?;
    file.lock()?;
    println!("bloccato");
    io::stdin().read_line(&mut String::new())?;
    Ok(())
}

pub(crate) fn check() -> io::Result<()> {
    // Un file si può creare anche per leggerlo soltanto.
    let mut options = File::options();
    options.read(true).custom_flags(CREATE);
    let mut empty = options.open("bloccato")?;
    assert_eq!(
        empty.write(b"no").unwrap_err().raw_os_error(),
        Some(BAD_FILE)
    );
    options.custom_flags(CREATE | NEW);
    let error = options.open("bloccato").unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    fs::write("bloccato", "contenuto")?;
    let mut text = String::new();
    empty.read_to_string(&mut text)?;
    assert_eq!(text, "contenuto");
    drop(empty);
    let file = open()?;
    let mut child = command("blocca")?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line)?;
    assert_eq!(line, "bloccato\n");

    assert_eq!(refusal(lock(&file, SET, SHARED, 5, 1)), Some(TRY_AGAIN));
    assert_eq!(lock(&file, ASK, SHARED, 5, 0)?, EXCLUSIVE);
    assert_eq!(lock(&file, ASK, EXCLUSIVE, 10, 0)?, FREE);
    lock(&file, SET, EXCLUSIVE, 10, 0)?;
    assert!(matches!(file.try_lock(), Err(TryLockError::WouldBlock)));
    // È solo un avviso.
    let mut text = String::new();
    (&file).read_to_string(&mut text)?;
    assert_eq!(text, "contenuto");

    // Il blocco arriva quando l'altro programma finisce.
    let start = Instant::now();
    let waiter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        input.write_all(b"\n")
    });
    lock(&file, WAIT, EXCLUSIVE, 0, 10)?;
    assert!(start.elapsed() >= Duration::from_millis(200));
    file.lock()?;
    waiter.join().unwrap()?;
    assert!(child.wait()?.success());

    // Un altro file aperto dallo stesso programma: vale solo il blocco intero.
    let other = open()?;
    lock(&other, SET, EXCLUSIVE, 0, 0)?;
    assert!(matches!(
        other.try_lock_shared(),
        Err(TryLockError::WouldBlock)
    ));
    file.unlock()?;
    other.lock_shared()?;
    file.lock_shared()?;
    let reader = File::open("bloccato")?;
    assert_eq!(refusal(lock(&reader, SET, EXCLUSIVE, 0, 1)), Some(BAD_FILE));
    fs::remove_file("bloccato")?;
    println!("Blocchi provati");
    Ok(())
}
