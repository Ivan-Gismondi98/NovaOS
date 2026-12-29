//! Terminale della shell, offerto da RustyTerminal: tasti, impostazioni, Ctrl+C e programmi avviati.

use std::io::{self, Read, Write};
use std::mem::{self, ManuallyDrop};
use std::os::nova::take_service;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use brush_core::openfiles::{OpenFile, Stream};
use nova_linux_signals::{FIRST, Link, SIGNALS, bit};
use nova_rt::ipc::{Channel, Event, Handle, wait};
use nova_rt::process::{Outcome, Process};
use nova_terminal::{input, local};
use nova_terminal_client::{self as client, Settings, Terminal};

/// Segnali di Linux, che il terminale usa per tutti.
const HANG_UP: u64 = 1;
const INTERRUPT: u64 = 2;
const CONTINUE: u64 = 18;
const STOP: u64 = 20;
const RESIZED: u64 = 28;
/// Ogni quanto un comando della shell che legge controlla se è stato interrotto.
const PATIENCE: Duration = Duration::from_millis(100);

static SESSION: OnceLock<Session> = OnceLock::new();

pub(crate) struct Session {
    terminal: Mutex<Terminal>,
    /// Pronto quando ci sono tasti da leggere.
    ready: Handle,
    /// La finestra ha un'altra dimensione.
    resized: Event,
    is_interrupted: AtomicBool,
    /// Tasti consegnati a un programma che è finito senza leggerli.
    unread: Mutex<Vec<u8>>,
    /// Richiesto per collegare un programma al terminale, ma nessuno lo ascolta: la shell ne attende la fine.
    inbox: Event,
}

/// Ciò che si attende mentre l'utente scrive.
pub(crate) enum Input {
    Keys(Vec<u8>),
    Resized,
    /// La finestra non c'è più.
    Closed,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Il terminale, se questo programma ne ha ricevuto uno.
pub(crate) fn session() -> Option<&'static Session> {
    SESSION.get()
}

/// Si collega al terminale ricevuto da RustyTerminal, se c'è.
pub(crate) fn connect() -> io::Result<Option<&'static Session>> {
    let failed = |error| io::Error::other(format!("terminale: {error:?}"));
    let Some(channel) = take_service(client::SERVICE).and_then(Handle::from_raw) else {
        return Ok(None);
    };
    let terminal = Terminal::connect(Channel(channel))
        .map_err(|error| io::Error::other(format!("terminale: {error:?}")))?;
    let ends = client::SIGNALS.map(|name| take_service(name).and_then(Handle::from_raw));
    let [Some(memory), Some(event), Some(other)] = ends else {
        return Err(io::Error::other("terminale senza segnali"));
    };
    let received = Link::receive([memory, event, other]);
    let (link, event, _) = received.ok_or_else(|| io::Error::other("segnali non validi"))?;
    let ready = terminal.ready.try_clone().map_err(failed)?;
    let session = Session {
        terminal: Mutex::new(terminal),
        ready: ready.0,
        resized: Event::new().map_err(failed)?,
        is_interrupted: AtomicBool::new(false),
        unread: Mutex::new(Vec::new()),
        inbox: Event::new().map_err(failed)?,
    };
    let session = SESSION.get_or_init(|| session);
    thread::Builder::new().spawn(move || session.listen(link, &event))?;
    Ok(Some(session))
}

impl Session {
    /// Riceve i segnali del terminale. Un comando può non lasciare mai spazio ad altro, quindi serve un thread.
    fn listen(&self, mut link: Link, event: &Event) {
        while wait(&[&event.0], None).is_ok() {
            let signals = link.take();
            if signals & bit(HANG_UP) != 0 {
                // La cronologia è già sul disco, e la finestra ferma i programmi rimasti.
                std::process::exit(128 + HANG_UP as i32);
            }
            if signals & bit(INTERRUPT) != 0 {
                self.interrupt();
            }
            if signals & bit(RESIZED) != 0 {
                let _ = self.resized.signal();
            }
        }
    }

    pub(crate) fn interrupt(&self) {
        self.is_interrupted.store(true, Ordering::Release);
    }

    pub(crate) fn is_interrupted(&self) -> bool {
        self.is_interrupted.load(Ordering::Acquire)
    }

    pub(crate) fn columns(&self) -> usize {
        let size = lock(&self.terminal).size();
        size.map_or(80, |size| size.columns.into())
    }

    /// Da ora la shell riceve ogni tasto e ne decide l'effetto.
    pub(crate) fn edit(&self) {
        let mut settings = Settings::default();
        settings.options[0] &= !(input::FLOW | input::RETURN_ENDS_LINE);
        settings.options[3] &= !(local::SIGNALS | local::CANONICAL | local::ECHO);
        // Se il terminale non c'è più lo dirà la prossima lettura.
        let _ = lock(&self.terminal).set(&settings, false);
    }

    /// Da ora il terminale mostra e corregge le righe, e Ctrl+C interrompe.
    pub(crate) fn run(&self) {
        self.is_interrupted.store(false, Ordering::Release);
        let _ = lock(&self.terminal).set(&Settings::default(), false);
    }

    /// Tasti arrivati insieme a Invio: valgono per la riga successiva.
    pub(crate) fn keep(&self, keys: Vec<u8>) {
        lock(&self.unread).extend(keys);
    }

    /// Attende tasti, o una nuova dimensione.
    pub(crate) fn input(&self) -> Input {
        let unread = mem::take(&mut *lock(&self.unread));
        if !unread.is_empty() {
            return Input::Keys(unread);
        }
        loop {
            match wait(&[&self.resized.0, &self.ready], None) {
                Ok(0) => return Input::Resized,
                Ok(_) => {}
                Err(_) => return Input::Closed,
            }
            let mut data = [0; 256];
            match lock(&self.terminal).read(FIRST, &mut data, true) {
                Ok(client::Read::Typed(count)) if count > 0 => {
                    return Input::Keys(data[..count].to_vec());
                }
                // Un altro li ha già letti.
                Ok(client::Read::Wait(_)) => {}
                _ => return Input::Closed,
            }
        }
    }

    /// Collega un programma appena avviato al terminale: Ctrl+C lo ferma, e chi chiude la finestra sa che è attivo.
    /// Quelli in secondo piano stanno in un gruppo proprio.
    pub(crate) fn add(&self, process: u32, is_background: bool) -> io::Result<Connected> {
        let failed = |_| io::Error::other("programma non collegato al terminale");
        let process = Handle::from_raw(process.into()).ok_or(io::ErrorKind::InvalidInput)?;
        // Appartiene a chi lo ha avviato.
        let process = ManuallyDrop::new(Process(process));
        let copy = nova_rt::Rights::WAIT | nova_rt::Rights::STOP;
        let own = Process(process.0.duplicate(copy).map_err(failed)?);
        let (_, ends, signals) = Link::new(&self.inbox, 0, 0).map_err(failed)?;
        // Un programma di NOVA OS non conosce i segnali: quelli che di solito fermano lo fermano subito.
        let (link, ..) = Link::receive(ends).ok_or(io::ErrorKind::InvalidData)?;
        let ignored = [CONTINUE, STOP, RESIZED].map(bit);
        let all = (1..=SIGNALS as u64).fold(0, |set, signal| set | bit(signal));
        link.set_fatal(all & !ignored.iter().fold(0, |set, signal| set | signal));

        let failed = |_| io::Error::other("il terminale non accetta altri programmi");
        let terminal = lock(&self.terminal);
        let number = terminal.reserve(FIRST).map_err(failed)?;
        if is_background {
            terminal.set_group(number, number).map_err(failed)?;
        }
        terminal.add(number, signals, &process).map_err(failed)?;
        drop(terminal);
        if !is_background && self.is_interrupted() {
            // Ctrl+C è arrivato prima che il terminale lo conoscesse.
            let _ = own.stop();
        }
        Ok(Connected {
            process: own,
            number,
        })
    }

    /// Porta i tasti a un programma, finché legge o finisce.
    fn copy_keys(&self, program: &Connected, mut to: impl Write) {
        let mut data = [0; 1024];
        // Prima il programma: se è finito, i tasti sono della shell.
        while let Ok(1) = wait(&[&program.process.0, &self.ready], None) {
            let read = lock(&self.terminal).read(program.number, &mut data, true);
            match read {
                Ok(client::Read::Typed(count)) if count > 0 => {
                    if to.write_all(&data[..count]).is_err() {
                        return;
                    }
                }
                Ok(client::Read::Wait(_)) => {}
                // Ctrl+D, o la finestra non c'è più.
                _ => return,
            }
        }
    }
}

/// Un programma collegato al terminale.
pub(crate) struct Connected {
    process: Process,
    number: u64,
}

impl Connected {
    /// L'utente lo ha interrotto dalla tastiera.
    pub(crate) fn was_stopped(&self) -> bool {
        matches!(self.process.outcome(), Ok(Some(Outcome::Stopped)))
    }
}

/// Tasti per un programma che legge dal terminale.
pub(crate) struct Keyboard {
    /// Copia dell'ingresso del programma, per riprendere ciò che non legge.
    rest: io::PipeReader,
    thread: thread::JoinHandle<()>,
}

impl Keyboard {
    pub(crate) fn start(
        session: &'static Session,
        program: std::sync::Arc<Connected>,
        (rest, to): (io::PipeReader, io::PipeWriter),
    ) -> io::Result<Self> {
        let thread = thread::Builder::new().spawn(move || session.copy_keys(&program, to))?;
        Ok(Self { rest, thread })
    }

    /// Il programma è finito: i tasti che non ha letto tornano alla shell.
    pub(crate) fn finish(mut self, session: &Session) {
        let mut unread = Vec::new();
        // Finisce quando il thread smette di scrivere. Leggere qui lo libera, se attendeva spazio.
        let _ = self.rest.read_to_end(&mut unread);
        let _ = self.thread.join();
        lock(&session.unread).extend(unread);
    }
}

/// Ingresso dei comandi della shell, come `read`.
struct Lines;

impl Read for Lines {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        let session = session().ok_or(io::ErrorKind::NotConnected)?;
        let mut unread = lock(&session.unread);
        if !unread.is_empty() {
            let count = unread.len().min(target.len());
            for (target, key) in target.iter_mut().zip(unread.drain(..count)) {
                // Mentre si scrive un comando, Invio arriva così.
                *target = if key == b'\r' { b'\n' } else { key };
            }
            return Ok(count);
        }
        drop(unread);
        while !session.is_interrupted() {
            match lock(&session.terminal).read(FIRST, target, true) {
                Ok(client::Read::Typed(count)) => return Ok(count),
                Ok(client::Read::Wait(_)) => {}
                _ => return Err(io::ErrorKind::BrokenPipe.into()),
            }
            // Scaduto il tempo si guarda di nuovo se è stato interrotto.
            let _ = wait(&[&session.ready], Some(PATIENCE));
        }
        Ok(0)
    }
}

impl Write for Lines {
    fn write(&mut self, _data: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::PermissionDenied.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Stream for Lines {
    fn clone_box(&self) -> Box<dyn Stream> {
        Box::new(Self)
    }

    fn is_terminal(&self) -> bool {
        true
    }
}

pub(crate) fn lines() -> OpenFile {
    OpenFile::Stream(Box::new(Lines))
}
