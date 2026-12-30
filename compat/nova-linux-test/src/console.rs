//! Un terminale creato dal programma, come fa un editor per la shell che mostra.

use std::ffi::{c_char, c_int, c_ulong, c_void};
use std::fs::File;
use std::io::{self, IsTerminal, Read, Write};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{self, ExitCode};

use crate::processes::{command, wait_for};

const SET_SIZE: c_ulong = 0x5414;
const GET_SIZE: c_ulong = 0x5413;

#[repr(C)]
#[derive(Default, Debug, PartialEq, Eq)]
struct Size {
    rows: u16,
    columns: u16,
    pixels: [u16; 2],
}

unsafe extern "C" {
    fn forkpty(
        master: *mut c_int,
        name: *mut c_char,
        settings: *const c_void,
        size: *const Size,
    ) -> c_int;
    fn ioctl(file: c_int, request: c_ulong, ...) -> c_int;
    fn tcgetpgrp(file: c_int) -> c_int;
    fn getpgrp() -> c_int;
}

/// Ciò che fa il programma nel terminale: descrive ciò che vede, risponde a una riga, poi attende.
pub(crate) fn act() -> io::Result<ExitCode> {
    let mut size = Size::default();
    // SAFETY: la prima chiamata scrive solo la dimensione, le altre nulla.
    let (result, foreground, group) =
        unsafe { (ioctl(0, GET_SIZE, &raw mut size), tcgetpgrp(0), getpgrp()) };
    assert_eq!(result, 0);
    let is_leader = foreground == group && group == process::id() as c_int;
    let is_terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    println!("{} {} {is_leader} {is_terminal}", size.rows, size.columns);
    let mut line = String::new();
    // Il terminale si raggiunge anche con il suo nome.
    io::BufRead::read_line(&mut io::BufReader::new(File::open("/dev/tty")?), &mut line)?;
    println!("letto {}", line.trim());
    // SAFETY: come sopra.
    unsafe { ioctl(0, GET_SIZE, &raw mut size) };
    println!("{} {}", size.rows, size.columns);
    loop {
        std::thread::park();
    }
}

/// Legge fino a trovare `wanted`.
fn read_to(terminal: &mut File, wanted: &str) -> io::Result<String> {
    let mut text = String::new();
    while !text.contains(wanted) {
        let mut buffer = [0; 256];
        let count = terminal.read(&mut buffer)?;
        text.push_str(&String::from_utf8_lossy(&buffer[..count]));
    }
    Ok(text)
}

fn open(size: &Size) -> io::Result<(File, c_int)> {
    let mut master = -1;
    // SAFETY: scrive solo il descrittore. Il programma ha un solo thread.
    let child = unsafe {
        forkpty(
            &raw mut master,
            std::ptr::null_mut(),
            std::ptr::null(),
            size,
        )
    };
    if child == 0 {
        let error = command("terminale").map(|mut command| command.exec());
        eprintln!("{error:?}");
        process::exit(1);
    }
    if child < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: il descrittore è appena stato aperto, e non lo usa nessun altro.
    let master = File::from(unsafe { OwnedFd::from_raw_fd(master) });
    Ok((master, child))
}

pub(crate) fn check() -> io::Result<()> {
    use std::os::fd::AsRawFd;

    let size = |rows, columns| Size {
        rows,
        columns,
        pixels: [0; 2],
    };
    let (mut terminal, child) = open(&size(30, 90))?;
    // Il secondo non disturba il primo.
    let (mut other, second) = open(&size(10, 20))?;
    read_to(&mut other, "10 20 true true\r\n")?;
    read_to(&mut terminal, "30 90 true true\r\n")?;
    let mut new = size(40, 100);
    // SAFETY: legge solo la dimensione.
    let result = unsafe { ioctl(terminal.as_raw_fd(), SET_SIZE, &raw mut new) };
    assert_eq!(result, 0);
    terminal.write_all(b"cias\x7fo\r")?;
    let text = read_to(&mut terminal, "40 100\r\n")?;
    assert!(text.ends_with("letto ciao\r\n40 100\r\n"), "{text:?}");
    terminal.write_all(b"\x03")?;
    read_to(&mut terminal, "^C")?;
    // Interrotto da un segnale, quindi senza un codice; poi il terminale non ha più nessuno.
    assert_eq!(wait_for(child), -1);
    let end = loop {
        match terminal.read(&mut [0; 16]) {
            Ok(0) => break None,
            Ok(_) => {}
            Err(error) => break error.raw_os_error(),
        }
    };
    assert_eq!(end, Some(5));
    // Chiudere il terminale avvisa chi lo usa.
    drop(other);
    assert_eq!(wait_for(second), -1);
    println!("Terminale provato");
    Ok(())
}
