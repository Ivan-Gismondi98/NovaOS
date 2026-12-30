//! Notizie sui file che cambiano (`inotify`) e sveglie (`timerfd`).

use std::ffi::{CString, c_int, c_long};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{env, process};

use crate::shared::{Poll, poll};
use crate::{INVALID, by_machine, code, syscall};

const TRY_AGAIN: i32 = 11;
const NO_WAIT: c_int = 0o4000;

const MODIFIED: u32 = 0x2;
const WRITTEN: u32 = 0x8;
const MOVED_FROM: u32 = 0x40;
const MOVED_TO: u32 = 0x80;
const CREATED: u32 = 0x100;
const DELETED: u32 = 0x200;
const SELF_DELETED: u32 = 0x400;
const IGNORED: u32 = 0x8000;
const FOLDER: u32 = 0x4000_0000;

/// Un numero positivo, o l'errore.
fn number(result: c_long) -> io::Result<c_int> {
    let result = result as c_int;
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

fn wait(file: &File, time: c_int) -> io::Result<bool> {
    let mut list = Poll {
        file: file.as_raw_fd(),
        wanted: 1,
        ready: 0,
    };
    // SAFETY: `list` ha un solo elemento.
    number(unsafe { poll(&raw mut list, 1, time) }.into())?;
    Ok(list.ready == 1)
}

fn create(call: c_long, first: c_int, second: c_int) -> io::Result<File> {
    // SAFETY: le due chiamate ricevono solo numeri.
    let file = number(unsafe { syscall(call, first, second) })?;
    // SAFETY: il descrittore è nuovo.
    Ok(unsafe { File::from_raw_fd(file) })
}

pub(crate) fn check() -> io::Result<()> {
    check_timer()?;
    check_news()?;
    println!("Notizie e sveglie provate");
    Ok(())
}

fn check_timer() -> io::Result<()> {
    const CREATE: c_long = by_machine(283, 85);
    const SET: c_long = by_machine(286, 86);
    const GET: c_long = by_machine(287, 87);
    const MONOTONIC: c_int = 1;
    let mut timer = create(CREATE, MONOTONIC, NO_WAIT)?;
    let set = |options: c_int, interval: Duration, time: Duration| {
        let words = [interval, time].map(|time| [time.as_secs(), time.subsec_nanos().into()]);
        // SAFETY: legge i quattro numeri di `words`.
        number(unsafe { syscall(SET, timer.as_raw_fd(), options, words.as_ptr(), 0_usize) })
    };
    let mut count = [0; 8];
    assert_eq!(code((&timer).read(&mut count)), TRY_AGAIN);

    let start = Instant::now();
    set(0, Duration::from_millis(20), Duration::from_millis(50))?;
    assert!(wait(&timer, 10_000)?);
    assert!(start.elapsed() >= Duration::from_millis(50));
    while start.elapsed() < Duration::from_millis(90) {
        std::thread::sleep(Duration::from_millis(10));
    }
    (&timer).read_exact(&mut count)?;
    assert!(u64::from_le_bytes(count) >= 2, "{count:?}");
    let mut rest = [0_u64; 4];
    // SAFETY: scrive quattro numeri.
    number(unsafe { syscall(GET, timer.as_raw_fd(), rest.as_mut_ptr()) })?;
    assert_eq!(rest[..3], [0, 20_000_000, 0]);
    assert!((1..=20_000_000).contains(&rest[3]));

    // Un'ora già passata scatta subito, una volta sola.
    set(1, Duration::ZERO, Duration::from_nanos(1))?;
    assert!(wait(&timer, 10_000)?);
    timer.read_exact(&mut count)?;
    assert_eq!(u64::from_le_bytes(count), 1);
    assert!(!wait(&timer, 30)?);
    Ok(())
}

struct Watcher(File);

impl Watcher {
    fn add(&self, path: &Path, options: u32) -> io::Result<c_int> {
        const ADD: c_long = by_machine(254, 27);
        let path = CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: il percorso finisce con uno zero.
        number(unsafe { syscall(ADD, self.0.as_raw_fd(), path.as_ptr(), options) })
    }

    /// Attende le notizie indicate: numero, evento e nome. Altre in mezzo sono un errore.
    fn expect(&mut self, wanted: &[(c_int, u32, &str)]) -> io::Result<()> {
        let mut found = Vec::new();
        let mut moves = Vec::new();
        while found.len() < wanted.len() {
            assert!(wait(&self.0, 30_000)?, "{found:?}");
            let mut data = [0; 4096];
            let length = self.0.read(&mut data)?;
            let mut rest = &data[..length];
            while let Some((head, others)) = rest.split_first_chunk::<16>() {
                let words = head.as_chunks().0;
                let [watched, event, moved, length] =
                    [0, 1, 2, 3].map(|index| u32::from_le_bytes(words[index]));
                let (name, others) = others.split_at(length as usize);
                let name = String::from_utf8_lossy(name);
                let name = name.trim_end_matches('\0').to_string();
                if moved != 0 {
                    moves.push(moved);
                }
                let news = (watched.cast_signed(), event, name);
                // Su Linux una scrittura può arrivare in più notizie.
                if found.last() != Some(&news) {
                    found.push(news);
                }
                rest = others;
            }
        }
        let found: Vec<_> = (found.iter())
            .map(|(number, event, name)| (*number, *event, name.as_str()))
            .collect();
        assert_eq!(found, wanted);
        assert!(moves.windows(2).all(|pair| pair[0] == pair[1]));
        Ok(())
    }
}

fn check_news() -> io::Result<()> {
    const CREATE: c_long = by_machine(294, 26);
    const REMOVE: c_long = by_machine(255, 28);
    let root = env::current_dir()?.join(format!("notizie-{}", process::id()));
    fs::create_dir(&root)?;
    let mut watcher = Watcher(create(CREATE, NO_WAIT, 0)?);
    assert_eq!(code(watcher.0.read(&mut [0; 64])), TRY_AGAIN);
    assert_eq!(code(watcher.add(&root.join("manca"), CREATED)), 2);
    let folder = watcher.add(
        &root,
        CREATED | DELETED | MODIFIED | WRITTEN | MOVED_FROM | MOVED_TO,
    )?;

    let path = root.join("nota");
    fs::write(&path, "")?;
    watcher.expect(&[(folder, CREATED, "nota"), (folder, WRITTEN, "nota")])?;
    assert!(!wait(&watcher.0, 10)?);

    File::options()
        .append(true)
        .open(&path)?
        .write_all(b"testo")?;
    watcher.expect(&[(folder, MODIFIED, "nota"), (folder, WRITTEN, "nota")])?;

    // Lo stesso elenco si può cambiare.
    assert_eq!(
        watcher.add(&root, CREATED | DELETED | MOVED_FROM | MOVED_TO)?,
        folder
    );
    fs::rename(&path, root.join("altra"))?;
    watcher.expect(&[(folder, MOVED_FROM, "nota"), (folder, MOVED_TO, "altra")])?;

    fs::create_dir(root.join("interna"))?;
    watcher.expect(&[(folder, CREATED | FOLDER, "interna")])?;

    let file = watcher.add(&root.join("altra"), SELF_DELETED)?;
    assert_ne!(file, folder);
    // SAFETY: due numeri.
    number(unsafe { syscall(REMOVE, watcher.0.as_raw_fd(), folder) })?;
    watcher.expect(&[(folder, IGNORED, "")])?;
    fs::remove_file(root.join("altra"))?;
    watcher.expect(&[(file, SELF_DELETED, ""), (file, IGNORED, "")])?;
    // SAFETY: come sopra.
    let gone = number(unsafe { syscall(REMOVE, watcher.0.as_raw_fd(), file) });
    assert_eq!(code(gone), INVALID);
    fs::remove_dir_all(root)
}
