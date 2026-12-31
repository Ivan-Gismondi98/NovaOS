//! File aperti: quelli delle cartelle concesse, i flussi e i pochi dispositivi che i programmi si aspettano.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::{Rc, Weak};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, OnceCell, RefCell};
use core::net::SocketAddr;
use core::time::Duration;

use nova_audio_client::{self as audio, Audio};
use nova_display_client::Door;
use nova_linux_abi::{
    Errno, FileKind, FileRecord, PAGE, Paths, Place, SHARED_PATH, absolute, descriptor, push_entry,
};
use nova_net_client::{self as network, Network};
use nova_program::files::{
    self, Access, Bytes, FileError, Folder as Served, Info, Kind, Lock, Options, Position, Refusal,
    Scope, Space, entries,
};
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::memory::Mapping;
use nova_rt::pipe::{self, Reader, Writer};
use nova_rt::placed::SharedPages;
use nova_rt::queue::{Sender, Taker};
use nova_rt::{CallError, Rights};
use nova_terminal_client::Terminal;

use crate::calls::USER;
use crate::consoles::Master;
use crate::dialogs::DOCUMENTS;
use crate::disk::{Client, Turn};
use crate::link::{self, Carried, Link, LinkKind};
use crate::local::Local;
use crate::polls::Poll;
use crate::shared::{Content, Fixed, MemoryFile};
use crate::sockets::{Socket, Waited};
use crate::sound::Sound;
use crate::sound::pcm::{Device, Pcm};
use crate::threads::{Event, Pause};
use crate::timers::Timer;
use crate::watches::Watcher;
use crate::wayland::Windowed;

/// Memoria per i contenuti dei file, per ogni cartella concessa.
/// Descrittori di un programma.
pub(crate) const MAX_FILES: usize = 1024;

/// Un file intero, comunque si allunghi.
pub(crate) const ALL_BYTES: Bytes = Bytes {
    start: 0,
    end: u64::MAX,
};

/// Opzioni di apertura di Linux.
pub(crate) mod flags {
    pub(crate) const ACCESS: u64 = 3;
    pub(crate) const READ_ONLY: u64 = 0;
    pub(crate) const WRITE_ONLY: u64 = 1;
    pub(crate) const READ_WRITE: u64 = 2;
    pub(crate) const CREATE: u64 = 0o100;
    pub(crate) const NEW: u64 = 0o200;
    pub(crate) const TRUNCATE: u64 = 0o1000;
    pub(crate) const APPEND: u64 = 0o2000;
    pub(crate) const NO_WAIT: u64 = 0o4000;
    pub(crate) use crate::calls::arch::DIRECTORY;
    pub(crate) const CLOSE_ON_EXEC: u64 = 0o2_000_000;
}

/// Eventi di `poll`.
pub(crate) const INPUT: u16 = 1;
pub(crate) const OUTPUT: u16 = 4;
/// Errore e fine di una connessione: si comunicano anche se il programma non li chiede.
pub(crate) const BROKEN: u16 = 8;
pub(crate) const HUNG_UP: u16 = 0x10;
/// L'altra parte non invierà più nulla.
pub(crate) const ENDED: u16 = 0x2000;

const TERMINAL: &[u8] = b"/dev/tty";
/// Crea un terminale. Quello di altri programmi si trova con il suo numero in [`CONSOLES`].
pub(crate) const NEW_CONSOLE: &[u8] = b"/dev/ptmx";
const CONSOLES: &str = "/dev/pts/";
const SOUND: &[u8] = b"/dev/dsp";
/// Cartella dei file che stanno solo in memoria. Qui ogni processo vede i propri: gli altri li ricevono in un messaggio.
const SHARED_FOLDER: &[u8] = b"/dev/shm/";
/// Cartelle che descrivono i processi. Qui ognuno trova solo se stesso, e poco altro.
const PROCESSES: [&[u8]; 3] = [b"/proc", b"/proc/self", OWN_FILES];
/// Descrittori aperti di questo processo.
const OWN_FILES: &[u8] = b"/proc/self/fd";
const EXECUTABLE: &[u8] = b"/proc/self/exe";

pub(crate) enum Source {
    /// `/dev/null`, anche al posto di un flusso che chi ha avviato il programma non ha collegato.
    Null,
    Zero,
    Random,
    Reader(Reader),
    Writer(Writer),
    /// Capo di una coppia di prese collegate.
    Link(Link),
    Socket(Socket),
    /// Presa con un nome, da cui escono i collegamenti di chi la raggiunge.
    Door(Link),
    /// Presa verso altri programmi di questo computer. Quando il programma le dà un nome o la collega a un'altra della
    /// stessa applicazione, [`Files::replace`] mette al suo posto [`Self::Door`] o [`Self::Link`].
    Local(OnceCell<Local>),
    /// Memoria senza nome, e posizione.
    Memory(Rc<MemoryFile>, Cell<u64>),
    /// Contenuto di un file che questo processo non può riaprire, e posizione.
    Content(Rc<Content>, Cell<u64>),
    /// Se il percorso non è [`TERMINAL`], uno creato da questo programma e non ancora suo.
    Terminal(Rc<Terminal>),
    /// Il lato di chi lo ha creato.
    Console(Master),
    Sound(Sound),
    Pcm(Pcm),
    /// Descrizione della scheda audio.
    SoundCard,
    /// Memoria condivisa con chi ha avviato il programma.
    Shared(Rc<Mapping>),
    /// Creato da `epoll_create`.
    Poll(Poll),
    /// Creato da `timerfd_create`.
    Timer(Timer),
    /// Creato da `inotify_init`.
    Watcher(Rc<Watcher>),
    /// Numero creato da `eventfd`, e vero se ogni lettura ne toglie solo uno.
    Counter(Cell<u64>, bool),
    File {
        folder: usize,
        number: u32,
        position: Cell<u64>,
    },
    Directory {
        /// Contenuto, letto alla prima richiesta.
        entries: RefCell<Option<Vec<Entry>>>,
        position: Cell<usize>,
    },
}

pub(crate) struct Entry {
    name: Vec<u8>,
    node: u64,
    kind: FileKind,
}

/// File aperto. Più descrittori possono condividerlo, con la stessa posizione.
pub(crate) struct Open {
    pub(crate) source: Source,
    /// Percorso assoluto, vuoto per i flussi.
    path: Vec<u8>,
    flags: Cell<u64>,
    /// Letture e scritture eseguite: distinguono le novità per [`Poll`].
    pub(crate) operations: [Cell<u64>; 2],
    /// Aperto da chi ha avviato questo processo, e poi riaperto qui.
    is_inherited: Cell<bool>,
    /// Chi attende la posizione, che appartiene a una chiamata per volta. `None` se è libera.
    position_waiters: RefCell<Option<Vec<Rc<nova_rt::ipc::Event>>>>,
}

/// File usato da una chiamata che attende senza il blocco. Resta lo stesso anche se un altro thread intanto lo chiude, o dà
/// il suo numero a un altro.
pub(crate) struct Held {
    index: usize,
    open: Rc<Open>,
    /// Posizione all'inizio della chiamata, se la usa: fino alla fine nessun altro thread la cambia.
    start: Option<u64>,
}

#[derive(Clone)]
struct Descriptor {
    open: Rc<Open>,
    closes_on_exec: bool,
}

/// File aperti e cartella corrente, da ritrovare dopo che un altro processo li ha cambiati.
pub(crate) struct Saved {
    table: Vec<Option<Descriptor>>,
    current: Vec<u8>,
}

/// Servizi di NOVA OS che il programma può usare.
pub(crate) struct Services {
    pub(crate) network: Option<Network>,
    /// Se il computer ne ha uno.
    pub(crate) audio: Option<Rc<Audio>>,
    /// Per aprire finestre.
    pub(crate) display: Option<Rc<Door>>,
    /// La connessione con le finestre del programma.
    pub(crate) windowed: Windowed,
    pub(crate) shared: Option<Rc<Mapping>>,
}

type Folder = Served<Client>;

pub(crate) struct Files {
    pub(crate) paths: Paths,
    folders: Vec<Folder>,
    /// Passi della chiamata in corso, in comune con le cartelle.
    pub(crate) turn: Rc<RefCell<Turn>>,
    table: Vec<Option<Descriptor>>,
    /// Percorso del programma in esecuzione.
    program: Vec<u8>,
    services: Services,
    terminal: Option<Rc<Terminal>>,
    /// Terminale in cui questo processo ha già un numero: lo può adottare.
    membership: Option<(Vec<u8>, u64)>,
    /// Terminali creati finora.
    consoles: u64,
    /// Qualcosa che un altro thread può attendere è cambiato senza un avviso del kernel.
    pub(crate) changed: Cell<bool>,
    /// Come [`Self::changed`], ma solo per chi attende questi file.
    pub(crate) moved: RefCell<Vec<*const Open>>,
    /// File che la chiamata in corso ha letto o scritto, e che un'attesa su più file potrebbe osservare.
    pub(crate) used: RefCell<Vec<*const Open>>,
    has_polls: bool,
    /// Il programma ha bloccato almeno un file.
    has_locks: bool,
    names: Vec<Name>,
    watchers: Vec<Weak<Watcher>>,
    /// File in [`SHARED_FOLDER`].
    in_memory: BTreeMap<Vec<u8>, Rc<MemoryFile>>,
    /// Collegamenti verso ciò che non esiste: percorso e destinazione, come la scrive chi li crea.
    links: BTreeMap<Vec<u8>, Vec<u8>>,
    /// Contenuti che non cambiano, secondo [`FixedKey`].
    fixed: BTreeMap<FixedKey, Rc<Fixed>>,
    /// Cartelle concesse in sola lettura, controllate la prima volta che serve.
    are_fixed: Vec<Option<bool>>,
    /// Il programma ha rinunciato a tutte le cartelle.
    is_detached: bool,
    /// Un processo del programma può averlo fatto: chi gli invia un file ne aggiunge il contenuto.
    pub(crate) sends_content: bool,
}

/// File di una cartella concessa in sola lettura: cartella, numero, lunghezza e ultima modifica.
type FixedKey = [u64; 4];
/// Un file in memoria e la posizione a cui è arrivato chi lo usa.
type MemoryAt<'a> = (&'a Rc<MemoryFile>, &'a Cell<u64>);

/// Per meno non conviene: ogni contenuto passa da un processo all'altro con un proprio handle.
const SMALLEST_FIXED: u64 = 1 << 20;
const MAX_FIXED: usize = 64;
/// Il file più lungo di cui si mette da parte il contenuto. I più grandi di un programma sono le sue librerie.
const MAX_CONTENT: u64 = 256 << 20;

/// Presa a cui ci si collega con un nome, di questo processo o di uno che lo ha avviato.
struct Name {
    /// Un percorso, o i byte dopo uno zero se la presa non ha un file.
    path: Vec<u8>,
    sender: Sender,
    /// Processo che l'ha offerta.
    owner: u64,
}

fn convert(error: files::Error) -> Errno {
    let refusal = match error {
        files::Error::Refused(refusal) => refusal,
        files::Error::Call(_) | files::Error::Reply => return Errno::Io,
    };
    match refusal {
        Refusal::Denied => Errno::Access,
        Refusal::Limit => Errno::TooManyFiles,
        Refusal::Closed => Errno::BadFile,
        Refusal::Busy => Errno::TryAgain,
        Refusal::Request => Errno::Io,
        Refusal::File(error) => match error {
            FileError::NotFound => Errno::NotFound,
            FileError::Exists => Errno::Exists,
            FileError::NotDirectory => Errno::NotDirectory,
            FileError::IsDirectory => Errno::IsDirectory,
            FileError::NotEmpty => Errno::NotEmpty,
            FileError::Invalid | FileError::Unsupported => Errno::Invalid,
            FileError::TooLarge => Errno::TooLarge,
            FileError::Full => Errno::NoSpace,
            FileError::Memory => Errno::NoMemory,
            FileError::ReadOnly => Errno::ReadOnly,
            FileError::Damaged | FileError::Device => Errno::Io,
        },
    }
}

/// Come [`convert`], per letture e scritture: su Linux un file aperto senza il diritto è un descrittore sbagliato.
fn convert_use(error: files::Error) -> Errno {
    match convert(error) {
        Errno::Access => Errno::BadFile,
        error => error,
    }
}

/// Linux permette di creare un file e leggerlo soltanto, per esempio per bloccarlo. Per il servizio chi crea scrive.
fn create_and_read(client: &mut Folder, path: &[u8], is_new: bool) -> Result<(u32, Info), Errno> {
    if !is_new {
        match client.open(Options::READ, path).map_err(convert) {
            Err(Errno::NotFound) => {}
            result => return result,
        }
    }
    let options = Options {
        access: Access::ALL,
        create: true,
        create_new: is_new,
        ..Options::READ
    };
    let (number, _) = client.open(options, path).map_err(convert)?;
    client.close(number).map_err(convert)?;
    client.open(Options::READ, path).map_err(convert)
}

/// Cartella di un percorso assoluto.
fn parent(path: &[u8]) -> &[u8] {
    let slash = path.iter().rposition(|byte| *byte == b'/');
    &path[..slash.unwrap_or(0)]
}

/// Destinazione del collegamento `path`, che può essere relativa alla sua cartella.
fn beside(path: &[u8], target: &[u8]) -> Vec<u8> {
    absolute(parent(path), target)
}

/// Posizione di un descrittore. Linux ne usa solo 32 bit, e certi programmi lasciano altro nel resto del registro.
fn index(file: u64) -> usize {
    file as u32 as usize
}

/// Un file con un contenuto, sempre pronto e con una posizione.
pub(crate) fn is_ordinary(source: &Source) -> bool {
    matches!(
        source,
        Source::File { .. } | Source::Memory(..) | Source::Content(..)
    )
}

fn convert_kind(kind: Kind) -> FileKind {
    match kind {
        Kind::Directory => FileKind::Directory,
        Kind::File => FileKind::Regular,
        // Un collegamento simbolico o altro che il servizio dei file non apre.
        Kind::Other => FileKind::Link,
    }
}

fn device(path: &[u8]) -> Option<Source> {
    match path {
        b"/dev/null" => Some(Source::Null),
        b"/dev/zero" => Some(Source::Zero),
        b"/dev/random" | b"/dev/urandom" => Some(Source::Random),
        _ => None,
    }
}

impl Files {
    /// `streams` diventano i descrittori 0, 1 e 2. Il terminale, se c'è, prende il posto di quelli assenti.
    pub(crate) fn new(
        folders: Vec<(Vec<u8>, Channel)>,
        current: &[u8],
        streams: [Source; 3],
        services: Services,
        terminal: Option<Rc<Terminal>>,
    ) -> Result<Self, Errno> {
        let mut names = Vec::new();
        let mut clients = Vec::new();
        let turn = Rc::<RefCell<Turn>>::default();
        for (name, channel) in folders {
            let client = Client::new(channel, Rc::clone(&turn)).map_err(convert)?;
            clients.push(Folder::with_line(client));
            names.push(name);
        }
        let table = streams.map(|source| {
            if let (Source::Null, Some(terminal)) = (&source, &terminal) {
                return Some(Descriptor {
                    open: Rc::new(Open {
                        source: Source::Terminal(Rc::clone(terminal)),
                        path: TERMINAL.to_vec(),
                        flags: Cell::new(flags::READ_WRITE),
                        operations: Default::default(),
                        position_waiters: RefCell::default(),
                        is_inherited: Cell::new(false),
                    }),
                    closes_on_exec: false,
                });
            }
            let options = match source {
                Source::Reader(_) => 0,
                Source::Writer(_) => flags::WRITE_ONLY,
                _ => flags::READ_WRITE,
            };
            Some(Descriptor {
                open: Open::unnamed(source, options),
                closes_on_exec: false,
            })
        });
        Ok(Self {
            paths: Paths::new(names, current),
            folders: clients,
            turn,
            table: table.into(),
            program: Vec::new(),
            services,
            terminal,
            membership: None,
            consoles: 0,
            changed: Cell::new(false),
            moved: RefCell::default(),
            used: RefCell::default(),
            has_polls: false,
            has_locks: false,
            names: Vec::new(),
            watchers: Vec::new(),
            in_memory: BTreeMap::new(),
            links: BTreeMap::new(),
            fixed: BTreeMap::new(),
            are_fixed: Vec::new(),
            is_detached: false,
            sends_content: false,
        })
    }

    pub(crate) fn program(&self) -> &[u8] {
        &self.program
    }

    pub(crate) fn set_program(&mut self, path: &[u8]) {
        self.program = absolute(&self.paths.current, path);
    }

    fn slot(&self, file: u64) -> Result<&Descriptor, Errno> {
        let slot = self.table.get(index(file));
        slot.and_then(Option::as_ref).ok_or(Errno::BadFile)
    }

    pub(crate) fn get(&self, file: u64) -> Result<Rc<Open>, Errno> {
        match &self.turn.borrow().held {
            Some(held) if held.index == index(file) => Ok(Rc::clone(&held.open)),
            _ => self.slot(file).map(|slot| Rc::clone(&slot.open)),
        }
    }

    /// La chiamata attuale comincia, o riprende, a usare un file. Restituisce falso se deve attenderne la posizione.
    pub(crate) fn hold(&self, file: u64, uses_position: bool) -> bool {
        let turn = &mut *self.turn.borrow_mut();
        if turn.held.is_none()
            && let Ok(slot) = self.slot(file)
        {
            turn.held = Some(Held {
                index: index(file),
                open: Rc::clone(&slot.open),
                start: None,
            });
        }
        let Some(held) = &mut turn.held else {
            return true;
        };
        if !uses_position || held.start.is_some() {
            return true;
        }
        let open = Rc::clone(&held.open);
        let waiters = &mut *open.position_waiters.borrow_mut();
        if let Some(waiters) = waiters {
            let Some(waker) = turn.wait_for_another() else {
                return true;
            };
            if !waiters.iter().any(|waiter| Rc::ptr_eq(waiter, &waker)) {
                waiters.push(waker);
            }
            return false;
        }
        *waiters = Some(Vec::new());
        held.start = Some(open.position());
        true
    }

    /// La chiamata va ripetuta: la posizione torna quella iniziale.
    pub(crate) fn rewind(&self, turn: &Turn) {
        if let Some(Held { open, start, .. }) = &turn.held
            && let (Source::File { position, .. }, Some(start)) = (&open.source, start)
        {
            position.set(*start);
        }
    }

    /// La chiamata è finita.
    pub(crate) fn let_go(&mut self, turn: &mut Turn) {
        let Some(Held { open, start, .. }) = turn.held.take() else {
            return;
        };
        if start.is_some() {
            for waiter in open.position_waiters.take().into_iter().flatten() {
                let _ = waiter.signal();
            }
        }
        // Un altro thread l'ha chiuso nel frattempo.
        if Rc::strong_count(&open) == 1 {
            self.release(open);
        }
    }

    /// Primo descrittore libero da `first` in poi.
    fn insert(&mut self, open: Rc<Open>, closes_on_exec: bool, first: u64) -> Result<u64, Errno> {
        let first = usize::try_from(first).unwrap_or(usize::MAX);
        if first >= MAX_FILES {
            self.release(open);
            return Err(Errno::Invalid);
        }
        let free =
            (first..MAX_FILES).find(|index| self.table.get(*index).is_none_or(Option::is_none));
        let Some(index) = free else {
            self.release(open);
            return Err(Errno::TooManyFiles);
        };
        self.put(index, open, closes_on_exec);
        Ok(index as u64)
    }

    fn put(&mut self, index: usize, open: Rc<Open>, closes_on_exec: bool) {
        if index >= self.table.len() {
            self.table.resize_with(index + 1, || None);
        }
        let old = self.table[index].replace(Descriptor {
            open,
            closes_on_exec,
        });
        if let Some(old) = old {
            self.release(old.open);
        }
    }

    /// Rinuncia a un riferimento. Dopo l'ultimo chiude il file. Lo restituisce se la chiamata deve attendere e poi riprovare.
    fn release(&mut self, open: Rc<Open>) -> Option<Rc<Open>> {
        // Chiudere un descrittore qualsiasi di un file ne libera tutti i blocchi del processo, come su Linux.
        if let Source::File { folder, number, .. } = open.source
            && self.has_locks
            && let Some(folder) = self.folders.get_mut(folder)
        {
            let _ = folder.lock(number, Lock::Free, ALL_BYTES, Scope::Client);
        }
        if let Source::File { folder, number, .. } = open.source
            && Rc::strong_count(&open) == 1
            && let Some(folder) = self.folders.get_mut(folder)
        {
            // Un errore non cambia nulla per il programma: il descrittore non esiste più.
            let _ = folder.close(number);
        }
        if self.turn.borrow().is_waiting() {
            return Some(open);
        }
        match Rc::into_inner(open).map(|open| open.source) {
            Some(Source::Sound(sound)) => sound.finish(),
            Some(Source::Pcm(pcm)) => pcm.finish(),
            _ => {}
        }
        None
    }

    /// Il programma sta per finire: attende il suono non ancora uscito.
    pub(crate) fn finish_sounds(&self) {
        for slot in self.table.iter().flatten() {
            match &slot.open.source {
                Source::Sound(sound) => sound.finish(),
                Source::Pcm(pcm) => pcm.finish(),
                _ => {}
            }
        }
    }

    pub(crate) fn close(&mut self, file: u64) -> Result<(), Errno> {
        // Se la chiamata si ripete il numero è già libero, e forse di un altro file.
        let closing = self.turn.borrow_mut().closing.take();
        let open = match closing {
            Some(open) => Some(open),
            None => {
                self.slot(file)?;
                // `slot` ha controllato il numero.
                self.table[index(file)].take().map(|slot| slot.open)
            }
        };
        if let Some(open) = open {
            let closing = self.release(open);
            self.turn.borrow_mut().closing = closing;
        }
        Ok(())
    }

    /// Chiude i descrittori da `first` a `last`, o li fa chiudere quando il programma ne esegue un altro.
    pub(crate) fn close_range(&mut self, first: u64, last: u64, on_exec: bool) {
        let end = self.table.len().min(index(last).saturating_add(1));
        for index in index(first).min(end)..end {
            if on_exec {
                if let Some(slot) = &mut self.table[index] {
                    slot.closes_on_exec = true;
                }
            } else if let Some(slot) = self.table[index].take() {
                self.release(slot.open);
            }
        }
    }

    /// Blocca o libera una parte di un file. Con `only_asks` dice solo se riuscirebbe.
    pub(crate) fn lock(
        &mut self,
        file: u64,
        lock: Lock,
        range: Bytes,
        scope: Scope,
        only_asks: bool,
    ) -> Result<(), Errno> {
        let open = self.get(file)?;
        let access = open.flags() & flags::ACCESS;
        // Solo i blocchi del file aperto si possono avere senza il diritto corrispondente.
        let is_wrong = match lock {
            _ if scope == Scope::File => false,
            Lock::Free => false,
            Lock::Shared => access == flags::WRITE_ONLY,
            Lock::Exclusive => access == 0,
        };
        if is_wrong && !only_asks {
            return Err(Errno::BadFile);
        }
        let (folder, number) = match open.source {
            Source::File { folder, number, .. } => (folder, number),
            // Nessun altro processo la può vedere, o cambiare.
            Source::Memory(..) | Source::Content(..) => return Ok(()),
            _ => return Err(Errno::NoLock),
        };
        // Su Linux apparterrebbe anche a chi ha avviato questo processo, e gli resterebbe: qui sarebbe di uno solo.
        if scope == Scope::File && open.is_inherited.get() {
            return Err(Errno::NoLock);
        }
        self.has_locks |= scope == Scope::Client && !only_asks;
        let folder = &mut self.folders[folder];
        let result = if only_asks {
            folder.can_lock(number, lock, range, scope)
        } else {
            folder.lock(number, lock, range, scope)
        };
        result.map_err(|error| match error {
            files::Error::Refused(Refusal::Limit) => Errno::NoLock,
            error => convert(error),
        })
    }

    pub(crate) fn duplicate(&mut self, file: u64, first: u64, closes: bool) -> Result<u64, Errno> {
        let open = self.get(file)?;
        self.insert(open, closes, first)
    }

    pub(crate) fn duplicate_to(
        &mut self,
        file: u64,
        target: u64,
        closes: bool,
    ) -> Result<u64, Errno> {
        let open = self.get(file)?;
        let index = index(target);
        if index >= MAX_FILES {
            return Err(Errno::BadFile);
        }
        self.put(index, open, closes);
        Ok(index as u64)
    }

    pub(crate) fn closes_on_exec(&self, file: u64) -> Result<bool, Errno> {
        self.slot(file).map(|slot| slot.closes_on_exec)
    }

    pub(crate) fn set_closes_on_exec(&mut self, file: u64, value: bool) -> Result<(), Errno> {
        self.slot(file)?;
        if let Some(slot) = &mut self.table[index(file)] {
            slot.closes_on_exec = value;
        }
        Ok(())
    }

    /// Crea un flusso e ne restituisce i due capi: da leggere e in cui scrivere.
    pub(crate) fn pipe(&mut self, options: u64) -> Result<[u64; 2], Errno> {
        if options & !(flags::NO_WAIT | flags::CLOSE_ON_EXEC) != 0 {
            return Err(Errno::Invalid);
        }
        let (reader, writer) = pipe::create().map_err(|_| Errno::TooManyFiles)?;
        let input = (Source::Reader(reader), 0);
        let output = (Source::Writer(writer), flags::WRITE_ONLY);
        self.insert_two(input, output, options)
    }

    /// Crea due prese collegate tra loro, per conto del processo `number`.
    pub(crate) fn pair(
        &mut self,
        kind: LinkKind,
        number: u64,
        options: u64,
    ) -> Result<[u64; 2], Errno> {
        let [first, second] =
            link::pair(kind, number)?.map(|link| (Source::Link(link), flags::READ_WRITE));
        self.insert_two(first, second, options)
    }

    fn insert_two(
        &mut self,
        first: (Source, u64),
        second: (Source, u64),
        options: u64,
    ) -> Result<[u64; 2], Errno> {
        let closes = options & flags::CLOSE_ON_EXEC != 0;
        let open = |(source, access)| Open::unnamed(source, access | options & flags::NO_WAIT);
        let first = self.insert(open(first), closes, 0)?;
        match self.insert(open(second), closes, 0) {
            Ok(second) => Ok([first, second]),
            Err(error) => {
                self.close(first)?;
                Err(error)
            }
        }
    }

    /// Percorso assoluto. `base` è un descrittore di cartella, usato solo per i percorsi relativi.
    pub(crate) fn resolve(&self, base: u64, path: &[u8]) -> Result<Vec<u8>, Errno> {
        /// Al posto di un descrittore indica la cartella corrente.
        const CURRENT: i32 = -100;
        if path.is_empty() {
            return Err(Errno::NotFound);
        }
        if path.starts_with(b"/") || base as i32 == CURRENT {
            let path = absolute(&self.paths.current, path);
            // La nuova radice è una cartella vuota. Chi aveva già aperto `/proc` la usa ancora, con il suo descrittore.
            if self.is_detached && path != b"/" {
                return Err(Errno::NotFound);
            }
            // `/proc/self/fd/N/nome` è un file della cartella aperta con quel numero.
            let inner = path.strip_prefix(b"/proc/self/fd/").and_then(|rest| {
                let slash = rest.iter().position(|byte| *byte == b'/')?;
                let end = path.len() - rest.len() + slash;
                Some((descriptor(&path[..end])?, &path[end + 1..]))
            });
            return match inner {
                Some((folder, name)) => self.resolve(folder, name),
                None => Ok(path),
            };
        }
        let open = self.get(base)?;
        match open.source {
            Source::Directory { .. } => Ok(absolute(&open.path, path)),
            _ => Err(Errno::NotDirectory),
        }
    }

    /// Cartella concessa e percorso al suo interno, per una modifica.
    fn place<'a>(&self, path: &'a [u8]) -> Result<(usize, &'a [u8]), Errno> {
        match self.paths.find(path) {
            Place::Folder(folder, rest) => Ok((folder, rest)),
            Place::Container => Err(Errno::ReadOnly),
            Place::Nowhere => Err(Errno::NotFound),
        }
    }

    /// Spazio del disco che contiene un percorso, se è in una cartella concessa.
    pub(crate) fn space(&mut self, path: &[u8]) -> Result<Option<Space>, Errno> {
        match self.place(path) {
            Ok((folder, _)) => self.folders[folder].space().map(Some).map_err(convert),
            Err(_) => Ok(None),
        }
    }

    /// Segue i soli collegamenti che esistono qui: `/proc/self/exe` diventa il programma, `/proc/self/fd/N` il file
    /// aperto, se ha un nome, e quelli di [`Self::link`]. `path` dev'essere assoluto.
    pub(crate) fn follow(&self, path: Vec<u8>) -> Vec<u8> {
        let path = match self.links.get(&path) {
            Some(target) => beside(&path, target),
            None => path,
        };
        if path == EXECUTABLE {
            return self.program.clone();
        }
        match descriptor(&path).and_then(|file| self.get(file).ok()) {
            Some(open) if !open.path.is_empty() => open.path.clone(),
            _ => path,
        }
    }

    pub(crate) fn open(&mut self, path: Vec<u8>, options: u64) -> Result<u64, Errno> {
        let has = |flag| options & flag != 0;
        let access = options & flags::ACCESS;
        let writes = access == flags::WRITE_ONLY || access == flags::READ_WRITE;
        if has(flags::CREATE) && has(flags::NEW) && self.links.contains_key(&path) {
            return Err(Errno::Exists);
        }
        let path = self.follow(path);
        if let Some(file) = descriptor(&path) {
            // Un flusso non ha un nome con cui riaprirlo.
            let open = self.get(file).map_err(|_| Errno::NotFound)?;
            // La memoria sì, con altri diritti: così Chromium ne consegna una che gli altri processi leggono soltanto.
            let open = match &open.source {
                Source::Memory(memory, _) => {
                    if writes && open.flags() & flags::ACCESS == flags::READ_ONLY {
                        return Err(Errno::Access);
                    }
                    let source = Source::Memory(Rc::clone(memory), Cell::new(0));
                    Open::unnamed(source, access)
                }
                _ => open,
            };
            return self.insert(open, has(flags::CLOSE_ON_EXEC), 0);
        }
        let directory = || Source::Directory {
            entries: RefCell::new(None),
            position: Cell::new(0),
        };
        let source = if let Some(terminal) = self.console(&path) {
            Source::Terminal(terminal?)
        } else if path == TERMINAL {
            let terminal = self.terminal.as_ref().ok_or(Errno::NoTerminal)?;
            Source::Terminal(Rc::clone(terminal))
        } else if path == SOUND {
            let audio = self.services.audio.as_ref().ok_or(Errno::NotFound)?;
            Source::Sound(Sound::open(Rc::clone(audio), access)?)
        } else if let Some(device) = Device::from_path(&path) {
            let audio = Rc::clone(self.services.audio.as_ref().ok_or(Errno::NotFound)?);
            match device {
                Device::Card => Source::SoundCard,
                _ => Source::Pcm(Pcm::open(audio, access, device == Device::Capture)?),
            }
        } else if path == SHARED_PATH.as_bytes() {
            let memory = self.services.shared.as_ref().ok_or(Errno::NotFound)?;
            if access != flags::WRITE_ONLY {
                return Err(Errno::Access);
            }
            Source::Shared(Rc::clone(memory))
        } else if let Some(source) = device(&path) {
            source
        } else if path.starts_with(SHARED_FOLDER) && !self.is_detached {
            let file = match self.in_memory.get(&path) {
                Some(_) if has(flags::CREATE) && has(flags::NEW) => return Err(Errno::Exists),
                Some(file) => Rc::clone(file),
                None if has(flags::CREATE) => {
                    let file = MemoryFile::new()?;
                    self.in_memory.insert(path.clone(), Rc::clone(&file));
                    file
                }
                None => return Err(Errno::NotFound),
            };
            if has(flags::TRUNCATE) && writes {
                file.set_length(0)?;
            }
            Source::Memory(file, Cell::new(0))
        } else {
            match self.paths.find(&path) {
                Place::Nowhere if has(flags::CREATE) => return Err(Errno::Access),
                // Chi la apre cerca poi al suo interno, e trova solo ciò che esiste qui.
                Place::Nowhere if PROCESSES.contains(&&path[..]) && !writes => directory(),
                Place::Nowhere => return Err(Errno::NotFound),
                Place::Container if writes => return Err(Errno::IsDirectory),
                Place::Container => directory(),
                Place::Folder(folder, rest) => {
                    let request = Options {
                        access: Access {
                            read: access != flags::WRITE_ONLY,
                            write: writes,
                        },
                        create: has(flags::CREATE),
                        create_new: has(flags::CREATE) && has(flags::NEW),
                        truncate: has(flags::TRUNCATE) && writes,
                        append: has(flags::APPEND) && writes,
                    };
                    let client = &mut self.folders[folder];
                    let (number, info) = if request.create && !writes {
                        create_and_read(client, rest, request.create_new)?
                    } else {
                        client.open(request, rest).map_err(convert)?
                    };
                    if info.kind == Kind::Directory {
                        client.close(number).map_err(convert)?;
                        directory()
                    } else {
                        Source::File {
                            folder,
                            number,
                            position: Cell::new(0),
                        }
                    }
                }
            }
        };
        let open = Rc::new(Open {
            source,
            path,
            flags: Cell::new(access | options & (flags::APPEND | flags::NO_WAIT)),
            operations: Default::default(),
            position_waiters: RefCell::default(),
            is_inherited: Cell::new(false),
        });
        if has(flags::DIRECTORY) && !matches!(open.source, Source::Directory { .. }) {
            self.release(open);
            return Err(Errno::NotDirectory);
        }
        self.insert(open, has(flags::CLOSE_ON_EXEC), 0)
    }

    pub(crate) fn describe_path(
        &mut self,
        path: Vec<u8>,
        follows: bool,
    ) -> Result<FileRecord, Errno> {
        let file = descriptor(&path);
        if let Some(file) = file {
            self.get(file).map_err(|_| Errno::NotFound)?;
        }
        if !follows && (path == EXECUTABLE || file.is_some()) {
            return Ok(record(FileKind::Link, 0, 1, 0, 0));
        }
        if let (false, Some(target)) = (follows, self.links.get(&path)) {
            return Ok(record(FileKind::Link, 0, 1, target.len() as u64, 0));
        }
        let path = self.follow(path);
        if let Some(file) = descriptor(&path) {
            return self.describe(file);
        }
        let is_device = device(&path).is_some()
            || path == NEW_CONSOLE
            || self.console(&path).is_some()
            || path == TERMINAL && self.terminal.is_some()
            || path == SHARED_PATH.as_bytes() && self.services.shared.is_some()
            || (path == SOUND || Device::from_path(&path).is_some())
                && self.services.audio.is_some();
        if is_device {
            return Ok(record(FileKind::Characters, 0, 2, 0, 0));
        }
        if let Some(file) = self.in_memory.get(&path) {
            return Ok(memory_record(file));
        }
        if path == SHARED_FOLDER[..SHARED_FOLDER.len() - 1] {
            return Ok(container());
        }
        match self.paths.find(&path) {
            Place::Nowhere if PROCESSES.contains(&&path[..]) => Ok(container()),
            Place::Nowhere => Err(Errno::NotFound),
            Place::Container => Ok(container()),
            Place::Folder(folder, rest) => {
                let client = &mut self.folders[folder];
                let (number, info) = client.open(Options::READ, rest).map_err(convert)?;
                client.close(number).map_err(convert)?;
                Ok(file_record(folder, info))
            }
        }
    }

    pub(crate) fn describe(&mut self, file: u64) -> Result<FileRecord, Errno> {
        let open = self.get(file)?;
        match &open.source {
            Source::Null
            | Source::Zero
            | Source::Random
            | Source::Terminal(_)
            | Source::Console(_)
            | Source::Sound(_)
            | Source::Pcm(_)
            | Source::SoundCard
            | Source::Shared(_) => Ok(record(FileKind::Characters, 0, 2, 0, 0)),
            Source::Memory(file, _) => Ok(memory_record(file)),
            Source::Content(content, _) => {
                let node = Rc::as_ptr(content).addr() as u64;
                Ok(record(FileKind::Regular, 0, node, content.length, 0))
            }
            Source::Reader(_)
            | Source::Writer(_)
            | Source::Local(_)
            | Source::Door(_)
            | Source::Link(_)
            | Source::Socket(_)
            | Source::Poll(_)
            | Source::Timer(_)
            | Source::Watcher(_)
            | Source::Counter(..) => {
                // Distingue flussi diversi, per esempio in chi confronta ingresso e uscita.
                let node = Rc::as_ptr(&open).addr() as u64;
                let kind = if open.is_socket() {
                    FileKind::Socket
                } else {
                    FileKind::Pipe
                };
                Ok(record(kind, 0, node, 0, 0))
            }
            Source::File { folder, number, .. } => {
                let info = self.folders[*folder].info(*number).map_err(convert)?;
                Ok(file_record(*folder, info))
            }
            Source::Directory { .. } => self.describe_path(open.path.clone(), true),
        }
    }

    pub(crate) fn read(&mut self, file: u64, target: &mut [u8]) -> Result<usize, Errno> {
        let open = self.get(file)?;
        if target.is_empty() {
            return Ok(0);
        }
        self.count(&open, 0);
        match &open.source {
            Source::Null => Ok(0),
            Source::Zero => {
                target.fill(0);
                Ok(target.len())
            }
            Source::Random => {
                nova_rt::random(target).map_err(|_| Errno::Io)?;
                Ok(target.len())
            }
            Source::Reader(reader) => reader.try_read(target).map_err(|error| match error {
                CallError::Busy => Errno::TryAgain,
                _ => Errno::Io,
            }),
            // I file che li accompagnano si perdono, come su Linux.
            Source::Link(link) => link.receive(target, false).map(|received| received.length),
            Source::Door(_) => Err(Errno::NotConnected),
            Source::Writer(_) => Err(Errno::BadFile),
            Source::Console(master) => match master.shown.try_read(target) {
                // Come su Linux, quando nessuno lo usa più.
                Ok(0) => Err(Errno::Io),
                Err(CallError::Busy) => Err(Errno::TryAgain),
                result => result.map_err(|_| Errno::Io),
            },
            // Se ne occupa `Linux::read_terminal`.
            Source::Terminal(_) => Err(Errno::Io),
            Source::Sound(sound) => sound.read(target),
            Source::Pcm(pcm) => pcm.read(target),
            Source::SoundCard => Err(Errno::BadState),
            Source::Shared(_) => Err(Errno::BadFile),
            Source::Socket(socket) => socket.receive(self.network()?, target, false, &self.changed),
            Source::Local(local) => {
                let local = local.get().ok_or(Errno::NotConnected)?;
                // I file che li accompagnano si perdono, come su Linux.
                let (data, _) = local.receive(target.len(), &self.changed)?;
                target[..data.len()].copy_from_slice(&data);
                Ok(data.len())
            }
            Source::Memory(file, position) => {
                let count = file.read(position.get(), target)?;
                position.set(position.get() + count as u64);
                Ok(count)
            }
            Source::Content(content, position) => {
                let count = content.read(position.get(), target)?;
                position.set(position.get() + count as u64);
                Ok(count)
            }
            Source::Poll(_) => Err(Errno::Invalid),
            Source::Timer(timer) => timer.read(target),
            Source::Watcher(watcher) => watcher.read(target),
            Source::Counter(value, is_single) => {
                let target = target.first_chunk_mut::<8>().ok_or(Errno::Invalid)?;
                let taken = match value.get() {
                    0 => return Err(Errno::TryAgain),
                    _ if *is_single => 1,
                    all => all,
                };
                value.set(value.get() - taken);
                self.moved.borrow_mut().push(Rc::as_ptr(&open));
                *target = taken.to_le_bytes();
                Ok(8)
            }
            Source::Directory { .. } => Err(Errno::IsDirectory),
            Source::File {
                folder,
                number,
                position,
            } => {
                let start = position.get();
                let count = self.read_file(*folder, *number, start, target)?;
                position.set(start + count as u64);
                Ok(count)
            }
        }
    }

    /// Legge finché c'è contenuto: il servizio limita ogni trasferimento.
    fn read_file(
        &mut self,
        folder: usize,
        number: u32,
        start: u64,
        target: &mut [u8],
    ) -> Result<usize, Errno> {
        let mut done = 0;
        while done < target.len() {
            let result =
                self.folders[folder].read(number, start + done as u64, &mut target[done..]);
            match result.map_err(convert_use) {
                Ok(0) => break,
                Ok(count) => done += count,
                Err(_) if done > 0 => break,
                Err(error) => return Err(error),
            }
        }
        Ok(done)
    }

    /// Quali degli eventi richiesti, nel formato di `poll`, sono già veri.
    pub(crate) fn readiness(&self, file: u64, wanted: u16) -> u16 {
        const WRONG: u16 = 0x20;
        match self.get(file) {
            Ok(open) => self.events(&open, wanted),
            Err(_) => WRONG,
        }
    }

    pub(crate) fn events(&self, open: &Open, wanted: u16) -> u16 {
        let wanted = wanted | BROKEN | HUNG_UP;
        let is_ready = |event, handle: &Handle| {
            if wanted & event != 0 && wait(&[handle], Some(Duration::ZERO)).is_ok() {
                event
            } else {
                0
            }
        };
        let events = match &open.source {
            Source::Reader(reader) => is_ready(INPUT, &reader.0),
            Source::Writer(writer) => is_ready(OUTPUT, &writer.0),
            Source::Link(link) => link.events(wanted),
            Source::Door(link) => link.events(INPUT),
            Source::Terminal(terminal) => {
                is_ready(INPUT, &terminal.ready.0) | is_ready(OUTPUT, &terminal.output.0)
            }
            Source::Console(master) => {
                is_ready(INPUT, &master.shown.0) | is_ready(OUTPUT, &master.keys.0)
            }
            Source::Sound(sound) => sound.events(),
            Source::Pcm(pcm) => pcm.events(),
            // Nulla cambia mai.
            Source::SoundCard => 0,
            Source::Socket(socket) => match &self.services.network {
                Some(network) => socket.events(network, &self.changed),
                None => BROKEN,
            },
            Source::Local(local) => match local.get() {
                Some(local) => local.events(&self.changed),
                None => OUTPUT | HUNG_UP,
            },
            Source::Poll(poll) if poll.collect(self, 1, true).is_empty() => 0,
            Source::Poll(_) => INPUT,
            Source::Timer(timer) => timer.events(),
            Source::Watcher(watcher) => watcher.events(),
            Source::Counter(value, _) => match value.get() {
                0 => OUTPUT,
                count if count == u64::MAX - 1 => INPUT,
                _ => INPUT | OUTPUT,
            },
            _ => INPUT | OUTPUT,
        };
        events & wanted
    }

    /// Attesa di almeno uno degli eventi indicati per ogni file.
    pub(crate) fn pause(list: Vec<(Rc<Open>, u16)>, deadline: Option<Duration>) -> Pause {
        /// Un'attesa può contenerne altre, ma non sé stessa senza fine.
        const DEPTH: usize = 4;
        fn limit(deadline: &mut Option<Duration>, time: Option<Duration>) {
            *deadline = [*deadline, time].into_iter().flatten().min();
        }
        fn expand(
            list: Vec<(Rc<Open>, u16)>,
            depth: usize,
            files: &mut Vec<(Rc<Open>, u16)>,
            others: &mut Vec<Waited>,
            deadline: &mut Option<Duration>,
            watched: &mut Vec<*const Open>,
        ) {
            for (open, wanted) in list {
                watched.push(Rc::as_ptr(&open));
                match &open.source {
                    Source::Socket(socket) => socket.waited(others),
                    Source::Local(local) => {
                        if let Some(local) = local.get() {
                            local.waited(others);
                            limit(deadline, local.next());
                        }
                    }
                    Source::Sound(sound) => sound.waited(others),
                    Source::Pcm(pcm) => pcm.waited(others),
                    Source::Poll(poll) if depth > 0 => {
                        // Anche quelli di cui il programma sa già: ogni operazione può renderli una novità.
                        watched.extend(poll.watched());
                        expand(poll.waited(), depth - 1, files, others, deadline, watched);
                    }
                    Source::Timer(timer) => limit(deadline, timer.next()),
                    Source::Watcher(watcher) => limit(deadline, watcher.next()),
                    _ => files.push((open, wanted)),
                }
            }
        }
        let (mut files, mut others, mut deadline) = (Vec::new(), Vec::new(), deadline);
        let mut watched = Vec::new();
        expand(
            list,
            DEPTH,
            &mut files,
            &mut others,
            &mut deadline,
            &mut watched,
        );
        let mut pause = Pause::new(Event::Files(files, others), deadline);
        pause.files = watched;
        pause
    }

    /// Registra una lettura o una scrittura.
    pub(crate) fn count(&self, open: &Open, direction: usize) {
        let count = &open.operations[direction];
        count.set(count.get() + 1);
        // Un file è sempre pronto, quindi nessuno ne attende novità.
        if self.has_polls && !is_ordinary(&open.source) {
            self.used.borrow_mut().push(open);
        }
    }

    pub(crate) fn network(&self) -> Result<&Network, Errno> {
        self.services.network.as_ref().ok_or(Errno::Access)
    }

    pub(crate) fn services(&self) -> &Services {
        &self.services
    }

    /// Un canale verso il servizio di rete per un altro processo, se può averlo.
    pub(crate) fn share_network(&self) -> Option<Network> {
        self.services
            .network
            .as_ref()?
            .share(network::Access::ALL)
            .ok()
    }

    /// Come sopra, verso il servizio audio. I permessi restano quelli di questo programma.
    pub(crate) fn share_audio(&self) -> Option<Audio> {
        let (audio, _) = self
            .services
            .audio
            .as_ref()?
            .share(audio::Access::ALL)
            .ok()?;
        Some(audio)
    }

    /// Dove chiedere la finestra con cui l'utente sceglie un file. Serve a chi ha le finestre e vede i documenti.
    pub(crate) fn document_door(&self) -> Option<&Rc<Door>> {
        let sees_documents = matches!(self.paths.find(DOCUMENTS), Place::Folder(_, b""));
        self.services.display.as_ref().filter(|_| sees_documents)
    }

    /// Apre quella finestra.
    pub(crate) fn choose_file(&self) -> Result<Channel, Errno> {
        let door = self.document_door().ok_or(Errno::NotFound)?;
        door.choose_file().map_err(|_| Errno::TryAgain)
    }

    /// Aggiunge un file senza percorso. Le opzioni sono quelle di `open`.
    pub(crate) fn add(&mut self, source: Source, options: u64) -> Result<u64, Errno> {
        if options & !(flags::NO_WAIT | flags::CLOSE_ON_EXEC) != 0 {
            return Err(Errno::Invalid);
        }
        self.has_polls |= matches!(source, Source::Poll(_));
        let open = Open::unnamed(source, flags::READ_WRITE | options & flags::NO_WAIT);
        self.insert(open, options & flags::CLOSE_ON_EXEC != 0, 0)
    }

    /// Mette tra i file aperti un nuovo terminale, dal lato di chi lo crea.
    pub(crate) fn add_console(
        &mut self,
        terminal: Terminal,
        (keys, shown): (Writer, Reader),
        options: u64,
    ) -> Result<u64, Errno> {
        let number = self.consoles;
        self.consoles += 1;
        let master = Master {
            number,
            terminal: Rc::new(terminal),
            keys,
            shown,
            is_locked: Cell::new(true),
        };
        let options = options & (flags::NO_WAIT | flags::CLOSE_ON_EXEC);
        self.add(Source::Console(master), options)
    }

    /// Il terminale con il percorso indicato, se questo processo ne ha aperto uno dei due lati.
    fn console(&self, path: &[u8]) -> Option<Result<Rc<Terminal>, Errno>> {
        let number = path.strip_prefix(CONSOLES.as_bytes())?;
        let mut open = self.table.iter().flatten().map(|slot| &slot.open);
        open.find_map(|open| match &open.source {
            Source::Console(master) if format!("{}", master.number).as_bytes() == number => {
                Some(if master.is_locked.get() {
                    Err(Errno::Io)
                } else {
                    Ok(Rc::clone(&master.terminal))
                })
            }
            Source::Terminal(terminal) if open.path == path => Some(Ok(Rc::clone(terminal))),
            _ => None,
        })
    }

    /// L'altro lato di un terminale creato da questo processo.
    pub(crate) fn open_other_side(&mut self, number: u64, options: u64) -> Result<u64, Errno> {
        self.open(format!("{CONSOLES}{number}").into_bytes(), options)
    }

    /// Un terminale aperto che non è quello di questo processo, con il suo percorso.
    pub(crate) fn free_console(&self) -> Option<(Vec<u8>, Rc<Terminal>)> {
        let mut open = self.table.iter().flatten().map(|slot| &slot.open);
        open.find_map(|open| match &open.source {
            Source::Terminal(terminal) if open.path != TERMINAL => {
                Some((open.path.clone(), Rc::clone(terminal)))
            }
            _ => None,
        })
    }

    /// Il terminale di `open` diventa quello di questo processo, che ora vi ha il numero restituito. `None` se lo era già.
    pub(crate) fn adopt(&mut self, open: &Rc<Open>) -> Result<Option<(Rc<Terminal>, u64)>, Errno> {
        let Source::Terminal(terminal) = &open.source else {
            return Err(Errno::NotTerminal);
        };
        if open.path == TERMINAL {
            return Ok(None);
        }
        let member = self.membership.take_if(|(path, _)| *path == open.path);
        let (path, number) = member.ok_or(Errno::Permission)?;
        self.terminal = Some(Rc::clone(terminal));
        for slot in self.table.iter_mut().flatten() {
            if matches!(slot.open.source, Source::Terminal(_)) && slot.open.path == path {
                slot.open = Rc::new(Open {
                    source: Source::Terminal(Rc::clone(terminal)),
                    path: TERMINAL.to_vec(),
                    flags: slot.open.flags.clone(),
                    operations: Default::default(),
                    position_waiters: RefCell::default(),
                    is_inherited: Cell::new(false),
                });
            }
        }
        Ok(Some((Rc::clone(terminal), number)))
    }

    /// Mette un'altra presa al posto di `open`, in ogni descrittore che la indica.
    fn replace(&mut self, open: &Rc<Open>, source: Source) {
        let new = Open::unnamed(source, open.flags());
        for slot in self.table.iter_mut().flatten() {
            if Rc::ptr_eq(&slot.open, open) {
                slot.open = Rc::clone(&new);
            }
        }
    }

    /// Dà un nome a una presa. Lo conoscono questo processo e quelli che avvierà.
    pub(crate) fn offer(
        &mut self,
        open: &Rc<Open>,
        path: Vec<u8>,
        owner: u64,
    ) -> Result<(), Errno> {
        let (link, sender) = link::door(owner)?;
        self.names.retain(|name| name.path != path);
        self.names.push(Name {
            path,
            sender,
            owner,
        });
        self.replace(open, Source::Door(link));
        Ok(())
    }

    /// Collega una presa a quella che ha un nome. Nessuna risposta se chi l'aveva offerta non c'è più.
    pub(crate) fn reach(&mut self, open: &Rc<Open>, path: &[u8], number: u64) -> Result<(), Errno> {
        let name = self.names.iter().find(|name| name.path == path);
        let name = name.ok_or(Errno::Refused)?;
        let [mut near, far] = link::pair(LinkKind::Stream, number)?;
        let far = Open::unnamed(Source::Link(far), flags::READ_WRITE);
        link::knock(&name.sender, far.export(0, false)?, number)?;
        near.peer = name.owner;
        self.replace(open, Source::Link(near));
        Ok(())
    }

    /// Accetta chi si è collegato a una presa con un nome.
    pub(crate) fn accept_link(&mut self, open: &Open, options: u64) -> Result<u64, Errno> {
        let Source::Door(link) = &open.source else {
            return Err(Errno::Invalid);
        };
        self.count(open, 0);
        let received = link.receive(&mut [0], false)?;
        let file = received.files.into_iter().next().ok_or(Errno::Io)?;
        let new = self.import(file).flatten().ok_or(Errno::Io)?;
        if options & flags::NO_WAIT != 0 {
            new.set_flags(new.flags() | flags::NO_WAIT);
        }
        self.insert(new, options & flags::CLOSE_ON_EXEC != 0, 0)
    }

    /// Aggiunge un file ricevuto da una presa.
    pub(crate) fn accept_file(&mut self, open: Rc<Open>, closes: bool) -> Result<u64, Errno> {
        self.insert(open, closes, 0)
    }

    /// Esegue un'operazione su una presa di rete. `direction` è uno se scrive, zero negli altri casi.
    pub(crate) fn with_socket<T>(
        &self,
        file: u64,
        direction: usize,
        operation: impl FnOnce(&Socket, &Network, &Cell<bool>) -> Result<T, Errno>,
    ) -> Result<T, Errno> {
        let open = self.get(file)?;
        let Source::Socket(socket) = &open.source else {
            return Err(if open.is_socket() {
                Errno::NotSupported
            } else {
                Errno::NotSocket
            });
        };
        self.count(&open, direction);
        operation(socket, self.network()?, &self.changed)
    }

    /// Accetta una connessione e restituisce anche l'indirizzo di chi si collega.
    pub(crate) fn accept(&mut self, file: u64, options: u64) -> Result<(u64, SocketAddr), Errno> {
        let (socket, remote) = self.with_socket(file, 0, |socket, _, _| socket.accept())?;
        let file = self.add(Source::Socket(socket), options)?;
        Ok((file, remote))
    }

    /// Un flusso senza spazio dà [`Errno::TryAgain`]: può attendere chi chiama.
    pub(crate) fn write(&mut self, file: u64, source: &[u8]) -> Result<usize, Errno> {
        let open = self.get(file)?;
        self.count(&open, 1);
        match &open.source {
            Source::Null | Source::Zero | Source::Random => Ok(source.len()),
            Source::Writer(_) => open.try_write(source),
            // Il mittente lo aggiunge `Linux::write_file`.
            Source::Link(_) => Err(Errno::Io),
            Source::Door(_) => Err(Errno::NotConnected),
            Source::Terminal(terminal) => {
                let result = terminal.output.try_write(source);
                result.map_err(|error| match error {
                    CallError::Busy => Errno::TryAgain,
                    _ => Errno::Io,
                })
            }
            Source::Console(master) => {
                let result = master.keys.try_write(source);
                result.map_err(|error| match error {
                    CallError::Busy => Errno::TryAgain,
                    _ => Errno::Io,
                })
            }
            Source::Reader(_) | Source::Directory { .. } | Source::Content(..) => {
                Err(Errno::BadFile)
            }
            Source::Sound(sound) => sound.write(source),
            Source::Pcm(pcm) => pcm.write(source),
            Source::SoundCard | Source::Shared(_) => Err(Errno::Invalid),
            Source::Socket(socket) => socket.send(self.network()?, source, None, &self.changed),
            // Se ne occupa `Linux::write_file`, che conosce la memoria del programma.
            Source::Local(_) | Source::Memory(..) => Err(Errno::Io),
            Source::Poll(_) | Source::Timer(_) => Err(Errno::Invalid),
            Source::Watcher(_) => Err(Errno::BadFile),
            Source::Counter(value, _) => {
                let added = u64::from_le_bytes(*source.first_chunk().ok_or(Errno::Invalid)?);
                if added == u64::MAX {
                    return Err(Errno::Invalid);
                }
                // Il massimo resta riservato, come su Linux.
                let sum = value.get().checked_add(added);
                value.set(sum.filter(|sum| *sum < u64::MAX).ok_or(Errno::TryAgain)?);
                // Con `EPOLLET` ogni aggiunta è una novità, anche se nessuno ha letto le precedenti: così `mio` e `tokio`
                // risvegliano il proprio thread.
                self.count(&open, 0);
                self.moved.borrow_mut().push(Rc::as_ptr(&open));
                Ok(8)
            }
            Source::File {
                folder,
                number,
                position,
            } => {
                let start = position.get();
                let count = self.write_file(*folder, *number, start, source)?;
                if !open.appends() {
                    position.set(start + count as u64);
                    return Ok(count);
                }
                let info = self.folders[*folder].info(*number);
                position.set(info.map_err(convert)?.length);
                Ok(count)
            }
        }
    }

    fn write_file(
        &mut self,
        folder: usize,
        number: u32,
        start: u64,
        source: &[u8],
    ) -> Result<usize, Errno> {
        let mut done = 0;
        while done < source.len() {
            let result = self.folders[folder].write(number, start + done as u64, &source[done..]);
            match result.map_err(convert_use) {
                Ok(0) => break,
                Ok(count) => done += count,
                Err(_) if done > 0 => break,
                Err(error) => return Err(error),
            }
        }
        Ok(done)
    }

    /// File con una posizione propria.
    fn positioned(&self, file: u64) -> Result<(usize, u32), Errno> {
        match self.get(file)?.source {
            Source::File { folder, number, .. } => Ok((folder, number)),
            Source::Directory { .. } => Err(Errno::IsDirectory),
            _ => Err(Errno::NoPosition),
        }
    }

    pub(crate) fn read_at(
        &mut self,
        file: u64,
        position: u64,
        target: &mut [u8],
    ) -> Result<usize, Errno> {
        match &self.get(file)?.source {
            Source::Memory(file, _) => return file.read(position, target),
            Source::Content(content, _) => return content.read(position, target),
            _ => {}
        }
        let (folder, number) = self.positioned(file)?;
        self.read_file(folder, number, position, target)
    }

    pub(crate) fn write_at(
        &mut self,
        file: u64,
        position: u64,
        source: &[u8],
    ) -> Result<usize, Errno> {
        if let Source::Shared(memory) = &self.get(file)?.source {
            let start = usize::try_from(position).map_err(|_| Errno::TooLarge)?;
            let end = start.checked_add(source.len()).ok_or(Errno::TooLarge)?;
            if end > memory.length() {
                return Err(Errno::NoSpace);
            }
            memory.write(start, source);
            return Ok(source.len());
        }
        let (folder, number) = self.positioned(file)?;
        self.write_file(folder, number, position, source)
    }

    pub(crate) fn seek(&mut self, file: u64, offset: i64, origin: u64) -> Result<u64, Errno> {
        const CURRENT: u64 = 1;
        const END: u64 = 2;
        let open = self.get(file)?;
        match &open.source {
            Source::File {
                folder,
                number,
                position,
            } => {
                let base = match origin {
                    0 => 0,
                    CURRENT => position.get(),
                    END => {
                        let info = self.folders[*folder].info(*number);
                        info.map_err(convert)?.length
                    }
                    _ => return Err(Errno::Invalid),
                };
                let new = base.checked_add_signed(offset);
                let new = new.filter(|new| *new <= i64::MAX as u64);
                position.set(new.ok_or(Errno::Invalid)?);
                Ok(position.get())
            }
            Source::Memory(file, position) => {
                let base = match origin {
                    0 => 0,
                    CURRENT => position.get(),
                    END => file.length(),
                    _ => return Err(Errno::Invalid),
                };
                let new = base.checked_add_signed(offset).ok_or(Errno::Invalid)?;
                position.set(new);
                Ok(new)
            }
            Source::Content(content, position) => {
                let base = match origin {
                    0 => 0,
                    CURRENT => position.get(),
                    END => content.length,
                    _ => return Err(Errno::Invalid),
                };
                let new = base.checked_add_signed(offset).ok_or(Errno::Invalid)?;
                position.set(new);
                Ok(new)
            }
            // Le posizioni sono quelle comunicate da `list`.
            Source::Directory { entries, position } if origin == 0 && offset >= 0 => {
                if offset == 0 {
                    entries.replace(None);
                }
                position.set(offset as usize);
                Ok(offset as u64)
            }
            Source::Directory { .. } => Err(Errno::Invalid),
            Source::Null | Source::Zero | Source::Random => Ok(0),
            _ => Err(Errno::NoPosition),
        }
    }

    /// Prossimi elementi di una cartella nel formato di Linux. Vuoto quando sono finiti.
    pub(crate) fn list(&mut self, file: u64, limit: usize) -> Result<Vec<u8>, Errno> {
        let open = self.get(file)?;
        let Source::Directory { entries, position } = &open.source else {
            return Err(Errno::NotDirectory);
        };
        if entries.borrow().is_none() {
            entries.replace(Some(self.entries(&open.path)?));
        }
        let entries = entries.borrow();
        let rest = entries.as_deref().unwrap_or_default();
        let rest = rest.get(position.get()..).unwrap_or_default();
        let mut target = Vec::new();
        for entry in rest {
            let next = position.get() as u64 + 1;
            if !push_entry(
                &mut target,
                limit,
                &entry.name,
                entry.node,
                entry.kind,
                next,
            ) {
                // Neanche il primo ha trovato posto.
                if target.is_empty() {
                    return Err(Errno::Invalid);
                }
                break;
            }
            position.set(next as usize);
        }
        Ok(target)
    }

    fn entries(&mut self, path: &[u8]) -> Result<Vec<Entry>, Errno> {
        let directory = |name: &[u8], node| Entry {
            name: name.to_vec(),
            node,
            kind: FileKind::Directory,
        };
        let mut result = vec![directory(b".", 1), directory(b"..", 1)];
        if path == OWN_FILES {
            let table = self.table.iter().enumerate();
            let open = table.filter(|(_, slot)| slot.is_some());
            result.extend(open.map(|(number, _)| Entry {
                name: format!("{number}").into_bytes(),
                node: number as u64 + 2,
                kind: FileKind::Link,
            }));
            return Ok(result);
        }
        let Place::Folder(folder, rest) = self.paths.find(path) else {
            let names = self.paths.children(path);
            result.extend(names.into_iter().map(|name| directory(name, 1)));
            return Ok(result);
        };
        let client = &mut self.folders[folder];
        let (number, _) = client.open(Options::READ, rest).map_err(convert)?;
        let mut buffer = vec![0; PAGE as usize];
        let mut position = Position::Start;
        let mut outcome = Ok(());
        while position != Position::End {
            match client.list(number, &mut position, &mut buffer) {
                Ok(length) => {
                    let mut rest = &buffer[..length];
                    while let Some((name, node, kind, next)) = entries::decode(rest) {
                        result.push(Entry {
                            name: name.to_vec(),
                            node: node.0,
                            kind: convert_kind(kind),
                        });
                        rest = next;
                    }
                }
                Err(error) => {
                    outcome = Err(convert(error));
                    break;
                }
            }
        }
        client.close(number).map_err(convert)?;
        let links = self.links.keys().filter(|link| parent(link) == path);
        result.extend(links.map(|link| Entry {
            name: link[parent(link).len() + 1..].to_vec(),
            node: 1,
            kind: FileKind::Link,
        }));
        outcome.map(|()| result)
    }

    /// Nome, tipo e numero di ciò che c'è in una cartella.
    pub(crate) fn names(
        &mut self,
        path: &[u8],
    ) -> Result<impl Iterator<Item = (Vec<u8>, FileKind, u64)> + use<>, Errno> {
        let entries = self.entries(path)?.into_iter();
        // I primi due sono la cartella stessa e quella che la contiene.
        Ok(entries
            .skip(2)
            .map(|entry| (entry.name, entry.kind, entry.node)))
    }

    /// Aggiunge un file con le notizie su altri, che osserva da solo.
    pub(crate) fn create_watcher(&mut self, options: u64) -> Result<u64, Errno> {
        let watcher = Rc::new(Watcher::default());
        self.watchers.push(Rc::downgrade(&watcher));
        self.add(Source::Watcher(watcher), options)
    }

    /// Confronta i file osservati, se è ora. Va chiamata prima di leggere le notizie o di attenderle.
    pub(crate) fn look(&mut self) {
        for index in (0..self.watchers.len()).rev() {
            match self.watchers[index].upgrade() {
                Some(watcher) => watcher.look(self),
                None => drop(self.watchers.swap_remove(index)),
            }
        }
    }

    pub(crate) fn set_length(&mut self, file: u64, length: u64) -> Result<(), Errno> {
        let (folder, number) = self.positioned(file).map_err(|_| Errno::Invalid)?;
        let result = self.folders[folder].set_length(number, length);
        result.map_err(convert)
    }

    pub(crate) fn sync(&mut self, file: u64) -> Result<(), Errno> {
        match self.get(file)?.source {
            Source::File { folder, .. } => self.folders[folder].sync().map_err(convert),
            Source::Directory { .. } => self.sync_all(),
            _ => Err(Errno::Invalid),
        }
    }

    pub(crate) fn sync_all(&mut self) -> Result<(), Errno> {
        // Una cartella in sola lettura non ha nulla da salvare.
        for folder in &mut self.folders {
            match folder.sync().map_err(convert) {
                Ok(()) | Err(Errno::Access) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    pub(crate) fn create_directory(&mut self, path: &[u8]) -> Result<(), Errno> {
        let (folder, rest) = match self.place(path) {
            // Chi crea tutte le cartelle di un percorso si aspetta di trovare le prime.
            Err(Errno::ReadOnly) => return Err(Errno::Exists),
            place => place?,
        };
        if rest.is_empty() {
            return Err(Errno::Exists);
        }
        let result = self.folders[folder].create_directory(rest);
        result.map_err(convert)
    }

    pub(crate) fn remove(&mut self, path: &[u8], is_directory: bool) -> Result<(), Errno> {
        if !is_directory
            && (self.in_memory.remove(path).is_some() || self.links.remove(path).is_some())
        {
            return Ok(());
        }
        let (folder, rest) = self.place(path)?;
        if rest.is_empty() {
            return Err(Errno::Access);
        }
        let kind = if is_directory {
            Kind::Directory
        } else {
            Kind::File
        };
        let result = self.folders[folder].remove(kind, rest);
        result.map_err(convert)
    }

    /// Con `is_new` la destinazione non deve esistere.
    pub(crate) fn rename(&mut self, from: &[u8], to: &[u8], is_new: bool) -> Result<(), Errno> {
        let has_links = self.links.contains_key(from) || self.links.contains_key(to);
        let (folder, from) = self.place(from)?;
        let (other, to) = self.place(to)?;
        if folder != other {
            return Err(Errno::OtherDevice);
        }
        if has_links {
            return Err(Errno::Permission);
        }
        let folder = &mut self.folders[folder];
        let result = if is_new {
            folder.rename_new(from, to)
        } else {
            folder.rename(from, to)
        };
        result.map_err(convert)
    }

    pub(crate) fn set_directory(&mut self, path: Vec<u8>) -> Result<(), Errno> {
        if self.describe_path(path.clone(), true)?.kind != FileKind::Directory {
            return Err(Errno::NotDirectory);
        }
        self.paths.current = path;
        Ok(())
    }

    /// Percorso di una cartella aperta.
    pub(crate) fn directory(&self, file: u64) -> Result<Vec<u8>, Errno> {
        let open = self.get(file)?;
        match open.source {
            Source::Directory { .. } => Ok(open.path.clone()),
            _ => Err(Errno::NotDirectory),
        }
    }

    /// Destinazione di un collegamento, tra quelli di [`Self::follow`].
    pub(crate) fn read_link(&mut self, path: Vec<u8>) -> Result<Vec<u8>, Errno> {
        if path == EXECUTABLE {
            return Ok(self.program.clone());
        }
        if let Some(file) = descriptor(&path) {
            let open = self.get(file).map_err(|_| Errno::NotFound)?;
            return Ok(match open.source {
                Source::Terminal(_) => TERMINAL.to_vec(),
                // Come su Linux, un nome che non si può aprire.
                _ if open.path.is_empty() => format!("anon_inode:[{file}]").into_bytes(),
                _ => open.path.clone(),
            });
        }
        if let Some(target) = self.links.get(&path) {
            return Ok(target.clone());
        }
        self.describe_path(path, true)?;
        Err(Errno::Invalid)
    }

    /// Crea un collegamento verso ciò che non esiste: per molti programmi è un appunto, che dice per esempio chi usa una
    /// cartella. Dura quanto il programma. Uno verso un file sparirebbe con lui, quindi si rifiuta.
    pub(crate) fn link(&mut self, target: Vec<u8>, path: Vec<u8>) -> Result<(), Errno> {
        const MAX_LINKS: usize = 64;
        if self.describe_path(path.clone(), false).is_ok() {
            return Err(Errno::Exists);
        }
        self.place(&path)?;
        self.describe_path(parent(&path).to_vec(), true)?;
        let is_present = self.describe_path(beside(&path, &target), true).is_ok();
        if target.is_empty() || is_present || self.links.len() == MAX_LINKS {
            return Err(Errno::Permission);
        }
        self.links.insert(path, target);
        Ok(())
    }

    pub(crate) fn save(&self) -> Saved {
        Saved {
            table: self.table.clone(),
            current: self.paths.current.clone(),
        }
    }

    pub(crate) fn restore(&mut self, saved: Saved) {
        self.paths.current = saved.current;
        let table = core::mem::replace(&mut self.table, saved.table);
        for slot in table.into_iter().flatten() {
            self.release(slot.open);
        }
    }

    /// Chiude ciò che non deve passare a un altro programma.
    pub(crate) fn close_on_exec(&mut self) {
        for index in 0..self.table.len() {
            let slot = &mut self.table[index];
            if let Some(slot) = slot.take_if(|slot| slot.closes_on_exec) {
                self.release(slot.open);
            }
        }
    }

    /// Nuovi canali per le stesse cartelle, con gli stessi diritti.
    pub(crate) fn share(&mut self) -> Result<Vec<(Vec<u8>, Channel)>, Errno> {
        let write = Access {
            read: false,
            write: true,
        };
        let mut result = Vec::new();
        for (folder, name) in self.folders.iter_mut().zip(self.paths.folders()) {
            let mut shared = Err(Errno::Access);
            for access in [Access::ALL, Access::READ, write] {
                if shared.as_ref().err() == Some(&Errno::Access) {
                    shared = folder.share(access, b"").map_err(convert);
                }
            }
            result.push((name.clone(), shared?));
        }
        Ok(result)
    }

    /// File da consegnare a un nuovo processo, nel formato letto da [`Self::inherit`].
    ///
    /// `is_copy` se l'altro processo è una copia di questo: allora passano anche quelli che si chiudono con un
    /// nuovo programma.
    ///
    /// `member` è il numero che avrà nel terminale con quel percorso.
    pub(crate) fn inheritance(
        &self,
        is_copy: bool,
        member: Option<(Vec<u8>, u64)>,
    ) -> Result<Vec<Carried>, Errno> {
        let mut result = Vec::new();
        if let Some((path, number)) = member {
            let words = [number, 0, 0, 0, carried::MEMBER, 0];
            let mut data: Vec<u8> = words.into_iter().flat_map(u64::to_le_bytes).collect();
            data.extend_from_slice(&path);
            result.push(Carried {
                data,
                handles: Vec::new(),
            });
        }
        for (number, slot) in self.table.iter().enumerate() {
            let Some(Descriptor {
                open,
                closes_on_exec,
            }) = slot
            else {
                continue;
            };
            if *closes_on_exec && !is_copy {
                continue;
            }
            // Lo stato degli altri appartiene a un solo processo.
            match open.export(number as u64, *closes_on_exec) {
                Ok(carried) => result.push(carried),
                Err(Errno::NotSupported) => {}
                Err(error) => return Err(error),
            }
        }
        for name in &self.names {
            let words = [0, 0, name.owner, 0, carried::NAME, 0];
            let mut data: Vec<u8> = words.into_iter().flat_map(u64::to_le_bytes).collect();
            data.extend_from_slice(&name.path);
            let sender = name.sender.try_clone().map_err(|_| Errno::TooManyFiles)?;
            result.push(Carried {
                data,
                handles: vec![sender.0],
            });
        }
        for (key, fixed) in &self.fixed {
            let words = [0, 0, 0, 0, carried::FIXED, 0].into_iter().chain(*key);
            let pages = fixed.0.try_clone().map_err(|_| Errno::TooManyFiles)?;
            result.push(Carried {
                data: words.flat_map(u64::to_le_bytes).collect(),
                handles: vec![pages.0],
            });
        }
        Ok(result)
    }

    /// Riceve i file aperti da chi ha avviato questo processo. Uno che nel frattempo non esiste più resta
    /// chiuso.
    ///
    /// Con `fills` i primi tre descrittori restano comunque in uso, come se il programma leggesse da un flusso vuoto.
    pub(crate) fn inherit(&mut self, files: Vec<Carried>, fills: bool) -> Option<()> {
        if files.is_empty() {
            return Some(());
        }
        // Mancano quelli che l'altro programma aveva chiuso.
        for number in 0..3 {
            self.close(number).ok()?;
        }
        for file in files {
            let ([number, _, owner, closes, kind, _], path) = description(&file.data)?;
            if kind == carried::NAME {
                let path = path.to_vec();
                self.names.push(Name {
                    path,
                    sender: Sender(file.handles.into_iter().next()?),
                    owner,
                });
                continue;
            }
            if kind == carried::MEMBER {
                self.membership = Some((path.to_vec(), number));
                continue;
            }
            if kind == carried::FIXED {
                let mut key = FixedKey::default();
                for (word, bytes) in key.iter_mut().zip(path.as_chunks().0) {
                    *word = u64::from_le_bytes(*bytes);
                }
                let pages = SharedPages(file.handles.into_iter().next()?);
                self.fixed.insert(key, Rc::new(Fixed(pages)));
                continue;
            }
            let number = usize::try_from(number)
                .ok()
                .filter(|number| *number < MAX_FILES)?;
            match self.import(file)? {
                Some(open) => self.put(number, open, closes != 0),
                None if fills && number < 3 => self.put(number, Open::empty(), false),
                None => {}
            }
        }
        Some(())
    }

    /// Ricostruisce un file aperto da un altro processo. Con `Some(None)` non esiste più.
    pub(crate) fn import(&mut self, file: Carried) -> Option<Option<Rc<Open>>> {
        let ([_, options, value, _, kind, extra], path) = description(&file.data)?;
        let mut handles = file.handles.into_iter();
        let source = match kind {
            carried::PATH => {
                let result = if path.is_empty() {
                    Err(Errno::NotFound)
                } else {
                    self.open(path.to_vec(), options)
                };
                let Ok(file) = result else {
                    // Chi l'ha inviato ne ha aggiunto il contenuto.
                    let length = extra.checked_sub(1);
                    return Some(length.map(|length| {
                        let fixed = handles
                            .next()
                            .map(|pages| Rc::new(Fixed(SharedPages(pages))));
                        let content = Rc::new(Content::new(fixed, length));
                        Open::unnamed(Source::Content(content, Cell::new(value)), options)
                    }));
                };
                // Un terminale non ha una posizione.
                if value != 0 {
                    self.seek(file, value as i64, 0).ok()?;
                }
                let open = self.table[index(file)].take()?.open;
                open.is_inherited.set(true);
                return Some(Some(open));
            }
            carried::READER => Source::Reader(Reader(handles.next()?)),
            carried::WRITER => Source::Writer(Writer(handles.next()?)),
            carried::LINK | carried::DOOR => {
                let (taker, sender) = (Taker(handles.next()?), Sender(handles.next()?));
                let link_kind = LinkKind::from_number(extra & 0xff)?;
                let link = Link::new(taker, sender, link_kind, value);
                link.set_state(extra >> 8);
                match kind {
                    carried::DOOR => Source::Door(link),
                    _ => Source::Link(link),
                }
            }
            carried::MEMORY => {
                let pages = SharedPages(handles.next()?);
                let file = MemoryFile::from_pages(pages, extra != 0);
                Source::Memory(Rc::new(file), Cell::new(value))
            }
            carried::COUNTER => Source::Counter(Cell::new(value), extra != 0),
            carried::TERMINAL => {
                // Lo stesso per ogni descrittore, con un solo collegamento.
                let terminal = match self.console(path) {
                    Some(Ok(terminal)) => terminal,
                    _ => {
                        let channel = Channel(handles.next()?);
                        Rc::new(Terminal::connect(channel).ok()?)
                    }
                };
                return Some(Some(Rc::new(Open {
                    path: path.to_vec(),
                    ..Rc::into_inner(Open::unnamed(Source::Terminal(terminal), options))?
                })));
            }
            _ => return None,
        };
        Some(Some(Open::unnamed(source, options)))
    }

    /// Il contenuto di un file che non cambia, in comune con gli altri processi. `None` se non conviene o non è possibile:
    /// allora si copia ciò che serve.
    pub(crate) fn fixed(&mut self, file: u64) -> Option<Rc<Fixed>> {
        match &self.get(file).ok()?.source {
            Source::File { folder, number, .. } => self.fixed_file(*folder, *number),
            Source::Content(content, _) => content.fixed().cloned(),
            _ => None,
        }
    }

    /// Mette da parte il contenuto attuale di un file, se è di una cartella e si può leggere.
    fn content(&mut self, open: &Open) -> Option<Content> {
        let Source::File { folder, number, .. } = open.source else {
            return None;
        };
        if open.flags() & flags::ACCESS == flags::WRITE_ONLY {
            return None;
        }
        let length = self.folders[folder].info(number).ok()?.length;
        if length == 0 {
            return Some(Content::new(None, 0));
        }
        if length > MAX_CONTENT {
            return None;
        }
        let fixed = match self.fixed_file(folder, number) {
            Some(fixed) => fixed,
            None => Rc::new(self.read_fixed(folder, number, length)?),
        };
        Some(Content::new(Some(fixed), length))
    }

    /// Come [`Open::export`], anche per chi non vede le cartelle.
    pub(crate) fn export(&mut self, open: &Open) -> Result<Carried, Errno> {
        let mut carried = open.export(0, false)?;
        if self.sends_content
            && open.flags() & flags::ACCESS == flags::READ_ONLY
            && let Some(content) = self.content(open)
        {
            if let Some(fixed) = content.fixed() {
                let copy = fixed.0.0.duplicate(CONTENT_RIGHTS);
                carried.handles.push(copy.map_err(|_| Errno::TooManyFiles)?);
            }
            // L'ultimo numero di `description`.
            carried.data[40..48].copy_from_slice(&(content.length + 1).to_le_bytes());
        }
        Ok(carried)
    }

    /// Rinuncia per sempre a tutte le cartelle, ai nomi delle prese e ai servizi che si raggiungono con un percorso. I file
    /// già aperti si possono ancora leggere.
    pub(crate) fn detach(&mut self) {
        let table = self.table.iter().flatten();
        let files: Vec<_> = table
            .filter(|slot| matches!(slot.open.source, Source::File { .. }))
            .map(|slot| Rc::clone(&slot.open))
            .collect();
        for open in files {
            let position = match &open.source {
                Source::File { position, .. } => position.get(),
                _ => 0,
            };
            let source = match self.content(&open) {
                Some(content) => Source::Content(Rc::new(content), Cell::new(position)),
                // Per esempio aperto solo per scrivere: da qui non può più arrivare a un disco.
                None => Source::Content(Rc::new(Content::new(None, 0)), Cell::new(0)),
            };
            self.replace(&open, source);
        }
        self.is_detached = true;
        self.has_locks = false;
        self.folders.clear();
        self.are_fixed.clear();
        self.paths = Paths::new([], b"/");
        self.names.clear();
        self.in_memory.clear();
        self.links.clear();
        self.watchers.clear();
        self.terminal = None;
        self.membership = None;
        self.services.audio = None;
        self.services.display = None;
        self.services.shared = None;
    }

    pub(crate) fn is_detached(&self) -> bool {
        self.is_detached
    }

    pub(crate) fn has_network(&self) -> bool {
        self.services.network.is_some()
    }

    pub(crate) fn leave_network(&mut self) {
        self.services.network = None;
    }

    fn fixed_file(&mut self, folder: usize, number: u32) -> Option<Rc<Fixed>> {
        let info = self.folders[folder].info(number).ok()?;
        if info.length < SMALLEST_FIXED || !self.is_fixed(folder) {
            return None;
        }
        let key = [folder as u64, info.node.0, info.length, info.modified];
        if let Some(fixed) = self.fixed.get(&key) {
            return Some(Rc::clone(fixed));
        }
        if self.fixed.len() == MAX_FIXED {
            return None;
        }
        let fixed = Rc::new(self.read_fixed(folder, number, info.length)?);
        self.fixed.insert(key, Rc::clone(&fixed));
        Some(fixed)
    }

    fn read_fixed(&mut self, folder: usize, number: u32, length: u64) -> Option<Fixed> {
        let read = |target: &mut [u8]| match self.read_file(folder, number, 0, target) {
            Ok(count) if count == target.len() => Ok(()),
            _ => Err(Errno::Io),
        };
        Fixed::new(length, read).ok()
    }

    /// Nessun programma può modificare la cartella attraverso questo processo.
    fn is_fixed(&mut self, folder: usize) -> bool {
        let count = self.folders.len();
        self.are_fixed.resize(count, None);
        if let Some(is_fixed) = self.are_fixed[folder] {
            return is_fixed;
        }
        let write = Access {
            read: false,
            write: true,
        };
        let result = self.folders[folder].share(write, b"").map_err(convert);
        let is_fixed = matches!(result, Err(Errno::Access));
        self.are_fixed[folder] = Some(is_fixed);
        is_fixed
    }

    pub(crate) fn read_whole(&mut self, path: &[u8]) -> Result<Vec<u8>, Errno> {
        let file = self.open(path.to_vec(), flags::CLOSE_ON_EXEC)?;
        let result = self.describe(file).and_then(|info| {
            let mut content = vec![0; info.length as usize];
            let count = self.read(file, &mut content)?;
            content.truncate(count);
            Ok(content)
        });
        self.close(file)?;
        result
    }

    /// Avvisa chi ha avviato il programma, se può.
    pub(crate) fn report(&mut self, text: &str) {
        if let Ok(open) = self.get(2)
            && let (Source::Writer(writer), _) | (_, Some(writer)) = (
                &open.source,
                self.terminal.as_ref().map(|terminal| &terminal.output),
            )
        {
            for part in ["nova-linux: ", text, "\n"] {
                let _ = writer.write(part.as_bytes());
            }
        }
    }
}

/// Chi riceve il contenuto di un file lo può leggere, e passare ad altri.
const CONTENT_RIGHTS: Rights = Rights(Rights::READ.0 | Rights::TRANSFER.0 | Rights::DUPLICATE.0);

/// Tipi di file che possono passare a un altro processo, vedere [`Open::export`].
mod carried {
    pub(super) const PATH: u64 = 0;
    pub(super) const READER: u64 = 1;
    pub(super) const WRITER: u64 = 2;
    pub(super) const LINK: u64 = 3;
    pub(super) const MEMORY: u64 = 4;
    pub(super) const COUNTER: u64 = 5;
    pub(super) const DOOR: u64 = 6;
    /// Non è un file: vedere [`super::Name`].
    pub(super) const NAME: u64 = 7;
    /// Nemmeno questo: vedere [`super::Files::fixed`].
    pub(super) const FIXED: u64 = 8;
    pub(super) const TERMINAL: u64 = 9;
    /// Nemmeno questo: vedere [`super::Files::membership`].
    pub(super) const MEMBER: u64 = 10;
}

/// Divide ciò che scrive [`Open::export`]: descrittore, opzioni, posizione, chiusura con un nuovo programma, tipo e altro
/// numero, che dipende dal tipo. Poi il percorso.
fn description(data: &[u8]) -> Option<([u64; 6], &[u8])> {
    let (head, path) = data.split_first_chunk::<48>()?;
    let mut words = [0; 6];
    for (word, bytes) in words.iter_mut().zip(head.as_chunks().0) {
        *word = u64::from_le_bytes(*bytes);
    }
    Some((words, path))
}

impl Open {
    /// Ciò che serve a un altro processo per avere questo file, con [`Files::import`].
    ///
    /// Un file di una cartella si riapre: i due processi partono dalla stessa posizione, che poi non è più in comune. Lo
    /// stesso vale per il numero di `eventfd`.
    pub(crate) fn export(&self, number: u64, closes: bool) -> Result<Carried, Errno> {
        let failed = |_| Errno::TooManyFiles;
        let mut handles = Vec::new();
        let (kind, value, extra) = match &self.source {
            Source::Reader(reader) => {
                handles.push(reader.try_clone().map_err(failed)?.0);
                (carried::READER, 0, 0)
            }
            Source::Writer(writer) => {
                handles.push(writer.try_clone().map_err(failed)?.0);
                (carried::WRITER, 0, 0)
            }
            Source::Link(link) | Source::Door(link) => {
                handles.push(link.taker.try_clone().map_err(failed)?.0);
                handles.push(link.sender.try_clone().map_err(failed)?.0);
                let extra = link.kind as u64 | link.state() << 8;
                let kind = match &self.source {
                    Source::Door(_) => carried::DOOR,
                    _ => carried::LINK,
                };
                (kind, link.peer, extra)
            }
            Source::Memory(file, position) => {
                let is_read_only = self.flags() & flags::ACCESS == flags::READ_ONLY;
                handles.push(file.share(is_read_only).map_err(failed)?);
                (carried::MEMORY, position.get(), is_read_only.into())
            }
            // Un percorso che non esiste: chi lo riceve trova subito il contenuto.
            Source::Content(content, position) => {
                if let Some(fixed) = content.fixed() {
                    handles.push(fixed.0.0.duplicate(CONTENT_RIGHTS).map_err(failed)?);
                }
                (carried::PATH, position.get(), content.length + 1)
            }
            Source::Counter(value, is_single) => {
                (carried::COUNTER, value.get(), (*is_single).into())
            }
            Source::Terminal(terminal) if self.path != TERMINAL => {
                handles.push(terminal.share().map_err(|_| Errno::Io)?.0);
                (carried::TERMINAL, 0, 0)
            }
            Source::Socket(_)
            | Source::Local(_)
            | Source::Shared(_)
            | Source::Console(_)
            | Source::Poll(_)
            | Source::Timer(_)
            | Source::Watcher(_) => return Err(Errno::NotSupported),
            Source::File { position, .. } => (carried::PATH, position.get(), 0),
            _ => (carried::PATH, 0, 0),
        };
        // Un flusso assente non ha un percorso, ma si comporta come questo.
        let path = match (&self.path[..], kind) {
            _ if matches!(self.source, Source::Content(..)) => &[],
            (b"", carried::PATH) => &b"/dev/null"[..],
            (path, _) => path,
        };
        let words = [number, self.flags(), value, closes.into(), kind, extra];
        let mut data: Vec<u8> = words.into_iter().flat_map(u64::to_le_bytes).collect();
        data.extend_from_slice(path);
        Ok(Carried { data, handles })
    }

    fn unnamed(source: Source, flags: u64) -> Rc<Self> {
        Rc::new(Self {
            source,
            path: Vec::new(),
            flags: Cell::new(flags),
            operations: Default::default(),
            position_waiters: RefCell::default(),
            is_inherited: Cell::new(false),
        })
    }

    pub(crate) fn in_memory(file: Rc<MemoryFile>) -> Rc<Self> {
        Self::unnamed(Source::Memory(file, Cell::new(0)), flags::READ_WRITE)
    }

    pub(crate) fn empty() -> Rc<Self> {
        Self::unnamed(Source::Null, flags::READ_ONLY)
    }

    pub(crate) fn memory(&self) -> Option<&Rc<MemoryFile>> {
        match &self.source {
            Source::Memory(file, _) => Some(file),
            _ => None,
        }
    }

    /// Un file in memoria che si può modificare, se è di questo tipo.
    pub(crate) fn memory_to_write(&self) -> Result<Option<MemoryAt<'_>>, Errno> {
        match &self.source {
            Source::Memory(..) if self.flags() & flags::ACCESS == flags::READ_ONLY => {
                Err(Errno::BadFile)
            }
            Source::Memory(file, position) => Ok(Some((file, position))),
            _ => Ok(None),
        }
    }

    /// Scrive in un flusso i byte che trovano posto.
    pub(crate) fn try_write(&self, source: &[u8]) -> Result<usize, Errno> {
        let writer = match &self.source {
            Source::Writer(writer) => writer,
            Source::Link(link) => return link.send(source, Vec::new(), 0),
            _ => return Err(Errno::BadFile),
        };
        writer.try_write(source).map_err(|error| match error {
            CallError::Busy => Errno::TryAgain,
            CallError::Closed => Errno::Pipe,
            _ => Errno::Io,
        })
    }

    /// Attesa massima scelta dal programma, in lettura o in scrittura.
    pub(crate) fn timeout(&self, writes: bool) -> Option<Duration> {
        match &self.source {
            Source::Socket(socket) => socket.timeouts[usize::from(writes)].get(),
            Source::Link(link) => link.timeouts[usize::from(writes)].get(),
            _ => None,
        }
    }

    /// Oggetti da attendere perché accadano gli eventi.
    pub(crate) fn handles(&self, wanted: u16) -> [Option<&Handle>; 2] {
        let single = match &self.source {
            Source::Link(link) => return link.handles(wanted),
            Source::Door(link) => return link.handles(wanted & INPUT),
            Source::Terminal(terminal) => {
                return [
                    (wanted & INPUT != 0).then_some(&terminal.ready.0),
                    (wanted & OUTPUT != 0).then_some(&terminal.output.0),
                ];
            }
            Source::Console(master) => {
                return [
                    (wanted & INPUT != 0).then_some(&master.shown.0),
                    (wanted & OUTPUT != 0).then_some(&master.keys.0),
                ];
            }
            Source::Reader(reader) => Some(&reader.0),
            Source::Writer(writer) => Some(&writer.0),
            _ => None,
        };
        [single, None]
    }

    /// Vuoto per i file senza nome.
    pub(crate) fn path(&self) -> &[u8] {
        &self.path
    }

    pub(crate) fn is_socket(&self) -> bool {
        matches!(
            self.source,
            Source::Link(_) | Source::Socket(_) | Source::Local(_) | Source::Door(_)
        )
    }

    /// Una chiamata attende i dati o lo spazio che mancano.
    pub(crate) fn waits(&self) -> bool {
        self.flags.get() & flags::NO_WAIT == 0
    }

    /// Ogni scrittura va in fondo al file.
    pub(crate) fn appends(&self) -> bool {
        self.flags.get() & flags::APPEND != 0
    }

    fn position(&self) -> u64 {
        match &self.source {
            Source::File { position, .. } => position.get(),
            _ => 0,
        }
    }

    pub(crate) fn flags(&self) -> u64 {
        self.flags.get()
    }

    /// Cambia le sole opzioni modificabili dopo l'apertura.
    pub(crate) fn set_flags(&self, new: u64) {
        let old = self.flags.get();
        self.flags.set(old & !flags::NO_WAIT | new & flags::NO_WAIT);
    }
}

fn memory_record(file: &Rc<MemoryFile>) -> FileRecord {
    let node = Rc::as_ptr(file).addr() as u64;
    record(FileKind::Regular, 0, node, file.length(), 0)
}

pub(crate) fn record(
    kind: FileKind,
    device: u32,
    node: u64,
    length: u64,
    modified: u64,
) -> FileRecord {
    FileRecord {
        kind,
        device,
        node,
        length,
        modified,
        owner: USER as u32,
        links: 1,
    }
}

pub(crate) fn container() -> FileRecord {
    record(FileKind::Directory, 0, 1, 0, 0)
}

fn file_record(folder: usize, info: Info) -> FileRecord {
    let kind = convert_kind(info.kind);
    // Cartelle concesse diverse possono avere elementi con lo stesso numero.
    let device = folder as u32 + 1;
    record(kind, device, info.node.0, info.length, info.modified)
}
