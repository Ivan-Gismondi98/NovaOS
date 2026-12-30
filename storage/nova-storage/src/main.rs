//! Servizio dei file: usa un filesystem per conto dei programmi, che ne vedono solo la parte concessa.
//!
//! Il programma che lo avvia, il proprietario, gli consegna una partizione e poi i canali dei client,
//! secondo `nova_file_protocol::owner`. Quando chiude il proprio canale il servizio conclude il lavoro
//! e termina. Dopo un errore di scrittura termina senza altre modifiche: un nuovo avvio riparte
//! dall'ultimo stato coerente.

#![no_std]
#![no_main]

extern crate alloc;

mod disk;

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::arch::naked_asm;
use core::time::Duration;

use disk::{Direct, Partition};
use nova_block_client::RemoteDisk;
use nova_disk_format::{Format, Label, Seed};
use nova_fat::FatFileSystem;
use nova_file_protocol::{Access, Error, MAX_LENGTH, PROTOCOL, Reply, Request, owner};
use nova_file_server::{Client, Memory, Outcome, Server};
use nova_filesystem::Ext4FileSystem;
use nova_ntfs::NtfsFileSystem;
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle, Message, Received, wait_with};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, MAX_WAIT, log_format};
use nova_sealed_volume::Seal;
use nova_vfs::{Error as FileError, FileSystem};

#[global_allocator]
static HEAP: Heap = Heap::new();

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Le modifiche diventano permanenti quando i client si fermano per questo tempo...
const IDLE: Duration = Duration::from_secs(1);
/// ...o comunque dopo questo tempo dalla prima.
const LONGEST: Duration = Duration::from_secs(5);
/// Uno degli oggetti di un'attesa è il canale del proprietario.
const MAX_CLIENTS: usize = MAX_WAIT - 1;

/// Codici di uscita.
const NOT_MOUNTED: u32 = 1;
const DISK_FAILED: u32 = 2;

/// Filesystem della partizione.
enum Files {
    Ext4(Box<Ext4FileSystem<Partition>>),
    Fat(Box<FatFileSystem<Partition>>),
    /// Solo in lettura.
    Ntfs(Box<NtfsFileSystem<Partition>>),
    /// Il disco è stato preparato, e non c'è altro da fare.
    Prepared,
}

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, owner: u64) -> ! {
    let Some(owner) = Handle::from_raw(owner).map(Channel) else {
        panic!("canale del proprietario assente");
    };
    let files = match mount(&owner) {
        Ok(files) => files,
        Err(error) => {
            let _ = log_format(format_args!("Filesystem non utilizzabile: {error:?}"));
            let _ = tell(&owner, owner::FAILED, error.to_byte());
            nova_rt::exit(NOT_MOUNTED)
        }
    };
    let mut is_changed = false;
    let result = match files {
        Files::Ext4(files) => {
            serve(&owner, *files, &mut is_changed).and_then(Ext4FileSystem::unmount)
        }
        Files::Fat(files) => {
            serve(&owner, *files, &mut is_changed).and_then(FatFileSystem::unmount)
        }
        Files::Ntfs(files) => serve(&owner, *files, &mut is_changed).map(drop),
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

fn mount(owner: &Channel) -> Result<Files, Error> {
    let mut data = [0; NEW + Label::MAX_LENGTH];
    let received = owner.receive(&mut data, None);
    let received = received.map_err(|_| Error::Request)?;
    let (owner::PROTOCOL, kind, [Some(disk), ..]) =
        (received.protocol, received.kind, received.handles)
    else {
        return Err(Error::Request);
    };
    let disk = RemoteDisk::new(Channel(disk)).map_err(|_| FileError::Device)?;
    let content = &data[..received.length];
    let mut disk = match kind {
        owner::MOUNT if !content.is_empty() => {
            Partition::sealed(disk, &Seal::decode(content).ok_or(Error::Request)?)?
        }
        _ => Partition::Plain(Direct(disk)),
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
        Files::Ext4(Box::new(Ext4FileSystem::mount(disk, now)?))
    } else if nova_ntfs::is_present(&mut disk)? {
        Files::Ntfs(Box::new(NtfsFileSystem::mount(disk)?))
    } else {
        Files::Fat(Box::new(FatFileSystem::mount_to_change(disk, now)?))
    };
    let is_read_only = match &files {
        Files::Ext4(files) => files.is_read_only(),
        Files::Fat(files) => files.is_read_only(),
        Files::Ntfs(_) => true,
        Files::Prepared => false,
    };
    tell(owner, owner::READY, is_read_only.into()).map_err(|_| Error::Request)?;
    Ok(files)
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

struct ClientMemory(Mapping);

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

struct Connection {
    channel: Channel,
    client: Client,
    memory: Option<ClientMemory>,
}

impl Connection {
    fn new(channel: Channel, client: Client) -> Self {
        Self {
            channel,
            client,
            memory: None,
        }
    }
}

/// Lavora finché il proprietario non chiude il canale, poi restituisce il filesystem. `is_changed` dice se alla fine
/// c'erano modifiche non ancora permanenti.
fn serve<F: FileSystem>(owner: &Channel, files: F, is_changed: &mut bool) -> Result<F, FileError> {
    let mut server = Server::new(files);
    let mut connections: Vec<Connection> = Vec::with_capacity(MAX_CLIENTS);
    let mut buffer = [0; MAX_LENGTH];
    let mut numbers = vec![0; MAX_WAIT];
    // Momento della prima modifica non ancora permanente.
    let mut changed: Option<Duration> = None;
    loop {
        let timeout = changed.map(|start| {
            let end = start + LONGEST;
            IDLE.min(end.saturating_sub(nova_rt::now()))
        });
        let ready = {
            let channels = connections.iter().map(|connection| &connection.channel.0);
            let handles: Vec<_> = core::iter::once(&owner.0).chain(channels).collect();
            wait_with(&mut numbers, &handles, timeout)
        };
        if ready == Err(CallError::TimedOut) || timeout == NOW {
            *is_changed = server.is_changed();
            server.sync()?;
            changed = None;
        }

        match owner.receive(&mut buffer, NOW) {
            Ok(received) => {
                if let Some(connection) = accept(&mut server, received, &buffer)
                    && connections.len() < MAX_CLIENTS
                {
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

        // Una richiesta per ogni client, così nessuno blocca gli altri.
        let mut index = 0;
        while index < connections.len() {
            let has_room = connections.len() < MAX_CLIENTS;
            match answer(&mut server, &mut connections[index], &mut buffer, has_room) {
                Answer::Continue(new) => {
                    connections.extend(new);
                    index += 1;
                }
                Answer::Leave => {
                    let connection = connections.remove(index);
                    server.disconnect(connection.client);
                }
            }
            if server.has_failed() {
                *is_changed = true;
                return Err(FileError::Device);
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
) -> Option<Connection> {
    let (owner::PROTOCOL, owner::CLIENT, [Some(channel), ..]) =
        (received.protocol, received.kind, received.handles)
    else {
        return None;
    };
    let (access, path) = buffer[..received.length].split_first()?;
    let client = server.connect(path, Access::from_byte(*access)?).ok()?;
    Some(Connection::new(Channel(channel), client))
}

enum Answer {
    /// Il client resta, e può averne aggiunto un altro.
    Continue(Option<Connection>),
    /// Il client ha chiuso il canale o non segue il protocollo.
    Leave,
}

fn answer<F: FileSystem>(
    server: &mut Server<F>,
    connection: &mut Connection,
    buffer: &mut [u8; MAX_LENGTH],
    has_room: bool,
) -> Answer {
    let received = match connection.channel.receive(buffer, NOW) {
        Ok(received) if received.protocol == PROTOCOL => received,
        Err(CallError::TimedOut) => return Answer::Continue(None),
        _ => return Answer::Leave,
    };
    let request = Request::decode(received.kind, &buffer[..received.length]);
    let mut new = None;
    let mut handle = None;
    let reply = match request {
        None => Reply::Error(Error::Request),
        Some(Request::Attach) => {
            let [memory, ..] = received.handles;
            // Prima si rinuncia a quella vecchia, che potrebbe essere la stessa.
            connection.memory = None;
            connection.memory = memory.and_then(attach);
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
                        new = Some(Connection::new(near, client));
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
    if send(&connection.channel, &reply, handle).is_err() {
        if let Some(connection) = new {
            server.disconnect(connection.client);
        }
        return Answer::Leave;
    }
    Answer::Continue(new)
}

fn attach(handle: Handle) -> Option<ClientMemory> {
    let memory = SharedMemory(handle);
    // Per scrivere un file basta poter leggere la memoria.
    let mapping = memory.map(true).or_else(|_| memory.map(false));
    mapping.ok().map(ClientMemory)
}

/// Non attende: chi non legge le risposte non deve fermare gli altri.
fn send(channel: &Channel, reply: &Reply, handle: Option<Handle>) -> Result<(), CallError> {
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
