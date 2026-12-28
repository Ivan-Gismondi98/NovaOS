use std::fmt::Debug;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufRead, BufReader, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;

use crate::Result;

const LINES: usize = 20_000;

pub(crate) fn check() -> Result {
    fs::create_dir_all("lavoro/interna")?;
    // Una cartella che esiste già non è un errore.
    fs::create_dir_all("/dati/lavoro/interna")?;
    // La cartella concessa esiste già.
    fs::create_dir_all("/dati")?;
    expect(fs::create_dir("/dati"), ErrorKind::AlreadyExists);
    fs::write("lavoro/uno.txt", "uno")?;
    assert_eq!(
        fs::read_to_string("/dati/lavoro/interna/../uno.txt")?,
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

    let options = OpenOptions::new().append(true).open("lavoro/uno.txt");
    options?.write_all(b" e due")?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open("lavoro/uno.txt")?;
    file.seek(SeekFrom::End(-3))?;
    let mut end = String::new();
    file.read_to_string(&mut end)?;
    assert_eq!(end, "due");
    file.rewind()?;
    file.write_all(b"UNO")?;
    // Le copie condividono la posizione.
    assert_eq!(file.try_clone()?.stream_position()?, 3);
    file.set_len(5)?;

    // Un blocco vale per il file aperto, copie comprese, e finisce con l'ultima.
    let other = File::open("lavoro/uno.txt")?;
    file.lock()?;
    let copy = file.try_clone()?;
    copy.try_lock()?;
    assert!(matches!(
        other.try_lock_shared(),
        Err(TryLockError::WouldBlock)
    ));
    let waiter = std::thread::spawn(move || other.lock_shared().map(|()| other));
    std::thread::sleep(Duration::from_millis(60));
    assert!(!waiter.is_finished());
    copy.unlock()?;
    let other = waiter.join().map_err(|_| "attesa interrotta")??;
    assert!(matches!(file.try_lock(), Err(TryLockError::WouldBlock)));
    drop(other);
    file.try_lock()?;
    assert_eq!(file.metadata()?.len(), 5);
    drop(file);
    assert_eq!(fs::read("lavoro/uno.txt")?, b"UNO e");

    fs::copy("lavoro/uno.txt", "lavoro/copia.txt")?;
    fs::rename("lavoro/copia.txt", "lavoro/interna/copia.txt")?;
    assert!(!fs::exists("lavoro/copia.txt")?);
    let information = fs::metadata("lavoro/interna")?;
    assert!(information.is_dir() && information.modified().is_ok());
    assert_eq!(
        names("lavoro")?,
        ["interna", "righe.txt", "uno.txt"],
        "elenco errato"
    );
    // La radice non è su alcun disco: contiene solo le cartelle concesse.
    assert_eq!(names("/")?, ["dati", "programmi"]);

    expect(File::open("assente"), ErrorKind::NotFound);
    expect(fs::remove_dir("lavoro"), ErrorKind::DirectoryNotEmpty);
    expect(fs::read("lavoro"), ErrorKind::IsADirectory);
    expect(fs::read_dir("lavoro/uno.txt"), ErrorKind::NotADirectory);
    expect(File::create_new("lavoro/uno.txt"), ErrorKind::AlreadyExists);
    fs::remove_dir_all("lavoro")?;
    assert!(!fs::exists("lavoro")?);

    // Lo controlla tools/nova-dev con gli strumenti di Linux.
    fs::write("std.txt", "scritto con la libreria standard\n")?;
    Ok(())
}

/// Un programma non raggiunge ciò che non gli è stato concesso.
pub(crate) fn check_limits() -> Result {
    for path in ["/altro/segreto", "../segreto", "/dati/../../segreto"] {
        expect(fs::read(path), ErrorKind::PermissionDenied);
        expect(fs::write(path, "x"), ErrorKind::PermissionDenied);
        expect(fs::remove_file(path), ErrorKind::PermissionDenied);
    }
    // Sola lettura.
    assert!(!names("/programmi")?.is_empty());
    expect(
        fs::write("/programmi/nuovo", "x"),
        ErrorKind::PermissionDenied,
    );
    expect(
        fs::create_dir("/programmi/nuova"),
        ErrorKind::PermissionDenied,
    );
    expect(
        fs::rename("std.txt", "/programmi/std.txt"),
        ErrorKind::CrossesDevices,
    );
    Ok(())
}

fn names(path: impl AsRef<Path>) -> io::Result<Vec<String>> {
    let mut names = fs::read_dir(path)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

#[track_caller]
pub(crate) fn expect<T: Debug>(result: io::Result<T>, kind: ErrorKind) {
    match result {
        Ok(value) => panic!("riuscito invece di {kind:?}: {value:?}"),
        Err(error) => assert_eq!(error.kind(), kind, "{error}"),
    }
}
