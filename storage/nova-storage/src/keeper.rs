//! Ciò che sopravvive a questo servizio: chi lo ha avviato conserva una memoria, e la consegna al successivo.
//!
//! La memoria dice che cosa stava facendo ogni client, e si aggiorna a ogni richiesta. Un canale invece ha un solo
//! possessore: il servizio lo tiene per sé, e lo consegna soltanto prima di terminare per un errore. Finché è in viaggio
//! non si chiude, e il client attende la risposta. Se è il kernel a fermare il servizio, i canali si chiudono.
//!
//! In un canale stanno pochi messaggi, quindi i client viaggiano in canali più piccoli, dentro uno solo:
//!
//! ```text
//! canale consegnato ── fino a 32 gruppi ── 16 client ciascuno
//! ```

use alloc::vec::Vec;
use core::cell::Cell;
use core::mem;
use core::sync::atomic::{AtomicU64, Ordering};

use nova_file_protocol::{Reply, owner};
use nova_file_server::Server;
use nova_file_server::saved::{Board, Stage};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::SharedMemory;
use nova_vfs::{Error as FileError, FileSystem};

use crate::{ClientMemory, Connection, MAX_CLIENTS, NOW, attach, send};

pub(crate) struct Keeper {
    pub(crate) board: Board<ClientMemory>,
    /// Client del servizio precedente.
    clients: Cell<Option<Handle>>,
    /// Richieste da eseguire prima di interrompersi, zero per non farlo.
    requests: Cell<u64>,
}

/// Handle dei client, in una memoria che si può usare anche dopo un panic. Zero dove non ce n'è uno.
static CHANNELS: [AtomicU64; MAX_CLIENTS] = [const { AtomicU64::new(0) }; MAX_CLIENTS];
/// Memorie condivise. Appartengono a questa lista.
static MEMORIES: [AtomicU64; MAX_CLIENTS] = [const { AtomicU64::new(0) }; MAX_CLIENTS];
/// Canale verso chi ha avviato il servizio.
static OWNER: AtomicU64 = AtomicU64::new(0);

/// Messaggi che un canale può contenere, almeno.
const MESSAGES: usize = 8;
const CLIENTS_PER_MESSAGE: usize = 2;
const GROUP: usize = MESSAGES * CLIENTS_PER_MESSAGE;
const _: () = assert!(
    MAX_CLIENTS <= GROUP * MESSAGES * 4,
    "non c'è posto per tutti"
);
/// Al posto di chi manca.
const NOBODY: u16 = u16::MAX;

/// Consegna i client al prossimo servizio. Da qui in poi questo non può più usarli, e deve terminare senza chiudere nulla.
/// Senza memoria i canali si chiudono, come se non ci fosse.
pub(crate) fn hand_over() {
    let Some(owner) = Handle::from_raw(OWNER.swap(0, Ordering::AcqRel)) else {
        return;
    };
    let owner = Channel(owner);
    let _ = try_hand_over(&owner);
    // Appartiene a chi l'ha indicato.
    mem::forget(owner);
}

fn try_hand_over(owner: &Channel) -> Result<(), CallError> {
    let [near, far] = Channel::pair()?;
    let mut places = 0..MAX_CLIENTS;
    let mut next = || places.find(|place| CHANNELS[*place].load(Ordering::Acquire) != 0);
    let mut is_finished = false;
    while !is_finished {
        let mut groups = [const { None }; 4];
        for group in &mut groups {
            let [group_near, group_far] = Channel::pair()?;
            for _ in 0..MESSAGES {
                let clients = [next(), next()];
                is_finished |= clients[1].is_none();
                if clients[0].is_some() {
                    send_clients(&group_near, clients)?;
                }
            }
            *group = Some(group_far.0);
        }
        near.send(&mut message(&[], groups), NOW)?;
    }
    let handles = [Some(far.0), None, None, None];
    owner.send(&mut message(&[], handles), NOW)
}

fn send_clients(
    group: &Channel,
    places: [Option<usize>; CLIENTS_PER_MESSAGE],
) -> Result<(), CallError> {
    let take = |place: Option<usize>, handles: &[AtomicU64]| {
        Handle::from_raw(handles[place?].swap(0, Ordering::AcqRel))
    };
    let [first, second] = places;
    let handles = [
        take(first, &CHANNELS),
        take(first, &MEMORIES),
        take(second, &CHANNELS),
        take(second, &MEMORIES),
    ];
    let mut data = [0; 8];
    for (index, (place, data)) in places.iter().zip(data.as_chunks_mut::<4>().0).enumerate() {
        let place = place.map_or(NOBODY, |place| place as u16);
        data[..2].copy_from_slice(&place.to_le_bytes());
        data[2] = handles[index * 2 + 1].is_some().into();
    }
    // Gli handle assenti non viaggiano: chi riceve li ritrova in ordine.
    let mut present = [const { None }; 4];
    for (place, handle) in present.iter_mut().zip(handles.into_iter().flatten()) {
        *place = Some(handle);
    }
    group.send(&mut message(&data, present), NOW)
}

fn message(data: &[u8], handles: [Option<Handle>; 4]) -> Message<'_> {
    Message {
        protocol: owner::PROTOCOL,
        kind: owner::CLIENTS,
        data,
        handles,
    }
}

/// Un client consegnato da un altro servizio.
struct Record {
    place: usize,
    channel: Handle,
    memory: Option<Handle>,
}

/// I client scritti da [`hand_over`].
fn read_clients(clients: Handle) -> Vec<Record> {
    let mut records = Vec::new();
    let clients = Channel(clients);
    while let Ok(received) = clients.receive(&mut [], NOW) {
        for group in received.handles.into_iter().flatten() {
            let group = Channel(group);
            let mut data = [0; 8];
            while let Ok(received) = group.receive(&mut data, NOW) {
                let mut handles = received.handles.into_iter().flatten();
                for client in data.as_chunks::<4>().0 {
                    let place = u16::from_le_bytes([client[0], client[1]]);
                    if place == NOBODY {
                        continue;
                    }
                    let Some(channel) = handles.next() else {
                        break;
                    };
                    let memory = if client[2] == 0 { None } else { handles.next() };
                    let place = usize::from(place);
                    if place < MAX_CLIENTS && records.len() < MAX_CLIENTS {
                        records.push(Record {
                            place,
                            channel,
                            memory,
                        });
                    }
                }
            }
        }
    }
    records
}

impl Keeper {
    /// `None` se la memoria non va bene: il servizio lavora lo stesso.
    pub(crate) fn new(board: Handle, clients: Option<Handle>, owner: &Channel) -> Option<Self> {
        let memory = SharedMemory(board).map(true).ok()?;
        // Uno in più: il posto di chi non ne ha trovati.
        let board = Board::new(ClientMemory(memory), MAX_CLIENTS + 1)?;
        OWNER.store(owner.0.raw(), Ordering::Release);
        nova_rt::before_panic_exit(hand_over);
        Some(Self {
            board,
            clients: Cell::new(clients),
            requests: Cell::new(0),
        })
    }

    pub(crate) fn interrupt_after(&self, requests: u64) {
        self.requests.set(requests);
    }

    pub(crate) fn count_request(&self) {
        let requests = self.requests.get();
        assert!(requests != 1, "interruzione di prova");
        self.requests.set(requests.saturating_sub(1));
    }

    /// Annota un client nuovo.
    pub(crate) fn add<F>(&self, connection: &Connection, server: &Server<F>) {
        let place = connection.place;
        let Some(channel) = CHANNELS.get(place) else {
            return;
        };
        self.board.save_client(place, &connection.client, server);
        self.board.set_stage(place, Stage::Idle);
        channel.store(connection.channel.0.raw(), Ordering::Release);
    }

    /// Dimentica un client, il cui canale sta per chiudersi.
    pub(crate) fn remove(&self, place: usize) {
        if let Some(channel) = CHANNELS.get(place) {
            channel.store(0, Ordering::Release);
        }
        self.board.set_stage(place, Stage::Free);
        self.set_memory(place, None);
    }

    /// Conserva la memoria condivisa di un client, al posto di quella precedente.
    pub(crate) fn set_memory(&self, place: usize, memory: Option<Handle>) {
        let Some(old) = MEMORIES.get(place) else {
            return;
        };
        let raw = memory.as_ref().map_or(0, Handle::raw);
        mem::forget(memory);
        drop(Handle::from_raw(old.swap(raw, Ordering::AcqRel)));
    }

    pub(crate) fn save_all<F>(&self, server: &Server<F>, connections: &[Connection]) {
        self.board.save_server(server);
        for connection in connections {
            self.board
                .save_client(connection.place, &connection.client, server);
        }
    }

    /// Ritrova i client di un servizio che si è interrotto. Chi attendeva una risposta riceve un errore: non si sa se la
    /// richiesta è stata eseguita, e ripeterla potrebbe interrompere anche questo servizio.
    pub(crate) fn restore<F: FileSystem>(
        &self,
        server: &mut Server<F>,
        connections: &mut Vec<Connection>,
    ) {
        let losses = self.board.losses();
        let records = self.clients.take().map(read_clients).unwrap_or_default();
        let mut count = 0;
        for record in records {
            let place = record.place;
            let stage = self.board.stage(place);
            let client = match stage {
                Stage::Idle | Stage::Busy => server.restore(&self.board, place, &losses),
                Stage::Free | Stage::Answering => None,
            };
            let Some(client) = client else {
                self.board.set_stage(place, Stage::Free);
                continue;
            };
            let memory = record.memory.map(SharedMemory);
            let connection = Connection {
                channel: Channel(record.channel),
                client,
                memory: memory.as_ref().and_then(attach),
                place,
            };
            self.add(&connection, server);
            self.set_memory(place, memory.map(|memory| memory.0));
            if stage == Stage::Busy {
                self.board.set_stage(place, Stage::Answering);
                let reply = Reply::Error(FileError::Device.into());
                // Se non la riceve ha già chiuso il canale, e lo si scopre subito dopo.
                let _ = send(&connection.channel, &reply, None);
            }
            self.board.set_stage(place, Stage::Idle);
            connections.push(connection);
            count += 1;
        }
        self.board.save_server(server);
        if count > 0 {
            let _ = nova_rt::log_format(format_args!("Servizio dei file ripreso: {count} client"));
        }
    }
}
