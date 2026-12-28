//! Suono con l'interfaccia OSS. Ciò che esce è controllato da `tools/nova-dev`, `sound.rs`: i brani vanno cambiati
//! insieme.

use std::ffi::{c_int, c_ulong};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::thread;
use std::time::Duration;

use super::{ACCESS, BAD_FILE, INVALID};

const PATH: &str = "/dev/dsp";
const NO_WAIT: c_int = 0o4000;
const WOULD_BLOCK: i32 = 11;

const RATE: c_ulong = 0xc004_5002;
const FORMAT: c_ulong = 0xc004_5005;
const CHANNELS: c_ulong = 0xc004_5006;
const FORMATS: c_ulong = 0x8004_500b;
const BLOCKS: c_ulong = 0xc004_500a;
const POSITION: c_ulong = 0x800c_5012;
const RESET: c_ulong = 0x5000;
const SPACE: c_ulong = 0x8010_500c;
const DELAY: c_ulong = 0x8004_5017;
const SYNC: c_ulong = 0x5001;

const BYTE: c_int = 8;
const SHORT: c_int = 0x10;
const LONG: c_int = 0x1000;

unsafe extern "C" {
    fn ioctl(file: c_int, request: c_ulong, ...) -> c_int;
}

fn ask<const COUNT: usize>(
    file: &File,
    request: c_ulong,
    mut values: [c_int; COUNT],
) -> io::Result<[c_int; COUNT]> {
    // SAFETY: ogni richiesta usata qui scrive al massimo `COUNT` numeri.
    let result = unsafe { ioctl(file.as_raw_fd(), request, values.as_mut_ptr()) };
    if result == 0 {
        Ok(values)
    } else {
        Err(io::Error::last_os_error())
    }
}

fn open(options: c_int) -> io::Result<File> {
    let mut open = OpenOptions::new();
    open.write(true).custom_flags(options).open(PATH)
}

/// Primo brano: 48000 campioni al secondo su due canali.
pub(crate) fn first() -> impl Iterator<Item = u8> {
    (0..9600).flat_map(|index: i32| {
        let value = (index * 73 + 5) as i16 | 1;
        [value, value.wrapping_neg()]
            .into_iter()
            .flat_map(i16::to_le_bytes)
    })
}

/// Secondo brano, da convertire: mezzo secondo a 44100 campioni, su un canale. Non arriva al massimo, che il
/// servizio audio attenuerebbe.
fn second() -> impl Iterator<Item = u8> {
    (0..22_050).flat_map(|index: i32| ((index * 211) as i16 / 2).to_le_bytes())
}

/// Terzo brano, nel formato iniziale del dispositivo: lo suona `cat`.
fn third() -> impl Iterator<Item = u8> {
    (0..4000).map(|index: i32| (index * 3) as u8 / 2 + 64)
}

pub(crate) fn check() -> io::Result<()> {
    // Si unirebbe al primo brano il suono di avvio del sistema, che dura cinque secondi.
    thread::sleep(Duration::from_secs(6));
    let mut file = open(0)?;
    assert_eq!(ask(&file, FORMATS, [0])?, [BYTE | SHORT | LONG]);
    assert_eq!(ask(&file, FORMAT, [0])?, [BYTE]);
    // Un formato che non c'è diventa quello più comune.
    assert_eq!(ask(&file, FORMAT, [0x20])?, [SHORT]);
    assert_eq!(ask(&file, CHANNELS, [6])?, [2]);
    assert_eq!(ask(&file, RATE, [48_000])?, [48_000]);
    let [blocks, all, size, bytes] = ask(&file, SPACE, [0; 4])?;
    assert!(blocks == all && size > 0 && blocks * size <= bytes);
    // Un suono scartato prima che esca tutto.
    file.write_all(&[7; 10_000])?;
    ask(&file, RESET, [])?;
    assert_eq!(ask(&file, DELAY, [0])?, [0]);
    let sound: Vec<u8> = first().collect();
    // Non coincide con i blocchi né con i campioni.
    for part in sound.chunks(4999) {
        file.write_all(part)?;
    }
    let [delay] = ask(&file, DELAY, [0])?;
    // Oltre allo spazio, un periodo non ancora completo.
    assert!(delay > 0 && delay < bytes + 2 * size, "ritardo {delay}");
    ask(&file, SYNC, [])?;
    assert_eq!(ask(&file, DELAY, [0])?, [0]);
    let [position, _, offset] = ask(&file, POSITION, [0; 3])?;
    let length = sound.len() as c_int;
    assert_eq!((position, offset), (length, length % (all * size)));
    let wrong = file.read(&mut [0; 4]).unwrap_err();
    assert_eq!(wrong.raw_os_error(), Some(BAD_FILE));
    let wrong = ask(&file, 0xc004_50ff, [0]).unwrap_err();
    assert_eq!(wrong.raw_os_error(), Some(INVALID));

    ask(&file, CHANNELS, [1])?;
    assert_eq!(ask(&file, RATE, [44_100])?, [44_100]);
    file.write_all(&second().collect::<Vec<_>>())?;
    // La fine esce anche se il programma chiude subito.
    drop(file);
    println!("Suono provato");

    let mut file = open(NO_WAIT)?;
    let mut written = 0;
    let error = loop {
        match file.write(&[0x80; 100]) {
            Ok(count) => written += count,
            Err(error) => break error,
        }
        assert!(written < 1 << 20, "spazio senza fine");
    };
    assert_eq!(error.raw_os_error(), Some(WOULD_BLOCK));
    let [_, _, _, free] = ask(&file, SPACE, [0; 4])?;
    assert!(free < 400, "spazio libero {free}");
    // Pochi blocchi piccoli, per chi vuole poco ritardo.
    ask(&file, RESET, [])?;
    ask(&file, BLOCKS, [4 << 16 | 8])?;
    let [_, _, size, less] = ask(&file, SPACE, [0; 4])?;
    assert!(size == 256 && less * 8 < length, "spazio {less}");
    drop(file);

    let denied = File::open(PATH).unwrap_err();
    assert_eq!(denied.raw_os_error(), Some(ACCESS));
    println!("Microfono negato");
    // Le suonano gli altri programmi. In quella a 24 bit il primo byte di ogni campione è zero.
    let precise = first().collect::<Vec<_>>();
    let precise = precise.chunks(2).flat_map(|value| [0, value[0], value[1]]);
    std::fs::write("nota24.raw", precise.collect::<Vec<_>>())?;
    std::fs::write("nota.raw", third().collect::<Vec<_>>())
}
