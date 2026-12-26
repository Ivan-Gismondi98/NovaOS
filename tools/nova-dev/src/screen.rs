//! Controllo di ciò che mostrano gli schermi della macchina virtuale, mentre è accesa.
//!
//! QEMU salva ogni immagine in un file con un comando di `qmp`. Il collegamento VNC di ogni schermo, su un
//! socket locale, serve a cambiarne la dimensione e a ricevere il puntatore. Ogni cambiamento avvisa anche
//! `userland/nova-test-program`, `screen.rs`, che può proseguire: i valori comuni vanno cambiati insieme.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{fs, str};

use crate::Error;
use crate::qmp::{self, Qmp};

/// Nome della scheda per QEMU.
pub(crate) const CARD: &str = "schermo0";
const POLL_INTERVAL: Duration = Duration::from_millis(50);

const FIRST: Size = (1280, 800);
const LARGE: Size = (3840, 2160);
const SMALL: Size = (800, 600);
const LAST: Size = (1280, 720);
const SECOND: Size = (640, 480);
/// Zona aggiornata: inizio e dimensione.
const AREA: [u32; 4] = [100, 50, 300, 200];
const CURSOR_SIDE: u32 = 64;
const SPOT: Size = (3, 5);

/// Larghezza e altezza, o una posizione.
type Size = (u32, u32);

/// Punto di un'immagine di prova: blu, verde, rosso e un byte che lo schermo ignora.
fn pixel(image: u32, x: u32, y: u32) -> [u8; 4] {
    let value = x.wrapping_mul(0x01_0203) ^ y.wrapping_mul(0x03_0501);
    (value.wrapping_add(image.wrapping_mul(0x12_3457)) & 0xff_ffff | 0x5a00_0000).to_le_bytes()
}

/// Socket VNC di uno schermo, creato da QEMU.
pub(crate) fn path(directory: &Path, head: usize) -> PathBuf {
    directory.join(format!("schermo{head}.sock"))
}

/// File in cui QEMU annota ogni posizione del puntatore.
pub(crate) fn trace(directory: &Path) -> PathBuf {
    directory.join("puntatore.txt")
}

/// Controllo in corso, in un altro thread.
pub(crate) struct Check(JoinHandle<Result<(), String>>);

impl Check {
    /// Attende la fine, che segue quella di QEMU.
    pub(crate) fn finish(self) -> Result<(), String> {
        self.0
            .join()
            .unwrap_or_else(|_| Err("controllo interrotto".into()))
    }
}

pub(crate) fn start(directory: &Path, log: &Path, timeout: Duration) -> Check {
    let (directory, log) = (directory.to_owned(), log.to_owned());
    Check(thread::spawn(move || {
        let end = Instant::now() + timeout;
        check(&directory, &log, end).map_err(|error| error.to_string())
    }))
}

fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let wait = |message: &str| wait_for(log, message, end);
    wait("Prima immagine mostrata")?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    let mut viewer = Viewer::connect(&path(directory, 0))?;
    let mut expect = |head, size, expected: &dyn Fn(u32, u32) -> [u8; 4]| {
        let found = screenshot(&mut qmp, directory, head)?;
        compare(&found, size, expected)
    };

    expect(0, FIRST, &|x, y| pixel(1, x, y))?;
    viewer.resize(LARGE)?;
    wait("Immagine 4K mostrata")?;
    expect(0, LARGE, &|x, y| pixel(2, x, y))?;
    viewer.resize(SMALL)?;
    wait("Zona aggiornata")?;
    let mixed = |x, y| {
        let [left, top, width, height] = AREA;
        let is_new = (left..left + width).contains(&x) && (top..top + height).contains(&y);
        pixel(if is_new { 4 } else { 3 }, x, y)
    };
    expect(0, SMALL, &mixed)?;

    wait("Puntatore mostrato")?;
    let cursor = viewer.cursor(end)?;
    let side = CURSOR_SIDE;
    let is_expected = |(index, found): (usize, &[u8; 4])| {
        *found == pixel(7, index as u32 % side, index as u32 / side)
    };
    if (cursor.spot, cursor.size) != (SPOT, (side, side))
        || !cursor.pixels.iter().enumerate().all(is_expected)
    {
        return Err("puntatore errato".into());
    }
    // Il puntatore non fa parte dell'immagine.
    expect(0, SMALL, &mixed)?;
    viewer.resize((1024, 600))?;

    let mut second = Viewer::connect(&path(directory, 1))?;
    second.resize(SECOND)?;
    wait("Secondo schermo mostrato")?;
    expect(1, SECOND, &|x, y| pixel(5, x, y))?;
    expect(0, SMALL, &mixed)?;
    second.resize((700, 500))?;

    wait("Schermi lasciati")?;
    // QEMU mostra un avviso al posto dell'immagine, con le stesse dimensioni.
    let first = screenshot(&mut qmp, directory, 0)?;
    let other = screenshot(&mut qmp, directory, 1)?;
    if compare(&first, SMALL, &mixed).is_ok()
        || compare(&other, SECOND, &|x, y| pixel(5, x, y)).is_ok()
    {
        return Err("uno schermo non è stato spento".into());
    }
    check_positions(&fs::read_to_string(trace(directory))?)?;
    viewer.resize(LAST)?;
    wait("Driver dello schermo sostituito")?;
    let found = screenshot(&mut qmp, directory, 0)?;
    compare(&found, LAST, &|x, y| pixel(6, x, y))?;
    viewer.resize((1000, 700))?;
    // Chiudere il collegamento prima di QEMU potrebbe annullare l'ultima richiesta.
    viewer.wait_end();
    Ok(())
}

/// Il puntatore compare, si sposta, sparisce, ricompare e passa al secondo schermo, poi viene tolto.
fn check_positions(trace: &str) -> Result<(), Error> {
    const EXPECTED: [&str; 7] = [
        "scanout 0, x 10, y 20, update, res 0x1",
        "scanout 0, x 799, y 599, move, res 0x0",
        "scanout 0, x 799, y 599, update, res 0x0",
        "scanout 0, x 30, y 40, update, res 0x1",
        "scanout 0, x 30, y 40, update, res 0x0",
        "scanout 1, x 50, y 60, update, res 0x1",
        "scanout 1, x 50, y 60, update, res 0x0",
    ];
    let found: Vec<_> = trace
        .lines()
        .filter_map(|line| Some(&line[line.find("scanout")?..]))
        .collect();
    if found != EXPECTED {
        return Err(format!("posizioni del puntatore errate: {found:?}").into());
    }
    Ok(())
}

fn wait_for(log: &Path, message: &str, end: Instant) -> Result<(), Error> {
    loop {
        let output = fs::read(log).unwrap_or_default();
        if String::from_utf8_lossy(&output).contains(message) {
            return Ok(());
        }
        if Instant::now() >= end {
            return Err(format!("manca \"{message}\"").into());
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Immagine salvata da QEMU: tre byte per punto, rosso, verde e blu.
struct Screenshot {
    size: Size,
    pixels: Vec<u8>,
}

fn screenshot(qmp: &mut Qmp, directory: &Path, head: usize) -> Result<Screenshot, Error> {
    let file = directory.join("immagine.ppm");
    let name = file.to_str().filter(|name| !name.contains(['"', '\\']));
    let name = name.ok_or("il percorso non si può indicare a QEMU")?;
    qmp.ask(&format!(
        r#"{{"execute":"screendump","arguments":{{"filename":"{name}","device":"{CARD}","head":{head}}}}}"#
    ))?;
    let data = fs::read(&file)?;
    // Tipo, larghezza, altezza e valore massimo, ognuno seguito da un separatore.
    let mut parts = data.splitn(5, u8::is_ascii_whitespace);
    let mut next = || {
        let part = parts.next().ok_or("immagine di QEMU incompleta")?;
        Ok::<_, Error>(part)
    };
    let kind = next()?;
    let mut number = || Ok::<u32, Error>(str::from_utf8(next()?)?.parse()?);
    let (size, maximum) = ((number()?, number()?), number()?);
    let pixels = next()?.to_vec();
    if kind != b"P6" || maximum != 255 || pixels.len() != size.0 as usize * size.1 as usize * 3 {
        return Err("immagine di QEMU in un formato inatteso".into());
    }
    Ok(Screenshot { size, pixels })
}

fn compare(
    found: &Screenshot,
    size: Size,
    expected: &dyn Fn(u32, u32) -> [u8; 4],
) -> Result<(), Error> {
    if found.size != size {
        return Err(format!("dimensione {:?} invece di {size:?}", found.size).into());
    }
    let (pixels, _) = found.pixels.as_chunks();
    let wrong = |(index, found): &(usize, &[u8; 3])| {
        let [blue, green, red, _] = expected(*index as u32 % size.0, *index as u32 / size.0);
        **found != [red, green, blue]
    };
    let count = pixels.iter().enumerate().filter(wrong).count();
    if count > 0 {
        return Err(format!("{count} punti errati su {}", pixels.len()).into());
    }
    Ok(())
}

/// Puntatore ricevuto da QEMU.
struct Cursor {
    spot: Size,
    size: Size,
    pixels: Vec<[u8; 4]>,
}

/// Collegamento VNC a uno schermo. Non chiede mai le immagini.
struct Viewer(UnixStream);

impl Viewer {
    fn connect(path: &Path) -> Result<Self, Error> {
        const VERSION: &[u8; 12] = b"RFB 003.008\n";
        const NO_PASSWORD: u8 = 1;
        let mut viewer = Self(UnixStream::connect(path)?);
        viewer.0.set_read_timeout(Some(Duration::from_secs(5)))?;
        if viewer.read()? != *VERSION {
            return Err("versione di VNC inattesa".into());
        }
        viewer.0.write_all(VERSION)?;
        let [count] = viewer.read()?;
        let methods = viewer.read_vec(count.into())?;
        if !methods.contains(&NO_PASSWORD) {
            return Err("VNC chiede una password".into());
        }
        viewer.0.write_all(&[NO_PASSWORD])?;
        if viewer.read()? != [0; 4] {
            return Err("accesso VNC rifiutato".into());
        }
        // Altri possono collegarsi insieme.
        viewer.0.write_all(&[1])?;
        // Dimensioni e formato dei punti, poi il nome dello schermo.
        let _: [u8; 20] = viewer.read()?;
        let length = u32::from_be_bytes(viewer.read()?);
        viewer.read_vec(length as usize)?;
        let mut message = vec![2, 0, 0, 2];
        for encoding in [encoding::SCREENS, encoding::CURSOR] {
            message.extend(encoding.to_be_bytes());
        }
        viewer.0.write_all(&message)?;
        Ok(viewer)
    }

    fn read<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut data = [0; N];
        self.0.read_exact(&mut data)?;
        Ok(data)
    }

    fn read_vec(&mut self, length: usize) -> io::Result<Vec<u8>> {
        let mut data = vec![0; length];
        self.0.read_exact(&mut data)?;
        Ok(data)
    }

    /// Cambia la dimensione consigliata dello schermo.
    fn resize(&mut self, (width, height): Size) -> io::Result<()> {
        let size = [width, height].map(|side| (side as u16).to_be_bytes());
        let mut message = vec![251, 0];
        message.extend(size.as_flattened());
        // Un solo schermo, che occupa tutto.
        message.extend([1, 0]);
        message.extend([0; 8]);
        message.extend(size.as_flattened());
        message.extend([0; 4]);
        self.0.write_all(&message)
    }

    /// Attende che QEMU termini.
    fn wait_end(mut self) {
        let mut data = [0; 1024];
        // Senza dati la lettura termina con un errore, dopo il tempo massimo.
        while self.0.read(&mut data).is_ok_and(|count| count > 0) {}
    }

    /// Attende l'immagine del puntatore, e tralascia il resto.
    fn cursor(&mut self, end: Instant) -> Result<Cursor, Error> {
        const UPDATE: u8 = 0;
        while Instant::now() < end {
            let [kind, _, high, low] = self.read()?;
            if kind != UPDATE {
                return Err(format!("messaggio VNC inatteso: {kind}").into());
            }
            for _ in 0..u16::from_be_bytes([high, low]) {
                let header: [u8; 12] = self.read()?;
                let (numbers, _) = header.as_chunks();
                let [x, y, width, height, high, low] =
                    [0, 1, 2, 3, 4, 5].map(|index| u32::from(u16::from_be_bytes(numbers[index])));
                match (high << 16 | low) as i32 {
                    encoding::SCREENS => {
                        let [count, ..] = self.read::<4>()?;
                        self.read_vec(usize::from(count) * 16)?;
                    }
                    encoding::CURSOR => {
                        let _: [u8; 4] = self.read()?;
                        let data = self.read_vec(width as usize * height as usize * 4)?;
                        // Prima della prova QEMU mostra un puntatore suo, di altre dimensioni.
                        if width == CURSOR_SIDE {
                            return Ok(Cursor {
                                spot: (x, y),
                                size: (width, height),
                                pixels: data.as_chunks().0.to_vec(),
                            });
                        }
                    }
                    other => return Err(format!("dati VNC inattesi: {other}").into()),
                }
            }
        }
        Err("puntatore mai ricevuto".into())
    }
}

/// Dati che il collegamento VNC chiede a QEMU.
mod encoding {
    /// Dimensione dello schermo, che si può cambiare.
    pub(super) const SCREENS: i32 = -308;
    /// Puntatore con la trasparenza.
    pub(super) const CURSOR: i32 = -314;
}
