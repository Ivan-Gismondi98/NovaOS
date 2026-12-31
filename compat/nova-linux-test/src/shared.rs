//! Programmi che collaborano: messaggi con file allegati, memoria in comune e attese tra processi.

use std::ffi::{c_int, c_long, c_void};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs, process, ptr};

use crate::processes::{fork, wait_for};
use crate::window::{Message, Part, recvmsg, sendmsg};
use crate::{EXECUTE, PAGE, Pages, READ, WRITE, by_machine, code, done, memfd_create, syscall};

const SHARED: c_int = 1;
const SHARED_ANONYMOUS: c_int = 0x21;

const STREAM: c_int = 1;
const MESSAGES: c_int = 2;
pub(crate) const PACKETS: c_int = 5;

const PEEK: c_int = 2;
const TRUNCATED: c_int = 0x20;
const NO_WAIT: c_int = 0x40;
const NO_SIGNAL: c_int = 0x4000;

const TRY_AGAIN: i32 = 11;
const PIPE: i32 = 32;
const REFUSED: i32 = 111;
const NOT_FOUND: i32 = 2;

unsafe extern "C" {
    fn socketpair(family: c_int, kind: c_int, protocol: c_int, files: *mut c_int) -> c_int;
    fn send(file: c_int, data: *const c_void, length: usize, flags: c_int) -> isize;
    fn recv(file: c_int, data: *mut c_void, length: usize, flags: c_int) -> isize;
    fn shutdown(file: c_int, how: c_int) -> c_int;
    fn setsockopt(file: c_int, level: c_int, name: c_int, value: *const c_void, size: u32)
    -> c_int;
    fn getsockopt(
        file: c_int,
        level: c_int,
        name: c_int,
        value: *mut c_void,
        size: *mut u32,
    ) -> c_int;
    pub(crate) fn poll(list: *mut Poll, count: usize, timeout: c_int) -> c_int;
}

#[repr(C)]
pub(crate) struct Poll {
    pub(crate) file: c_int,
    pub(crate) wanted: i16,
    pub(crate) ready: i16,
}

pub(crate) struct Socket(OwnedFd);

fn count(result: isize) -> io::Result<usize> {
    usize::try_from(result).map_err(|_| io::Error::last_os_error())
}

impl Socket {
    pub(crate) fn pair(kind: c_int) -> io::Result<[Self; 2]> {
        let mut files = [0; 2];
        // SAFETY: scrive due numeri, di file che non sono di nessun altro.
        done(unsafe { socketpair(1, kind, 0, files.as_mut_ptr()) })?;
        // SAFETY: come sopra.
        Ok(files.map(|file| Self(unsafe { OwnedFd::from_raw_fd(file) })))
    }

    fn number(&self) -> RawFd {
        self.0.as_raw_fd()
    }

    fn send(&self, data: &[u8], flags: c_int) -> io::Result<usize> {
        // SAFETY: legge solo `data`.
        count(unsafe {
            send(
                self.number(),
                data.as_ptr().cast(),
                data.len(),
                flags | NO_SIGNAL,
            )
        })
    }

    /// Al massimo `limit` byte.
    pub(crate) fn receive(&self, limit: usize, flags: c_int) -> io::Result<Vec<u8>> {
        let mut data = vec![0; limit];
        // SAFETY: scrive solo in `data`.
        let length = count(unsafe { recv(self.number(), data.as_mut_ptr().cast(), limit, flags) })?;
        data.truncate(length);
        Ok(data)
    }

    pub(crate) fn send_files(&self, data: &[u8], files: &[RawFd]) -> io::Result<usize> {
        let mut control = [0_u64; 8];
        control[0] = 16 + 4 * files.len() as u64;
        control[1] = 1 << 32 | 1;
        for (index, file) in files.iter().enumerate() {
            control[2 + index / 2] |= u64::from(*file as u32) << (32 * (index % 2));
        }
        let mut part = Part {
            address: data.as_ptr().cast_mut().cast(),
            length: data.len(),
        };
        let header = Message {
            name: ptr::null_mut(),
            name_length: 0,
            parts: &raw mut part,
            count: 1,
            control: control.as_mut_ptr().cast(),
            control_length: (control[0] as usize).next_multiple_of(8),
            options: 0,
        };
        // SAFETY: legge solo ciò che indica `header`.
        count(unsafe { sendmsg(self.number(), &raw const header, NO_SIGNAL) })
    }

    /// Byte, file, mittente e opzioni. I byte vanno in due parti.
    pub(crate) fn receive_files(&self) -> io::Result<(Vec<u8>, Vec<File>, u32, c_int)> {
        let mut data = [0; 16];
        let (first, second) = data.split_at_mut(3);
        let mut parts = [first, second].map(|part| Part {
            address: part.as_mut_ptr().cast(),
            length: part.len(),
        });
        let mut control = [0_u64; 16];
        let mut header = Message {
            name: ptr::null_mut(),
            name_length: 0,
            parts: parts.as_mut_ptr(),
            count: 2,
            control: control.as_mut_ptr().cast(),
            control_length: size_of_val(&control),
            options: 0,
        };
        // SAFETY: scrive solo dove indica `header`.
        let length = count(unsafe { recvmsg(self.number(), &raw mut header, 0) })?;
        let (mut files, mut sender) = (Vec::new(), 0);
        let mut rest = &control[..header.control_length.div_ceil(8)];
        while let [size, kind, content @ ..] = rest {
            let numbers = (*size as usize - 16) / 4;
            let number = |index: usize| (content[index / 2] >> (32 * (index % 2))) as u32;
            match *kind >> 32 {
                1 => files.extend((0..numbers).map(|index| {
                    // SAFETY: il sistema lo ha appena creato per questo processo.
                    unsafe { File::from_raw_fd(number(index).cast_signed()) }
                })),
                2 => sender = number(0),
                kind => panic!("dati sconosciuti: {kind}"),
            }
            rest = &rest[(*size as usize).div_ceil(8)..];
        }
        Ok((
            data[..length].to_vec(),
            files,
            sender,
            header.options as c_int,
        ))
    }

    pub(crate) fn set(&self, name: c_int, value: &[u64]) -> io::Result<()> {
        let size = size_of_val(value) as u32;
        // SAFETY: legge solo `value`.
        done(unsafe { setsockopt(self.number(), 1, name, value.as_ptr().cast(), size) })
    }

    /// Eventi già veri tra quelli per leggere e scrivere, e quelli di chiusura.
    fn events(&self) -> io::Result<i16> {
        let mut list = Poll {
            file: self.number(),
            wanted: 1 | 4 | 0x2000,
            ready: 0,
        };
        // SAFETY: `list` ha un solo elemento.
        count(unsafe { poll(&raw mut list, 1, 0) } as isize)?;
        Ok(list.ready)
    }
}

pub(crate) fn check() -> io::Result<()> {
    check_fixed()?;
    check_stream()?;
    check_messages()?;
    check_files()?;
    check_inherited()?;
    check_waits()?;
    check_names()?;
    println!("Programmi che collaborano provati");
    Ok(())
}

/// Un nuovo programma che ha ricevuto un file all'avvio, o il nome di una presa.
pub(crate) fn act(file: &str) -> io::Result<ExitCode> {
    if file.starts_with('/') {
        return reply_to(file).map(|()| ExitCode::SUCCESS);
    }
    // SAFETY: chi ha avviato questo programma glielo ha lasciato apposta.
    let mut file = unsafe { File::from_raw_fd(file.parse().unwrap()) };
    let mut text = String::new();
    file.seek(SeekFrom::Start(0))?;
    file.read_to_string(&mut text)?;
    write!(file, ", poi {text}")?;
    Ok(ExitCode::SUCCESS)
}

fn check_stream() -> io::Result<()> {
    let [near, far] = Socket::pair(STREAM)?;
    assert_eq!(code(far.receive(4, NO_WAIT)), TRY_AGAIN);
    assert_eq!((near.events()?, near.send(b"flusso", 0)?), (4, 6));
    assert_eq!(far.receive(3, PEEK)?, b"flu");
    assert_eq!(
        (far.receive(4, 0)?, far.receive(4, 0)?),
        (b"flus".to_vec(), b"so".to_vec())
    );
    // Attesa con una fine.
    far.set(20, &[0, 50_000])?;
    let start = Instant::now();
    assert_eq!(code(far.receive(1, 0)), TRY_AGAIN);
    assert!(start.elapsed() >= Duration::from_millis(50));

    // Si chiude un verso per volta.
    near.send(b"fine", 0)?;
    // SAFETY: riguarda solo questa presa.
    done(unsafe { shutdown(near.number(), 1) })?;
    assert_eq!(code(near.send(b"x", 0)), PIPE);
    assert_eq!(
        (far.receive(9, 0)?, far.receive(9, 0)?),
        (b"fine".to_vec(), vec![])
    );
    assert_eq!(far.events()?, 1 | 4 | 0x2000);
    far.send(b"ancora", 0)?;
    assert_eq!(near.receive(9, 0)?, b"ancora");
    drop(far);
    assert_eq!((near.receive(9, 0)?, near.events()? & 0x10), (vec![], 0x10));
    Ok(())
}

fn check_messages() -> io::Result<()> {
    for kind in [MESSAGES, PACKETS] {
        let [near, far] = Socket::pair(kind)?;
        for message in [&b"uno"[..], b"due e tre", b"quattro"] {
            assert_eq!(near.send(message, 0)?, message.len());
        }
        assert_eq!(far.receive(9, 0)?, b"uno");
        // Ciò che non ha trovato posto va perso.
        let mut short = [0; 3];
        // SAFETY: scrive solo in `short`.
        let whole = unsafe { recv(far.number(), short.as_mut_ptr().cast(), 3, TRUNCATED) };
        assert_eq!((whole, &short), (9, b"due"));
        assert_eq!(far.receive(9, 0)?, b"quattro");
        near.send(&[5; 20], 0)?;
        let (data, files, _, flags) = far.receive_files()?;
        assert_eq!((data, files.len(), flags), (vec![5; 16], 0, TRUNCATED));
    }
    let [near, _far] = Socket::pair(PACKETS)?;
    let (mut value, mut size) = ([0_u32; 3], 12);
    // SAFETY: scrive al massimo 12 byte.
    done(unsafe {
        getsockopt(
            near.number(),
            1,
            17,
            value.as_mut_ptr().cast(),
            &raw mut size,
        )
    })?;
    assert_eq!((value[0], size), (process::id(), 12));
    assert_eq!(code(Socket::pair(9)), 94);
    Ok(())
}

fn memory(length: usize) -> io::Result<File> {
    // SAFETY: il nome termina con uno zero, e il file non è di nessun altro.
    let file = unsafe {
        let file = memfd_create(c"comune".as_ptr(), 0);
        done(file.min(0))?;
        File::from_raw_fd(file)
    };
    file.set_len(length as u64)?;
    Ok(file)
}

pub(crate) fn show(file: &File, position: usize, length: usize) -> io::Result<Pages> {
    let number = file.as_raw_fd();
    Pages::map(
        ptr::null_mut(),
        length,
        READ | WRITE,
        SHARED,
        number,
        position,
    )
}

/// Un altro processo invia memoria, una presa e un flusso, che si usano da entrambe le parti.
fn check_files() -> io::Result<()> {
    let [near, far] = Socket::pair(PACKETS)?;
    near.set(16, &[1])?;
    // SAFETY: qui il programma ha un solo thread.
    let child = unsafe { fork() };
    if child == 0 {
        drop(near);
        let mut file = memory(3 * PAGE).unwrap();
        file.write_all(b"dal figlio").unwrap();
        let mut pages = show(&file, PAGE, PAGE).unwrap();
        let [mine, other] = Socket::pair(STREAM).unwrap();
        let (mut reader, writer) = io::pipe().unwrap();
        far.send_files(
            b"tre file",
            &[file.as_raw_fd(), other.number(), writer.as_raw_fd()],
        )
        .unwrap();
        drop((other, writer));
        // La risposta arriva nella presa inviata, dopo la modifica della memoria.
        assert_eq!(mine.receive(9, 0).unwrap(), b"visto");
        assert_eq!(pages.content()[7], 70);
        pages.content()[8] = 80;
        assert_eq!(file.metadata().unwrap().len(), 5 * PAGE as u64);
        mine.send(b"anche io", 0).unwrap();
        let mut text = String::new();
        reader.read_to_string(&mut text).unwrap();
        assert_eq!(text, "nel flusso");
        process::exit(23);
    }
    assert!(child > 0, "{}", io::Error::last_os_error());
    drop(far);
    let (data, files, sender, flags) = near.receive_files()?;
    assert_eq!(
        (&data[..], sender, flags),
        (&b"tre file"[..], child as u32, 0)
    );
    let [file, socket, mut writer]: [File; 3] = files.try_into().unwrap();
    let socket = Socket(socket.into());
    let mut start = [0; 10];
    std::os::unix::fs::FileExt::read_exact_at(&file, &mut start, 0)?;
    assert_eq!(&start, b"dal figlio");
    let mut pages = show(&file, PAGE, PAGE)?;
    pages.content()[7] = 70;
    file.set_len(5 * PAGE as u64)?;
    socket.send(b"visto", 0)?;
    assert_eq!(
        (socket.receive(9, 0)?, pages.content()[8]),
        (b"anche io".to_vec(), 80)
    );
    writer.write_all(b"nel flusso")?;
    drop(writer);
    assert_eq!(wait_for(child), 23);
    assert_eq!(near.receive(9, 0)?, b"");
    Ok(())
}

/// Un file in memoria resta lo stesso nella copia di un processo e in un programma avviato.
fn check_inherited() -> io::Result<()> {
    let mut file = memory(PAGE)?;
    let mut pages = show(&file, 0, PAGE)?;
    let mut alone = Pages::new(PAGE, READ | WRITE)?;
    // SAFETY: come sopra.
    let child = unsafe { fork() };
    if child == 0 {
        pages.content()[..5].copy_from_slice(b"copia");
        alone.content()[0] = 1;
        file.set_len(5).unwrap();
        // Si può ancora togliere, e il resto non cambia.
        drop(pages);
        process::exit(0);
    }
    assert_eq!((wait_for(child), alone.content()[0]), (0, 0));
    assert_eq!(
        (&pages.content()[..6], file.metadata()?.len()),
        (&b"copia\0"[..], 5)
    );
    let number = file.as_raw_fd().to_string();
    let status = Command::new(env::current_exe()?)
        .args(["comune", &number])
        .status()?;
    assert!(status.success());
    let mut text = String::new();
    file.seek(SeekFrom::Start(0))?;
    file.read_to_string(&mut text)?;
    assert_eq!(text, "copia, poi copia");
    Ok(())
}

/// Si collega a una presa e completa ciò che riceve.
fn reply_to(name: &str) -> io::Result<()> {
    let mut stream = UnixStream::connect(name)?;
    let mut question = [0; 7];
    stream.read_exact(&mut question)?;
    stream.write_all(&question)?;
    stream.write_all(b" risposta")
}

/// Un processo raggiunge con il suo nome la presa di chi lo ha avviato.
fn check_names() -> io::Result<()> {
    let name = env::current_dir()?.join(format!("presa-{}", process::id()));
    let listener = UnixListener::bind(&name)?;
    let ask = |mut stream: UnixStream| {
        stream.write_all(b"domanda")?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        assert_eq!(answer, "domanda risposta");
        io::Result::Ok(())
    };

    listener.set_nonblocking(true)?;
    assert_eq!(code(listener.accept()), TRY_AGAIN);
    // SAFETY: come sopra.
    let child = unsafe { fork() };
    if child == 0 {
        reply_to(name.to_str().unwrap()).unwrap();
        process::exit(0);
    }
    let mut list = Poll {
        file: listener.as_raw_fd(),
        wanted: 1,
        ready: 0,
    };
    // SAFETY: `list` ha un solo elemento.
    count(unsafe { poll(&raw mut list, 1, 30_000) } as isize)?;
    assert_eq!(list.ready, 1);
    ask(listener.accept()?.0)?;
    assert_eq!(wait_for(child), 0);

    // Due collegamenti insieme, mentre l'altro programma si avvia.
    listener.set_nonblocking(false)?;
    let start = || {
        Command::new(env::current_exe()?)
            .arg("comune")
            .arg(&name)
            .spawn()
    };
    let mut children = [start()?, start()?];
    let first = listener.accept()?.0;
    let second = listener.accept()?.0;
    ask(second)?;
    ask(first)?;
    for child in &mut children {
        assert!(child.wait()?.success());
    }

    drop(listener);
    assert_eq!(code(UnixStream::connect(&name)), REFUSED);
    fs::remove_file(&name)?;
    assert_eq!(code(UnixStream::connect(&name)), NOT_FOUND);
    Ok(())
}

const FUTEX: c_long = by_machine(202, 98);
const WAKE: c_int = 1;

fn wait_while(value: &AtomicU32, old: u32, limit: Option<Duration>) -> i32 {
    let time = limit.map(|limit| [limit.as_secs(), limit.subsec_nanos().into()]);
    let time = time.as_ref().map_or(ptr::null(), ptr::from_ref);
    // SAFETY: il numero e il tempo esistono per tutta l'attesa.
    match unsafe { syscall(FUTEX, value.as_ptr(), 0, old, time) } {
        0 => 0,
        _ => io::Error::last_os_error().raw_os_error().unwrap_or(-1),
    }
}

/// Due processi si danno il turno in memoria comune, senza file.
fn check_waits() -> io::Result<()> {
    const TURNS: u32 = 400;
    const TIMED_OUT: i32 = 110;
    let null = ptr::null_mut();
    let pages = Pages::map(null, PAGE, READ | WRITE, SHARED_ANONYMOUS, -1, 0)?;
    // SAFETY: la memoria è allineata, vale zero e resta fino alla fine; tutti la usano solo così.
    let turn: &AtomicU32 = unsafe { &*pages.0.cast() };
    let play = |odd: u32| {
        for step in (odd..TURNS).step_by(2) {
            loop {
                let now = turn.load(Ordering::Acquire);
                if now == step {
                    break;
                }
                wait_while(turn, now, None);
            }
            turn.store(step + 1, Ordering::Release);
            // SAFETY: il numero esiste.
            unsafe { syscall(FUTEX, turn.as_ptr(), WAKE, 1) };
        }
    };
    // SAFETY: come sopra.
    let child = unsafe { fork() };
    if child == 0 {
        play(1);
        process::exit(6);
    }
    play(0);
    assert_eq!((wait_for(child), turn.load(Ordering::Acquire)), (6, TURNS));
    let limit = Some(Duration::from_millis(250));
    let start = Instant::now();
    assert_eq!(wait_while(turn, TURNS, limit), TIMED_OUT);
    assert!(start.elapsed() >= Duration::from_millis(250));
    assert_eq!(wait_while(turn, 0, None), TRY_AGAIN);
    Ok(())
}

/// Un file che nessuno può modificare: chi ne cambia una parte in memoria cambia solo la propria copia.
fn check_fixed() -> io::Result<()> {
    let file = File::open("/proc/self/exe")?;
    let length = file.metadata()?.len() as usize / PAGE * PAGE;
    let mut content = vec![0; length];
    (&file).read_exact(&mut content)?;
    let map = |protection| Pages::map(ptr::null_mut(), length, protection, 2, file.as_raw_fd(), 0);
    let mut changed = map(READ | EXECUTE)?;
    let mut other = map(READ)?;
    changed.protect(0..length, READ)?;
    assert!(*changed.content() == content && *other.content() == content);

    changed.protect(2 * PAGE..4 * PAGE, READ | WRITE)?;
    changed.content()[3 * PAGE] ^= 0xff;
    // SAFETY: il processo nuovo controlla la propria memoria e termina.
    let child = unsafe { fork() };
    let mut expected = content.clone();
    expected[3 * PAGE] ^= 0xff;
    if child == 0 {
        changed.protect(4 * PAGE..5 * PAGE, READ | WRITE).unwrap();
        changed.content()[4 * PAGE] ^= 0xff;
        expected[4 * PAGE] ^= 0xff;
        let is_right = *changed.content() == expected && *other.content() == content;
        process::exit(if is_right { 8 } else { 1 });
    }
    assert_eq!(wait_for(child), 8);
    assert!(*changed.content() == expected && *other.content() == content);
    Ok(())
}
