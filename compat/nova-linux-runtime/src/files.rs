//! File aperti: quelli delle cartelle concesse, i flussi e i pochi dispositivi che i programmi si aspettano.

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::time::Duration;

use nova_linux_abi::{Errno, FileKind, FileRecord, PAGE, Paths, Place, absolute, push_entry};
use nova_program::files::{
    self, Access, FileError, Folder, Info, Kind, Options, Position, Refusal, entries,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::pipe::{self, Reader, Writer};

use crate::calls::USER;
use crate::startup::Inherited;

/// Memoria per i contenuti dei file, per ogni cartella concessa.
const TRANSFER: usize = 256 * 1024;
/// Descrittori di un programma.
pub(crate) const MAX_FILES: usize = 1024;

/// Opzioni di apertura di Linux.
pub(crate) mod flags {
    pub(crate) const ACCESS: u64 = 3;
    pub(crate) const WRITE_ONLY: u64 = 1;
    pub(crate) const READ_WRITE: u64 = 2;
    pub(crate) const CREATE: u64 = 0o100;
    pub(crate) const NEW: u64 = 0o200;
    pub(crate) const TRUNCATE: u64 = 0o1000;
    pub(crate) const APPEND: u64 = 0o2000;
    pub(crate) const NO_WAIT: u64 = 0o4000;
    pub(crate) const DIRECTORY: u64 = 0o200_000;
    pub(crate) const CLOSE_ON_EXEC: u64 = 0o2_000_000;
}

const EXECUTABLE: &[u8] = b"/proc/self/exe";

pub(crate) enum Source {
    /// `/dev/null`, anche al posto di un flusso che chi ha avviato il programma non ha collegato.
    Null,
    Zero,
    Random,
    Reader(Reader),
    Writer(Writer),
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

pub(crate) struct Files {
    pub(crate) paths: Paths,
    folders: Vec<Folder>,
    table: Vec<Option<Descriptor>>,
    /// Percorso del programma in esecuzione.
    program: Vec<u8>,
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
    /// `streams` diventano i descrittori 0, 1 e 2.
    pub(crate) fn new(
        folders: Vec<(Vec<u8>, Channel)>,
        current: &[u8],
        streams: [Source; 3],
    ) -> Result<Self, Errno> {
        let mut names = Vec::new();
        let mut clients = Vec::new();
        for (name, channel) in folders {
            clients.push(Folder::new(channel, TRANSFER).map_err(convert)?);
            names.push(name);
        }
        let table = streams.map(|source| {
            let options = match source {
                Source::Reader(_) => 0,
                Source::Writer(_) => flags::WRITE_ONLY,
                _ => flags::READ_WRITE,
            };
            Some(Descriptor {
                open: Rc::new(Open {
                    source,
                    path: Vec::new(),
                    flags: Cell::new(options),
                }),
                closes_on_exec: false,
            })
        });
        Ok(Self {
            paths: Paths::new(names, current),
            folders: clients,
            table: table.into(),
            program: Vec::new(),
        })
    }

    pub(crate) fn set_program(&mut self, path: &[u8]) {
        self.program = absolute(&self.paths.current, path);
    }

    fn slot(&self, file: u64) -> Result<&Descriptor, Errno> {
        let slot = usize::try_from(file)
            .ok()
            .and_then(|file| self.table.get(file));
        slot.and_then(Option::as_ref).ok_or(Errno::BadFile)
    }

    pub(crate) fn get(&self, file: u64) -> Result<Rc<Open>, Errno> {
        self.slot(file).map(|slot| Rc::clone(&slot.open))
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

    /// Rinuncia a un riferimento. Dopo l'ultimo chiude il file.
    fn release(&mut self, open: Rc<Open>) {
        if let Some(Open {
            source: Source::File { folder, number, .. },
            ..
        }) = Rc::into_inner(open)
        {
            // Un errore non cambia nulla per il programma: il descrittore non esiste più.
            let _ = self.folders[folder].close(number);
        }
    }

    pub(crate) fn close(&mut self, file: u64) -> Result<(), Errno> {
        self.slot(file)?;
        // `slot` ha controllato il numero.
        if let Some(slot) = self.table[file as usize].take() {
            self.release(slot.open);
        }
        Ok(())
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
        let index = usize::try_from(target)
            .ok()
            .filter(|index| *index < MAX_FILES);
        self.put(index.ok_or(Errno::BadFile)?, open, closes);
        Ok(target)
    }

    pub(crate) fn closes_on_exec(&self, file: u64) -> Result<bool, Errno> {
        self.slot(file).map(|slot| slot.closes_on_exec)
    }

    pub(crate) fn set_closes_on_exec(&mut self, file: u64, value: bool) -> Result<(), Errno> {
        self.slot(file)?;
        if let Some(slot) = &mut self.table[file as usize] {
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
        let closes = options & flags::CLOSE_ON_EXEC != 0;
        let open = |source, access| {
            Rc::new(Open {
                source,
                path: Vec::new(),
                flags: Cell::new(access | options & flags::NO_WAIT),
            })
        };
        let input = self.insert(open(Source::Reader(reader), 0), closes, 0)?;
        let writer = open(Source::Writer(writer), flags::WRITE_ONLY);
        match self.insert(writer, closes, 0) {
            Ok(output) => Ok([input, output]),
            Err(error) => {
                self.close(input)?;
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
            return Ok(absolute(&self.paths.current, path));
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

    /// `path` dev'essere assoluto. `/proc/self/exe` diventa il programma.
    fn follow(&self, path: Vec<u8>) -> Vec<u8> {
        if path == EXECUTABLE {
            self.program.clone()
        } else {
            path
        }
    }

    pub(crate) fn open(&mut self, path: Vec<u8>, options: u64) -> Result<u64, Errno> {
        let path = self.follow(path);
        let has = |flag| options & flag != 0;
        let access = options & flags::ACCESS;
        let writes = access == flags::WRITE_ONLY || access == flags::READ_WRITE;
        let directory = || Source::Directory {
            entries: RefCell::new(None),
            position: Cell::new(0),
        };
        let source = if path == b"/dev/tty" {
            return Err(Errno::NoTerminal);
        } else if let Some(source) = device(&path) {
            source
        } else {
            match self.paths.find(&path) {
                Place::Nowhere if has(flags::CREATE) => return Err(Errno::Access),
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
                    let (number, info) = client.open(request, rest).map_err(convert)?;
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
        if path == EXECUTABLE && !follows {
            return Ok(record(FileKind::Link, 0, 1, 0, 0));
        }
        let path = self.follow(path);
        if device(&path).is_some() {
            return Ok(record(FileKind::Characters, 0, 2, 0, 0));
        }
        match self.paths.find(&path) {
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
            Source::Null | Source::Zero | Source::Random => {
                Ok(record(FileKind::Characters, 0, 2, 0, 0))
            }
            Source::Reader(_) | Source::Writer(_) => {
                // Distingue flussi diversi, per esempio in chi confronta ingresso e uscita.
                let node = Rc::as_ptr(&open).addr() as u64;
                Ok(record(FileKind::Pipe, 0, node, 0, 0))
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
            Source::Reader(reader) if open.flags.get() & flags::NO_WAIT != 0 => {
                reader.try_read(target).map_err(|error| match error {
                    CallError::Busy => Errno::TryAgain,
                    _ => Errno::Io,
                })
            }
            Source::Reader(reader) => reader.read(target).map_err(|_| Errno::Io),
            Source::Writer(_) => Err(Errno::BadFile),
            Source::Directory { .. } => Err(Errno::IsDirectory),
            Source::File {
                folder,
                number,
                position,
            } => {
                let count = self.read_file(*folder, *number, position.get(), target)?;
                position.set(position.get() + count as u64);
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
            match result.map_err(convert) {
                Ok(0) => break,
                Ok(count) => done += count,
                Err(_) if done > 0 => break,
                Err(error) => return Err(error),
            }
        }
        Ok(done)
    }

    /// Quali delle operazioni richieste, nel formato di `poll`, non attendono.
    pub(crate) fn readiness(&self, file: u64, wanted: u16) -> u16 {
        const INPUT: u16 = 1;
        const OUTPUT: u16 = 4;
        const WRONG: u16 = 0x20;
        let Ok(open) = self.get(file) else {
            return WRONG;
        };
        let is_ready = |handle| wait(&[handle], Some(Duration::ZERO)).is_ok();
        match &open.source {
            Source::Reader(reader) if is_ready(&reader.0) => wanted & INPUT,
            Source::Writer(writer) if is_ready(&writer.0) => wanted & OUTPUT,
            Source::Reader(_) | Source::Writer(_) => 0,
            _ => wanted & (INPUT | OUTPUT),
        }
    }

    /// Un flusso può attendere e poi scrive tutto.
    pub(crate) fn write(&mut self, file: u64, source: &[u8]) -> Result<usize, Errno> {
        let open = self.get(file)?;
        match &open.source {
            Source::Null | Source::Zero | Source::Random => Ok(source.len()),
            Source::Writer(writer) if open.flags.get() & flags::NO_WAIT != 0 => {
                writer.try_write(source).map_err(|error| match error {
                    CallError::Busy => Errno::TryAgain,
                    CallError::Closed => Errno::Pipe,
                    _ => Errno::Io,
                })
            }
            Source::Writer(writer) => write_stream(writer, source),
            Source::Reader(_) | Source::Directory { .. } => Err(Errno::BadFile),
            Source::File {
                folder,
                number,
                position,
            } => {
                let count = self.write_file(*folder, *number, position.get(), source)?;
                position.set(if open.flags.get() & flags::APPEND == 0 {
                    position.get() + count as u64
                } else {
                    let info = self.folders[*folder].info(*number);
                    info.map_err(convert)?.length
                });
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
            match result.map_err(convert) {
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
        let (folder, number) = self.positioned(file)?;
        self.read_file(folder, number, position, target)
    }

    pub(crate) fn write_at(
        &mut self,
        file: u64,
        position: u64,
        source: &[u8],
    ) -> Result<usize, Errno> {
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
            Source::Reader(_) | Source::Writer(_) => Err(Errno::NoPosition),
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
        outcome.map(|()| result)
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

    pub(crate) fn rename(&mut self, from: &[u8], to: &[u8]) -> Result<(), Errno> {
        let (folder, from) = self.place(from)?;
        let (other, to) = self.place(to)?;
        if folder != other {
            return Err(Errno::OtherDevice);
        }
        let result = self.folders[folder].rename(from, to);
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

    /// Destinazione di un collegamento. L'unico è quello del programma.
    pub(crate) fn read_link(&mut self, path: Vec<u8>) -> Result<Vec<u8>, Errno> {
        if path == EXECUTABLE {
            return Ok(self.program.clone());
        }
        self.describe_path(path, true)?;
        Err(Errno::Invalid)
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
    /// Un file si riapre: i due processi partono dalla stessa posizione, che poi non è più in comune.
    pub(crate) fn inheritance(&self) -> Result<Vec<Inherited>, Errno> {
        let mut result = Vec::new();
        for (number, slot) in self.table.iter().enumerate() {
            let Some(Descriptor {
                open,
                closes_on_exec: false,
            }) = slot
            else {
                continue;
            };
            let copy_failed = |_| Errno::TooManyFiles;
            let (position, handle) = match &open.source {
                Source::Reader(reader) => (0, Some(reader.try_clone().map_err(copy_failed)?.0)),
                Source::Writer(writer) => (0, Some(writer.try_clone().map_err(copy_failed)?.0)),
                Source::File { position, .. } => (position.get(), None),
                _ => (0, None),
            };
            let mut data = Vec::new();
            for word in [number as u64, open.flags(), position] {
                data.extend(word.to_le_bytes());
            }
            // Un flusso assente non ha un percorso, ma si comporta come questo.
            let is_unnamed = handle.is_none() && open.path.is_empty();
            data.extend_from_slice(if is_unnamed { b"/dev/null" } else { &open.path });
            result.push((data, handle));
        }
        Ok(result)
    }

    /// Riceve i file aperti da chi ha avviato questo processo. Uno che nel frattempo non esiste più resta
    /// chiuso.
    pub(crate) fn inherit(&mut self, files: Vec<Inherited>) -> Option<()> {
        if files.is_empty() {
            return Some(());
        }
        // Mancano quelli che l'altro programma aveva chiuso.
        for number in 0..3 {
            self.close(number).ok()?;
        }
        for (data, handle) in files {
            let (words, path) = data.split_at_checked(24)?;
            let mut words = words
                .as_chunks()
                .0
                .iter()
                .map(|word| u64::from_le_bytes(*word));
            let (number, options, position) = (words.next()?, words.next()?, words.next()?);
            let number = usize::try_from(number)
                .ok()
                .filter(|number| *number < MAX_FILES)?;
            let source = match handle {
                Some(handle) if options & flags::ACCESS == 0 => Source::Reader(Reader(handle)),
                Some(handle) => Source::Writer(Writer(handle)),
                None => {
                    let Ok(file) = self.open(path.to_vec(), options) else {
                        continue;
                    };
                    self.seek(file, position as i64, 0).ok()?;
                    let open = self.get(file).ok()?;
                    if file != number as u64 {
                        self.put(number, open, false);
                        self.close(file).ok()?;
                    }
                    continue;
                }
            };
            let open = Rc::new(Open {
                source,
                path: Vec::new(),
                flags: Cell::new(options),
            });
            self.put(number, open, false);
        }
        Some(())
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
        for part in ["nova-linux: ", text, "\n"] {
            let _ = self.write(2, part.as_bytes());
        }
    }
}

impl Open {
    /// Da attendere, per i flussi.
    pub(crate) fn handle(&self) -> Option<&Handle> {
        match &self.source {
            Source::Reader(reader) => Some(&reader.0),
            Source::Writer(writer) => Some(&writer.0),
            _ => None,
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

fn write_stream(writer: &Writer, source: &[u8]) -> Result<usize, Errno> {
    let mut position = 0;
    while position < source.len() {
        match writer.write(&source[position..]) {
            Ok(count) => position += count,
            Err(_) if position > 0 => break,
            Err(CallError::Closed) => return Err(Errno::Pipe),
            Err(_) => return Err(Errno::Io),
        }
    }
    Ok(position)
}

fn record(kind: FileKind, device: u32, node: u64, length: u64, modified: u64) -> FileRecord {
    FileRecord {
        kind,
        device,
        node,
        length,
        modified,
        owner: USER as u32,
    }
}

fn container() -> FileRecord {
    record(FileKind::Directory, 0, 1, 0, 0)
}

fn file_record(folder: usize, info: Info) -> FileRecord {
    let kind = convert_kind(info.kind);
    // Cartelle concesse diverse possono avere elementi con lo stesso numero.
    let device = folder as u32 + 1;
    record(kind, device, info.node.0, info.length, info.modified)
}
