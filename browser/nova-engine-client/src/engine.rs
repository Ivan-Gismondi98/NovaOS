//! Processo del motore.

use std::env;
use std::fs;
use std::io;
use std::mem::ManuallyDrop;
use std::num::NonZero;
use std::os::nova::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process, Stdio};
use std::time::Duration;

use nova_engine_protocol::{Command, Event, Size};
use nova_linux_abi::SHARED_SERVICE;
use nova_rt::Rights;
use nova_rt::ipc::{Event as Signal, Handle};
use nova_rt::memory::{Mapping, SharedMemory};

use crate::link::{Broken, Link, Outside, Replies};

/// Ciò che serve ai programmi per Linux, e chi li esegue.
const COMPATIBILITY: &str = "/programmi/compatibilita";
const TRANSLATOR: &str = "/programmi/compatibilita/linux";
/// Il motore, nella cartella del suo pacchetto.
const PROGRAM: &str = "/usr/bin/nova-engine";
/// Thread del motore. Servo ne usa circa 40, e altri mentre passa da una pagina all'altra.
const THREADS: NonZero<u32> = NonZero::new(96).unwrap();
/// Memoria del motore, al massimo. Superarla chiude solo lui. Una pagina semplice ne usa circa 440 MiB, diversi siti
/// molto usati più di 1 GiB.
pub const MEMORY: u64 = 5 << 29;
/// Attesa più lunga di una risposta. La prima immagine richiede molti secondi, durante i quali il motore non risponde.
pub const LIMIT: Duration = Duration::from_secs(120);

/// Variabile con il nome del fuso orario, come in Linux.
const ZONE: &str = "TZ";

/// Dove sta il motore.
#[derive(Clone, Debug)]
pub struct Place {
    /// Cartella con i file che il motore vede: programma, librerie e caratteri.
    pub root: PathBuf,
    /// Cartella in cui il motore può scrivere, riservata a lui: ciò che contiene si elimina a ogni avvio.
    pub temporary: PathBuf,
    /// Memoria che il motore può usare, al massimo [`MEMORY`].
    pub memory: u64,
    /// Attesa più lunga di una risposta, di solito [`LIMIT`].
    pub limit: Duration,
}

/// Motore in esecuzione. Finisce quando si butta via questo valore.
pub struct Engine {
    process: Child,
    link: Link,
    images: Mapping,
    /// Segnalato a ogni messaggio.
    arrived: Signal,
}

fn shared(length: usize) -> io::Result<(Mapping, SharedMemory)> {
    // Sempre pagine intere.
    let memory = SharedMemory::new(length.next_multiple_of(4096));
    let share = |memory: SharedMemory| {
        let rights = Rights::READ | Rights::WRITE | Rights::TRANSFER;
        Ok((
            memory.map(false)?,
            SharedMemory(memory.0.duplicate(rights)?),
        ))
    };
    let result: Result<_, nova_rt::CallError> = memory.and_then(share);
    result.map_err(|_| io::ErrorKind::OutOfMemory.into())
}

impl Engine {
    /// Avvia il motore con una pagina vuota di dimensione `size`. Nessuna immagine può essere più grande di `largest`.
    /// Per `connect` vedere [`Link::new`].
    pub fn start<N: Outside>(
        place: &Place,
        size: Size,
        largest: Size,
        connect: impl FnOnce(Replies) -> io::Result<N>,
    ) -> io::Result<Self> {
        let (images, memory) = shared(largest.length())?;
        if place.temporary.exists() {
            fs::remove_dir_all(&place.temporary)?;
        }
        fs::create_dir_all(&place.temporary)?;
        let mut command = Process::new(TRANSLATOR);
        command
            .can_place()
            .args([PROGRAM, PROGRAM])
            .env_clear()
            .env("LANG", "C.UTF-8")
            // Senza un limite ogni thread terrebbe da parte memoria propria.
            .env("MALLOC_ARENA_MAX", "2")
            // Disegna il processore, senza schermo.
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .env("EGL_PLATFORM", "surfaceless")
            // I programmi con cui disegna si preparano a ogni avvio: ottimizzarli costa più di quanto fa risparmiare.
            .env("GALLIVM_PERF", "nopt")
            .current_dir("/")
            // Il fuso orario dell'utente, che chi avvia il browser gli ha dato: le pagine mostrano la sua ora.
            .envs(env::var_os(ZONE).map(|zone| (ZONE, zone)))
            .many_threads(THREADS)
            .share_memory(place.memory.min(MEMORY))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .folder("/tmp", &place.temporary, true)
            .folder(COMPATIBILITY, Path::new(COMPATIBILITY), false);
        // Oltre alla cartella temporanea solo i file del pacchetto, in sola lettura: né documenti, né rete.
        for entry in fs::read_dir(&place.root)? {
            let entry = entry?;
            command.folder(Path::new("/").join(entry.file_name()), entry.path(), false);
        }
        // La memoria passa al comando.
        command.service(SHARED_SERVICE, ManuallyDrop::new(memory).0.raw());
        let mut process = command.spawn()?;
        let (Some(input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            unreachable!("ingresso e uscita sono stati chiesti");
        };
        let no_memory = |_| io::Error::from(io::ErrorKind::OutOfMemory);
        let arrived = Signal::new().map_err(no_memory)?;
        let sender = Signal(arrived.0.duplicate(Rights::SIGNAL).map_err(no_memory)?);
        let notify = move || {
            // L'evento esiste finché esiste il motore.
            let _ = sender.signal();
        };
        let mut engine = Self {
            process,
            link: Link::new(output, input, place.limit, notify, connect)?,
            images,
            arrived,
        };
        let sent = engine.link.send(Command::Resize(size));
        sent.map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(engine)
    }

    /// Vedere [`Link::send`].
    pub fn send(&mut self, command: Command) -> Result<(), Broken> {
        self.link.send(command)
    }

    /// Vedere [`Link::next`]. Un'immagine più grande della memoria è un errore del motore.
    pub fn next(&mut self, timeout: Duration) -> Result<Option<Event>, Broken> {
        let event = self.link.next(timeout)?;
        if let Some(Event::Image(size)) = event
            && size.length() > self.images.length()
        {
            return Err(Broken::Format);
        }
        Ok(event)
    }

    /// Copia l'immagine appena annunciata e lascia che il motore disegni la successiva. Il contenuto può essere
    /// qualsiasi cosa: è solo da mostrare.
    pub fn take_image(&mut self, size: Size, target: &mut Vec<u8>) -> Result<(), Broken> {
        if size.length() > self.images.length() {
            return Err(Broken::Format);
        }
        target.resize(size.length(), 0);
        self.images.read(0, target);
        self.send(Command::Taken)
    }

    /// Pronto quando c'è qualcosa da leggere con [`Self::next`]. Chi lo attende deve leggere finché non resta nulla.
    pub fn arrived(&self) -> &Handle {
        &self.arrived.0
    }

    /// Numero del processo e modo di fermarlo, per le prove.
    pub fn process(&mut self) -> &mut Child {
        &mut self.process
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Può essere già finito.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
