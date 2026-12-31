//! Servizio dei file: usa un filesystem per conto dei programmi, che ne vedono solo la parte concessa.
//!
//! Il programma che lo avvia, il proprietario, gli consegna una partizione e poi i canali dei client,
//! secondo `nova_file_protocol::owner`. Quando chiude il proprio canale il servizio conclude il lavoro
//! e termina. Dopo un errore di scrittura termina senza altre modifiche: un nuovo avvio riparte
//! dall'ultimo stato coerente.
//!
//! Lo stesso programma, avviato un'altra volta, tiene la chiave di un volume cifrato: vedere [`encryption`].

#![no_std]
#![no_main]

extern crate alloc;

mod disk;
mod encryption;
mod keeper;

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::mem;
use core::time::Duration;

use disk::Partition;
use keeper::Keeper;
use nova_block_client::RemoteDisk;
use nova_disk_format::{Format, Label, Seed};
use nova_fat::FatFileSystem;
use nova_file_protocol::{Access, Error, MAX_LENGTH, PROTOCOL, Reply, Request, owner};
use nova_file_server::recent::RecentDisk;
use nova_file_server::saved::Stage;
use nova_file_server::{Client, Memory, Outcome, Server};
use nova_filesystem::Ext4FileSystem;
use nova_ntfs::NtfsFileSystem;
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle, Message, Received, wait_with};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, MAX_WAIT, log_format};
use nova_sealed_volume::Seal;
use nova_vfs::{Error as FileError, FileSystem};
use zeroize::Zeroizing;

#[global_allocator]
static HEAP: Heap = Heap::new();

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Le modifiche diventano permanenti quando i client si fermano per questo tempo...
const IDLE: Duration = Duration::from_secs(1);
/// ...o comunque dopo questo tempo dalla prima.
const LONGEST: Duration = Duration::from_secs(5);
/// Il servizio può avere 1024 handle, e ne usa due per ogni client: il canale e la memoria condivisa.
pub(crate) const MAX_CLIENTS: usize = 500;
// Uno degli oggetti di un'attesa è il canale del proprietario.
const _: () = assert!(MAX_CLIENTS < MAX_WAIT);

/// Codici di uscita.
const NOT_MOUNTED: u32 = 1;
const DISK_FAILED: u32 = 2;

/// Filesystem della partizione.
enum Files {
    Ext4(Box<Ext4FileSystem<RecentDisk<Partition>>>),
    Fat(Box<FatFileSystem<RecentDisk<Partition>>>),
    /// Solo in lettura.
    Ntfs(Box<NtfsFileSystem<RecentDisk<Partition>>>),
    /// Il disco è stato preparato, e non c'è altro da fare.
    Prepared,
}

nova_rt::entry_point!(start);

/// Il primo argomento serve alle prove: se non è zero il servizio s'interrompe dopo aver eseguito quel numero di richieste,
/// senza rispondere all'ultima.
extern "C" fn start(requests: u64, _: u64, owner: u64) -> ! {
    let Some(owner) = Handle::from_raw(owner).map(Channel) else {
        panic!("canale del proprietario assente");
    };
    let (files, keeper) = match mount(&owner) {
        Ok(mounted) => mounted,
        Err(error) => {
            let _ = log_format(format_args!("Filesystem non utilizzabile: {error:?}"));
            let _ = tell(&owner, owner::FAILED, error.to_byte());
            nova_rt::exit(NOT_MOUNTED)
        }
    };
    if let Some(keeper) = &keeper {
        keeper.interrupt_after(requests);
    }
    let mut is_changed = false;
    let result = match files {
        Files::Ext4(files) => {
            serve(&owner, *files, keeper, &mut is_changed).and_then(Ext4FileSystem::unmount)
        }
        Files::Fat(files) => {
            serve(&owner, *files, keeper, &mut is_changed).and_then(FatFileSystem::unmount)
        }
        Files::Ntfs(files) => serve(&owner, *files, keeper, &mut is_changed).map(drop),
        Files::Prepared => Ok(()),
    };
    match result {
        Ok(()) => nova_rt::exit(0),
        Err(error) => {
            let _ = log_format(format_args!("Servizio dei file interrotto: {error:?}"));
            nova_rt::exit(if is_changed {
                owner::LOST_CHANGES
            } else {
                DISK_FAILED
            })
        }
    }
}

/// Secondi dal 1970. Se la macchina non conosce la data parte da zero a ogni avvio.
fn now() -> u64 {
    nova_rt::date().unwrap_or_else(nova_rt::now).as_secs()
}

/// Byte di una richiesta di creare un volume, senza il nome.
const NEW: usize = 1 + size_of::<Seed>();

fn mount(owner: &Channel) -> Result<(Files, Option<Keeper>), Error> {
    let mut data = Zeroizing::new([0; size_of::<u32>() + 1 + owner::MAX_SECRET]);
    let received = owner.receive(&mut data[..], None);
    let received = received.map_err(|_| Error::Request)?;
    let (owner::PROTOCOL, kind, [Some(disk), board, clients, None]) =
        (received.protocol, received.kind, received.handles)
    else {
        return Err(Error::Request);
    };
    if kind == owner::UNLOCK {
        encryption::run(owner, Channel(disk), &data[..received.length]);
    }
    if kind == owner::DERIVE {
        encryption::derive(owner, Channel(disk), &data[..received.length]);
    }
    if kind == owner::CHANGE {
        encryption::change(owner, Channel(disk), &data[..received.length]);
    }
    let disk = RemoteDisk::new(Channel(disk)).map_err(|_| FileError::Device)?;
    let content = &data[..received.length];
    let keeper = board.and_then(|board| Keeper::new(board, clients, owner));
    let mut disk = match kind {
        owner::MOUNT if !content.is_empty() => {
            Partition::sealed(disk, &Seal::decode(content).ok_or(Error::Request)?)?
        }
        _ => Partition::Plain(disk),
    };
    let is_new = matches!(kind, owner::PREPARE | owner::FORMAT);
    let files = if is_new {
        let (new, label) = content.split_first_chunk::<NEW>().ok_or(Error::Request)?;
        let [format, seed @ ..] = new;
        let label = Label::decode(label).ok_or(Error::Request)?;
        let format = Format::from_byte(*format).ok_or(Error::Request)?;
        if kind == owner::PREPARE {
            nova_disk_format::prepare(&mut disk, format, &label, seed, now)?;
        } else {
            nova_disk_format::format(disk, format, &label, seed, now)?;
        }
        Files::Prepared
    } else if kind != owner::MOUNT {
        return Err(Error::Request);
    } else if nova_filesystem::is_present(&mut disk)? {
        Files::Ext4(Box::new(Ext4FileSystem::mount(RecentDisk::new(disk), now)?))
    } else if nova_ntfs::is_present(&mut disk)? {
        Files::Ntfs(Box::new(NtfsFileSystem::mount(RecentDisk::new(disk))?))
    } else {
        Files::Fat(Box::new(FatFileSystem::mount_to_change(
            RecentDisk::new(disk),
            now,
        )?))
    };
    let is_read_only = match &files {
        Files::Ext4(files) => files.is_read_only(),
        Files::Fat(files) => files.is_read_only(),
        Files::Ntfs(_) => true,
        Files::Prepared => false,
    };
    tell(owner, owner::READY, is_read_only.into()).map_err(|_| Error::Request)?;
    Ok((files, keeper))
}

fn tell(owner: &Channel, kind: u32, value: u8) -> Result<(), CallError> {
    let mut message = Message {
        protocol: owner::PROTOCOL,
        kind,
        data: &[value],
        ..Message::default()
    };
    owner.send(&mut message, None)
}

pub(crate) struct ClientMemory(pub(crate) Mapping);

impl Memory for ClientMemory {
    fn length(&self) -> usize {
        self.0.length()
    }

    fn is_writable(&self) -> bool {
        self.0.is_writable()
    }

    fn read(&self, offset: usize, target: &mut [u8]) {
        self.0.read(offset, target);
    }

    fn write(&self, offset: usize, source: &[u8]) {
        self.0.write(offset, source);
    }
}

pub(crate) struct Connection {
    pub(crate) channel: Channel,
    pub(crate) client: Client,
    pub(crate) memory: Option<ClientMemory>,
    /// Posto nella memoria del [`Keeper`].
    pub(crate) place: usize,
}

impl Connection {
    /// `others` sono quelle già presenti, meno di [`MAX_CLIENTS`].
    fn new(channel: Channel, client: Client, others: &[Self]) -> Self {
        let is_free = |place: &usize| others.iter().all(|other| other.place != *place);
        Self {
            channel,
            client,
            memory: None,
            place: (0..MAX_CLIENTS).find(is_free).unwrap_or(MAX_CLIENTS),
        }
    }
}

/// Lavora finché il proprietario non chiude il canale, poi restituisce il filesystem. `is_changed` dice se alla fine
/// c'erano modifiche non ancora permanenti.
fn serve<F: FileSystem>(
    owner: &Channel,
    files: F,
    keeper: Option<Keeper>,
    is_changed: &mut bool,
) -> Result<F, FileError> {
    let mut server = Server::new(files);
    let mut connections: Vec<Connection> = Vec::with_capacity(MAX_CLIENTS);
    if let Some(keeper) = &keeper {
        keeper.restore(&mut server, &mut connections);
    }
    let mut buffer = [0; MAX_LENGTH];
    let mut numbers = vec![0; MAX_WAIT];
    // Momento della prima modifica non ancora permanente.
    let mut changed: Option<Duration> = None;
    // Il primo da guardare: zero è il proprietario, poi ci sono i client.
    let mut next = 0;
    loop {
        let timeout = changed.map(|start| {
            let end = start + LONGEST;
            IDLE.min(end.saturating_sub(nova_rt::now()))
        });
        let count = connections.len() + 1;
        let ready = {
            let mut handles = Vec::with_capacity(count);
            let channels = connections.iter().map(|connection| &connection.channel.0);
            handles.extend(core::iter::once(&owner.0).chain(channels));
            // Risponde il primo pronto dell'elenco: chi è appena stato servito passa in fondo, così nessuno blocca gli altri.
            next %= handles.len();
            handles.rotate_left(next);
            wait_with(&mut numbers, &handles, timeout)
        };
        if ready == Err(CallError::TimedOut) || timeout == NOW {
            *is_changed = server.is_changed();
            if let Err(error) = server.sync() {
                // I client passano al prossimo servizio: qui non vanno chiusi.
                keeper::hand_over();
                mem::forget(connections);
                return Err(error);
            }
            changed = server.is_changed().then(nova_rt::now);
            if let Some(keeper) = &keeper {
                keeper.save_all(&server, &connections);
            }
        }

        let place = match ready {
            Ok(ready) => (next + ready) % count,
            Err(CallError::TimedOut) => continue,
            // Non si sa chi è pronto: si chiede a uno per volta.
            Err(_) => next,
        };
        next = place + 1;
        if let Some(index) = place.checked_sub(1) {
            let has_room = connections.len() < MAX_CLIENTS;
            match answer(
                &mut server,
                &mut connections[index],
                keeper.as_ref(),
                &mut buffer,
                has_room,
            ) {
                Answer::Continue(None) => {}
                Answer::Continue(Some((channel, client))) => {
                    let connection = Connection::new(channel, client, &connections);
                    if let Some(keeper) = &keeper {
                        keeper.add(&connection, &server);
                    }
                    connections.push(connection);
                }
                Answer::Leave => {
                    let connection = connections.remove(index);
                    // Il suo posto è di chi lo seguiva.
                    next = place;
                    if let Some(keeper) = &keeper {
                        keeper.remove(connection.place);
                    }
                    server.disconnect(connection.client);
                }
            }
            if server.has_failed() {
                *is_changed = true;
                keeper::hand_over();
                mem::forget(connections);
                return Err(FileError::Device);
            }
        } else {
            match owner.receive(&mut buffer, NOW) {
                Ok(received) => {
                    if connections.len() < MAX_CLIENTS
                        && let Some(connection) =
                            accept(&mut server, received, &buffer, &connections)
                    {
                        if let Some(keeper) = &keeper {
                            keeper.add(&connection, &server);
                        }
                        connections.push(connection);
                    }
                }
                Err(CallError::TimedOut) => {}
                // Senza proprietario nessuno può più chiedere nulla.
                Err(_) => {
                    drop(connections);
                    *is_changed = server.is_changed();
                    return Ok(server.into_inner());
                }
            }
        }
        changed = server
            .is_changed()
            .then(|| changed.unwrap_or_else(nova_rt::now));
    }
}

/// Nuovo client consegnato dal proprietario. Senza risultato il canale si chiude.
fn accept<F: FileSystem>(
    server: &mut Server<F>,
    received: Received,
    buffer: &[u8],
    others: &[Connection],
) -> Option<Connection> {
    let (owner::PROTOCOL, owner::CLIENT, [Some(channel), ..]) =
        (received.protocol, received.kind, received.handles)
    else {
        return None;
    };
    let (access, path) = buffer[..received.length].split_first()?;
    let client = server.connect(path, Access::from_byte(*access)?).ok()?;
    Some(Connection::new(Channel(channel), client, others))
}

enum Answer {
    /// Il client resta, e può averne aggiunto un altro.
    Continue(Option<(Channel, Client)>),
    /// Il client ha chiuso il canale o non segue il protocollo.
    Leave,
}

fn answer<F: FileSystem>(
    server: &mut Server<F>,
    connection: &mut Connection,
    keeper: Option<&Keeper>,
    buffer: &mut [u8; MAX_LENGTH],
    has_room: bool,
) -> Answer {
    let received = match connection.channel.receive(buffer, NOW) {
        Ok(received) if received.protocol == PROTOCOL => received,
        Err(CallError::TimedOut) => return Answer::Continue(None),
        _ => return Answer::Leave,
    };
    let request = Request::decode(received.kind, &buffer[..received.length]);
    let place = connection.place;
    let mut opens_or_closes = false;
    let mut is_change = false;
    if let Some(keeper) = keeper {
        keeper.board.set_stage(place, Stage::Busy);
        is_change = request.as_ref().is_some_and(nova_file_server::is_change);
        opens_or_closes = matches!(
            request,
            Some(Request::Open { .. } | Request::Close { .. } | Request::Lock { .. })
        );
        if is_change {
            keeper.board.begin_change();
        }
    }
    let mut new = None;
    let mut handle = None;
    let reply = match request {
        None => Reply::Error(Error::Request),
        Some(Request::Attach) => {
            let [memory, ..] = received.handles;
            let memory = memory.map(SharedMemory);
            // Prima si rinuncia a quella vecchia, che potrebbe essere la stessa.
            connection.memory = None;
            connection.memory = memory.and_then(|memory| {
                let mapped = attach(&memory)?;
                if let Some(keeper) = keeper {
                    keeper.set_memory(place, Some(memory.0));
                }
                Some(mapped)
            });
            match connection.memory {
                Some(_) => Reply::Done,
                None => Reply::Error(Error::Request),
            }
        }
        Some(Request::Share { .. }) if !has_room => Reply::Error(Error::Limit),
        Some(request) => {
            let memory = connection.memory.as_ref();
            let memory = memory.map(|memory| memory as &dyn Memory);
            match server.handle(&mut connection.client, request, memory) {
                Outcome::Reply(reply) => reply,
                Outcome::Shared(client) => match Channel::pair() {
                    Ok([near, far]) => {
                        new = Some((near, client));
                        handle = Some(far.0);
                        Reply::Shared
                    }
                    Err(_) => {
                        server.disconnect(client);
                        Reply::Error(Error::Limit)
                    }
                },
            }
        }
    };
    if let Some(keeper) = keeper {
        keeper.count_request();
        if is_change || server.is_changed() {
            keeper.board.save_server(server);
        }
        if opens_or_closes {
            keeper.board.save_client(place, &connection.client, server);
        }
        keeper.board.set_stage(place, Stage::Answering);
    }
    let sent = send(&connection.channel, &reply, handle);
    if let Some(keeper) = keeper {
        keeper.board.set_stage(place, Stage::Idle);
    }
    if sent.is_err() {
        if let Some((_, client)) = new {
            server.disconnect(client);
        }
        return Answer::Leave;
    }
    Answer::Continue(new)
}

pub(crate) fn attach(memory: &SharedMemory) -> Option<ClientMemory> {
    // Per scrivere un file basta poter leggere la memoria.
    let mapping = memory.map(true).or_else(|_| memory.map(false));
    mapping.ok().map(ClientMemory)
}

/// Non attende: chi non legge le risposte non deve fermare gli altri.
pub(crate) fn send(
    channel: &Channel,
    reply: &Reply,
    handle: Option<Handle>,
) -> Result<(), CallError> {
    let mut data = [0; MAX_LENGTH];
    let (kind, length) = reply.encode(&mut data);
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data: &data[..length],
        handles: [handle, None, None, None],
    };
    channel.send(&mut message, NOW)
}
