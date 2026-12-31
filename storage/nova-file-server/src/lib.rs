//! Regole del servizio dei file: client, cartelle visibili, diritti e file aperti.
//!
//! Non dipende da NOVA OS: canali e memoria condivisa restano al programma che la usa.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod locks;
pub mod recent;
pub mod saved;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use locks::{Locks, Owner};
use nova_file_protocol::{Access, Error, Options, Reply, Request, Scope, Transfer, entries};
use nova_vfs::{Error as FileError, FileSystem, Info, Kind, Name, Node, Position};

pub use locks::MAX_LOCKS;
use saved::{Board, Losses};

/// File e cartelle aperti da ogni client.
pub const MAX_OPEN: usize = 1024;
/// Quelli che un client può sempre aprire. Gli altri solo se tutti insieme non superano [`MAX_ALL`], perché la memoria del
/// servizio è poca.
pub const ASSURED: usize = 64;
pub const MAX_ALL: usize = 8192;

/// Memoria condivisa con un client, che la può modificare in ogni momento.
pub trait Memory {
    fn length(&self) -> usize;
    /// Il servizio la può modificare.
    fn is_writable(&self) -> bool;
    /// `offset` e la lunghezza sono già stati controllati.
    fn read(&self, offset: usize, target: &mut [u8]);
    /// `offset` e la lunghezza sono già stati controllati.
    fn write(&self, offset: usize, source: &[u8]);
}

#[derive(Clone, Copy)]
struct OpenFile {
    node: Node,
    access: Access,
    append: bool,
    /// Il servizio si è interrotto e ciò che il client crede di avervi scritto può mancare: può solo chiuderlo.
    is_lost: bool,
}

/// Collegamento di un client. Va restituito a [`Server::disconnect`].
pub struct Client {
    /// Diverso per ogni client, anche passato.
    id: u64,
    root: Node,
    access: Access,
    files: Vec<Option<OpenFile>>,
}

struct Use {
    count: usize,
    /// Tolto dalla sua cartella: si libera quando nessuno lo usa più.
    removed: bool,
}

/// Esito di una richiesta.
pub enum Outcome {
    Reply(Reply),
    /// Il client va aggiunto e il suo canale consegnato con [`Reply::Shared`].
    Shared(Client),
}

pub struct Server<F> {
    files: F,
    uses: BTreeMap<Node, Use>,
    /// Elementi creati dopo l'ultimo `sync`.
    new: BTreeSet<Node>,
    locks: Locks,
    /// File e cartelle aperti da tutti i client.
    open: usize,
    /// Client ricevuti finora.
    clients: u64,
    /// Ci sono modifiche che uno spegnimento potrebbe annullare.
    changed: bool,
    failed: bool,
    buffer: Vec<u8>,
}

impl<F: FileSystem> Server<F> {
    /// Byte copiati alla volta tra il filesystem e la memoria condivisa.
    const BUFFER: usize = 256 * 1024;

    pub fn new(files: F) -> Self {
        Self {
            files,
            uses: BTreeMap::new(),
            new: BTreeSet::new(),
            locks: Locks::default(),
            open: 0,
            clients: 0,
            changed: false,
            failed: false,
            buffer: alloc::vec![0; Self::BUFFER],
        }
    }

    /// Vero se serve un [`Self::sync`].
    pub fn is_changed(&self) -> bool {
        self.changed
    }

    /// Vero se una modifica non è riuscita per un errore del disco: il filesystem va riaperto.
    pub fn has_failed(&self) -> bool {
        self.failed
    }

    pub fn sync(&mut self) -> Result<(), FileError> {
        let result = self.files.sync();
        self.failed |= result.is_err();
        self.changed &= result.is_err();
        if result.is_ok() {
            self.new.clear();
        }
        result
    }

    /// Conclude l'uso. I file ancora aperti si chiudono.
    pub fn into_inner(mut self) -> F {
        for (node, usage) in core::mem::take(&mut self.uses) {
            if usage.removed {
                // In caso di errore se ne occupa il recupero del prossimo avvio.
                let _ = self.files.release(node);
            }
        }
        self.files
    }

    /// Aggiunge un client che vede solo la cartella indicata, a partire da quella principale.
    pub fn connect(&mut self, path: &[u8], access: Access) -> Result<Client, Error> {
        let root = self.files.root();
        self.enter(root, path, access)
    }

    fn enter(&mut self, root: Node, path: &[u8], access: Access) -> Result<Client, Error> {
        let info = self.find(root, path)?;
        if info.kind != Kind::Directory {
            return Err(FileError::NotDirectory.into());
        }
        if self.new.contains(&info.node) {
            // Chi riceve una cartella la conserva anche se il servizio si interrompe: deve essere già sul disco.
            self.sync()?;
        }
        self.hold(info.node);
        self.clients += 1;
        Ok(Client {
            id: self.clients,
            root: info.node,
            access,
            files: Vec::new(),
        })
    }

    /// Ritrova un client di un servizio che si è interrotto, dal suo posto in `board`. `None` se la sua cartella non c'è
    /// più.
    ///
    /// Restano utilizzabili i file che sono di certo come il client li ha lasciati. Gli altri danno un errore finché non
    /// li chiude: chi ha scritto deve sapere che qualcosa può mancare.
    pub fn restore<M: Memory>(
        &mut self,
        board: &Board<M>,
        place: usize,
        losses: &Losses,
    ) -> Option<Client> {
        let saved = board.client(place)?;
        let root = self.files.info(saved.root).ok()?;
        if root.kind != Kind::Directory || losses.is_removed(saved.root) {
            return None;
        }
        self.hold(saved.root);
        let mut files = Vec::with_capacity(saved.files.len());
        for file in saved.files {
            let Some(saved::File {
                mut file,
                is_new,
                is_locked,
            }) = file
            else {
                files.push(None);
                continue;
            };
            file.is_lost |= is_locked
                || losses.is_removed(file.node)
                || losses.is_changed && (file.access.write || is_new)
                || self.files.info(file.node).is_err();
            self.open += 1;
            if !file.is_lost {
                self.hold(file.node);
            }
            files.push(Some(file));
        }
        self.clients += 1;
        Some(Client {
            id: self.clients,
            root: saved.root,
            access: saved.access,
            files,
        })
    }

    pub fn disconnect(&mut self, client: Client) {
        self.locks.disconnect(client.id);
        for file in client.files.into_iter().flatten() {
            self.open -= 1;
            if file.is_lost {
                continue;
            }
            let _ = self.let_go(file.node);
        }
        let _ = self.let_go(client.root);
    }

    /// Esegue una richiesta. `memory` è quella consegnata dal client, se c'è;
    /// [`Request::Attach`] spetta a chi chiama.
    pub fn handle(
        &mut self,
        client: &mut Client,
        request: Request<'_>,
        memory: Option<&dyn Memory>,
    ) -> Outcome {
        if let Some(file) = request_file(&request)
            && let Some(slot) = client.files.get_mut(file as usize)
            && slot.is_some_and(|file| file.is_lost)
        {
            return Outcome::Reply(if matches!(request, Request::Close { .. }) {
                *slot = None;
                self.open -= 1;
                Reply::Done
            } else {
                Reply::Error(FileError::Device.into())
            });
        }
        let is_change = is_change(&request);
        let result = match request {
            Request::Share { access, path } => {
                let allowed = client.access.contains(access);
                let shared = if allowed {
                    self.enter(client.root, path, access)
                } else {
                    Err(Error::Denied)
                };
                match shared {
                    Ok(client) => return Outcome::Shared(client),
                    Err(error) => Err(error),
                }
            }
            request => self.execute(client, request, memory),
        };
        Outcome::Reply(result.unwrap_or_else(|error| {
            self.failed |= is_change && error == Error::File(FileError::Device);
            Reply::Error(error)
        }))
    }

    fn execute(
        &mut self,
        client: &mut Client,
        request: Request<'_>,
        memory: Option<&dyn Memory>,
    ) -> Result<Reply, Error> {
        let needs_write = matches!(
            request,
            Request::CreateDirectory { .. }
                | Request::Remove { .. }
                | Request::Rename { .. }
                | Request::RenameNew { .. }
        );
        if needs_write && !client.access.write {
            return Err(Error::Denied);
        }
        match request {
            Request::Attach | Request::Share { .. } => return Err(Error::Request),
            Request::Space => return Ok(Reply::Space(self.files.space())),
            Request::Open { options, path } => return self.open(client, options, path),
            Request::Close { file } => {
                let slot = client.files.get_mut(file as usize);
                let node = slot.and_then(Option::take).ok_or(Error::Closed)?.node;
                self.open -= 1;
                let mut others = client.files.iter().flatten();
                let is_last = others.all(|other| other.node != node);
                self.locks.close(node, client.id, file, is_last);
                self.let_go(node)?;
            }
            Request::Read(transfer) => return self.read(client, transfer, memory),
            Request::Write(transfer) => return self.write(client, transfer, memory),
            Request::Info { file } => {
                let file = opened(client, file)?;
                return Ok(Reply::Info(self.files.info(file.node)?));
            }
            Request::SetLength { file, length } => {
                let file = opened(client, file)?;
                check(file.access.write)?;
                self.changed = true;
                self.files.set_length(file.node, length)?;
            }
            Request::List {
                file,
                position,
                offset,
                length,
            } => {
                let file = opened(client, file)?;
                check(file.access.read)?;
                let memory = window(memory, offset, length, true)?;
                return self.list(file.node, position, offset, length, memory);
            }
            Request::CreateDirectory { path } => {
                // La cartella da cui parte il programma. `create_dir_all` conta su questa risposta.
                if path.is_empty() {
                    return Err(FileError::Exists.into());
                }
                let (directory, name) = self.find_parent(client.root, path)?;
                self.changed = true;
                let info = self.files.create(directory, name, Kind::Directory)?;
                self.new.insert(info.node);
            }
            Request::Remove { kind, path } => {
                let (directory, name) = self.find_parent(client.root, path)?;
                let found = self.files.find(directory, name)?;
                match (kind, found.kind) {
                    (Kind::Directory, Kind::File | Kind::Other) => {
                        return Err(FileError::NotDirectory.into());
                    }
                    (Kind::File | Kind::Other, Kind::Directory) => {
                        return Err(FileError::IsDirectory.into());
                    }
                    _ => {}
                }
                self.changed = true;
                let removed = self.files.remove(directory, name)?;
                self.discard(removed)?;
            }
            Request::Rename { from, to } | Request::RenameNew { from, to } => {
                let from = self.find_parent(client.root, from)?;
                let to = self.find_parent(client.root, to)?;
                // Il servizio esegue una richiesta alla volta: nel frattempo non può comparire.
                if matches!(request, Request::RenameNew { .. }) {
                    match self.files.find(to.0, to.1) {
                        Err(FileError::NotFound) => {}
                        found => return Err(found.err().unwrap_or(FileError::Exists).into()),
                    }
                }
                self.changed = true;
                let replaced = self.files.rename(from, to)?;
                self.discard(replaced)?;
            }
            Request::Sync => {
                // Rende permanente ciò che hanno scritto tutti: un altro client può averlo appena chiesto.
                if self.changed {
                    self.sync()?;
                }
            }
            Request::Lock {
                file: number,
                lock,
                range,
                scope,
                tries,
            } => {
                let file = opened(client, number)?;
                if range.start >= range.end {
                    return Err(Error::Request);
                }
                let owner = Owner {
                    client: client.id,
                    file: (scope == Scope::File).then_some(number),
                };
                let range = range.start..range.end;
                if tries {
                    self.locks.check(file.node, owner, lock, &range)?;
                } else {
                    self.locks.set(file.node, owner, lock, range)?;
                }
            }
        }
        Ok(Reply::Done)
    }

    fn open(&mut self, client: &mut Client, options: Options, path: &[u8]) -> Result<Reply, Error> {
        let Options {
            access,
            create,
            create_new,
            truncate,
            append,
        } = options;
        let writes = access.write;
        if !access.read && !writes || (create || create_new || truncate || append) && !writes {
            return Err(Error::Request);
        }
        if !client.access.contains(access) {
            return Err(Error::Denied);
        }
        let files = &client.files;
        let free = files.iter().position(Option::is_none);
        let index = free.unwrap_or(files.len());
        if index >= MAX_OPEN || index >= ASSURED && self.open >= MAX_ALL {
            return Err(Error::Limit);
        }
        let mut info = match self.find(client.root, path) {
            Ok(_) if create_new => return Err(FileError::Exists.into()),
            Err(Error::File(FileError::NotFound)) if create || create_new => {
                // Se manca una cartella del percorso l'errore resta quello.
                let (directory, name) = self.find_parent(client.root, path)?;
                self.changed = true;
                let info = self.files.create(directory, name, Kind::File)?;
                self.new.insert(info.node);
                info
            }
            result => result?,
        };
        match info.kind {
            Kind::File => {}
            Kind::Directory if !writes => {}
            Kind::Directory => return Err(FileError::IsDirectory.into()),
            Kind::Other => return Err(FileError::Unsupported.into()),
        }
        if truncate && info.length > 0 {
            self.changed = true;
            self.files.set_length(info.node, 0)?;
            info = self.files.info(info.node)?;
        }
        self.hold(info.node);
        self.open += 1;
        let file = Some(OpenFile {
            node: info.node,
            access,
            append,
            is_lost: false,
        });
        match client.files.get_mut(index) {
            Some(slot) => *slot = file,
            None => client.files.push(file),
        }
        Ok(Reply::Opened {
            file: index as u32,
            info,
        })
    }

    fn read(
        &mut self,
        client: &Client,
        transfer: Transfer,
        memory: Option<&dyn Memory>,
    ) -> Result<Reply, Error> {
        let file = opened(client, transfer.file)?;
        check(file.access.read)?;
        let memory = window(memory, transfer.offset, transfer.length, true)?;
        let mut done = 0;
        while done < transfer.length {
            let wanted = self.buffer.len().min((transfer.length - done) as usize);
            let position = position(transfer.position, done)?;
            let part = &mut self.buffer[..wanted];
            let count = self.files.read(file.node, position, part)?;
            memory.write((transfer.offset + done) as usize, &part[..count]);
            done += count as u32;
            if count < wanted {
                break;
            }
        }
        Ok(Reply::Count(done))
    }

    fn write(
        &mut self,
        client: &Client,
        transfer: Transfer,
        memory: Option<&dyn Memory>,
    ) -> Result<Reply, Error> {
        let file = opened(client, transfer.file)?;
        check(file.access.write)?;
        let memory = window(memory, transfer.offset, transfer.length, false)?;
        let start = if file.append {
            self.files.info(file.node)?.length
        } else {
            transfer.position
        };
        let mut done = 0;
        while done < transfer.length {
            let length = self.buffer.len().min((transfer.length - done) as usize);
            let position = position(start, done)?;
            let part = &mut self.buffer[..length];
            memory.read((transfer.offset + done) as usize, part);
            self.changed = true;
            match self.files.write(file.node, position, part) {
                // Ciò che è già scritto vale: l'errore torna con la richiesta successiva.
                Err(error) if done > 0 && error != FileError::Device => break,
                result => result?,
            }
            done += length as u32;
        }
        Ok(Reply::Count(done))
    }

    fn list(
        &mut self,
        directory: Node,
        start: Position,
        offset: u32,
        length: u32,
        memory: &dyn Memory,
    ) -> Result<Reply, Error> {
        let limit = self.buffer.len().min(length as usize);
        // Con meno spazio l'elenco potrebbe non avanzare mai.
        if limit < entries::MAX_ENTRY {
            return Err(Error::Request);
        }
        let buffer = &mut self.buffer[..limit];
        let mut used = 0;
        let position = self.files.list(directory, start, &mut |name, node, kind| {
            let written = entries::encode(&mut buffer[used..], name.bytes(), node, kind);
            used += written.unwrap_or(0);
            written.is_some()
        })?;
        memory.write(offset as usize, &buffer[..used]);
        Ok(Reply::Listed {
            position,
            length: used as u32,
        })
    }

    /// Segue un percorso. Ogni nome viene controllato, quindi non si può risalire sopra `root`.
    fn find(&mut self, root: Node, path: &[u8]) -> Result<Info, Error> {
        let mut info = self.files.info(root)?;
        if path.is_empty() {
            return Ok(info);
        }
        for name in path.split(|byte| *byte == b'/') {
            info = self.files.find(info.node, Name::new(name)?)?;
        }
        Ok(info)
    }

    /// Cartella che contiene, o conterrà, l'elemento indicato, e suo nome.
    fn find_parent<'a>(&mut self, root: Node, path: &'a [u8]) -> Result<(Node, Name<'a>), Error> {
        let (parent, name) = match path.iter().rposition(|byte| *byte == b'/') {
            Some(index) => (&path[..index], &path[index + 1..]),
            None => (&path[..0], path),
        };
        // `/nome` non equivale a `nome`: i percorsi non iniziano con una barra.
        if parent.is_empty() && name.len() < path.len() {
            return Err(FileError::Invalid.into());
        }
        let name = Name::new(name)?;
        let parent = self.find(root, parent)?;
        if parent.kind != Kind::Directory {
            return Err(FileError::NotDirectory.into());
        }
        // Una cartella già rimossa resta solo per chi la usa: ciò che vi si creasse andrebbe perso.
        if self
            .uses
            .get(&parent.node)
            .is_some_and(|usage| usage.removed)
        {
            return Err(FileError::NotFound.into());
        }
        Ok((parent.node, name))
    }

    fn hold(&mut self, node: Node) {
        let usage = self.uses.entry(node).or_insert(Use {
            count: 0,
            removed: false,
        });
        usage.count += 1;
    }

    fn let_go(&mut self, node: Node) -> Result<(), FileError> {
        let Some(usage) = self.uses.get_mut(&node) else {
            return Ok(());
        };
        usage.count -= 1;
        if usage.count == 0 {
            let removed = usage.removed;
            self.uses.remove(&node);
            if removed {
                self.changed = true;
                self.files.release(node)?;
            }
        }
        Ok(())
    }

    /// Libera un elemento senza più nomi, subito o quando nessuno lo userà più.
    fn discard(&mut self, node: Option<Node>) -> Result<(), FileError> {
        let Some(node) = node else {
            return Ok(());
        };
        match self.uses.get_mut(&node) {
            Some(usage) => {
                usage.removed = true;
                Ok(())
            }
            None => self.files.release(node),
        }
    }
}

/// Vero se la richiesta può modificare il filesystem.
#[must_use]
pub fn is_change(request: &Request<'_>) -> bool {
    matches!(
        request,
        Request::Open { .. }
            | Request::Close { .. }
            | Request::Write(_)
            | Request::SetLength { .. }
            | Request::CreateDirectory { .. }
            | Request::Remove { .. }
            | Request::Rename { .. }
            | Request::RenameNew { .. }
            | Request::Sync
    )
}

/// File aperto a cui si riferisce una richiesta.
fn request_file(request: &Request<'_>) -> Option<u32> {
    match *request {
        Request::Read(transfer) | Request::Write(transfer) => Some(transfer.file),
        Request::Close { file }
        | Request::Info { file }
        | Request::SetLength { file, .. }
        | Request::List { file, .. }
        | Request::Lock { file, .. } => Some(file),
        _ => None,
    }
}

fn check(allowed: bool) -> Result<(), Error> {
    if allowed { Ok(()) } else { Err(Error::Denied) }
}

fn opened(client: &Client, file: u32) -> Result<OpenFile, Error> {
    let file = client.files.get(file as usize);
    file.copied().flatten().ok_or(Error::Closed)
}

fn position(start: u64, done: u32) -> Result<u64, FileError> {
    start.checked_add(done.into()).ok_or(FileError::TooLarge)
}

/// Controlla che la memoria contenga la parte indicata e consenta l'operazione.
fn window(
    memory: Option<&dyn Memory>,
    offset: u32,
    length: u32,
    write: bool,
) -> Result<&dyn Memory, Error> {
    let end = u64::from(offset) + u64::from(length);
    memory
        .filter(|memory| end <= memory.length() as u64 && (memory.is_writable() || !write))
        .ok_or(Error::Request)
}
