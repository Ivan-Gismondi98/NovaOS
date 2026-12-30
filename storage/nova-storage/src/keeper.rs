//! Ciò che sopravvive a questo servizio: chi lo ha avviato conserva una memoria e una coda, e le consegna al successivo.
//!
//! La memoria dice che cosa stava facendo ogni client, e si aggiorna a ogni richiesta. Un canale invece ha un solo
//! possessore: il servizio lo tiene per sé, e lo mette nella coda soltanto prima di terminare per un errore. Finché è lì
//! non si chiude, e il client attende la risposta. Se è il kernel a fermare il servizio, i canali si chiudono.

use alloc::vec::Vec;
use core::cell::Cell;
use core::mem;
use core::sync::atomic::{AtomicU64, Ordering};

use nova_file_protocol::Reply;
use nova_file_server::Server;
use nova_file_server::saved::{Board, Stage};
use nova_rt::ipc::{Channel, Handle};
use nova_rt::memory::SharedMemory;
use nova_rt::queue::{Reading, Sender, Taker};
use nova_vfs::{Error as FileError, FileSystem};

use crate::{ClientMemory, Connection, MAX_CLIENTS, attach, send};

pub(crate) struct Keeper {
    pub(crate) board: Board<ClientMemory>,
    taker: Taker,
    /// Richieste da eseguire prima di interrompersi, zero per non farlo.
    requests: Cell<u64>,
}

/// Handle dei client, in una memoria che si può usare anche dopo un panic. Zero dove non ce n'è uno.
static CHANNELS: [AtomicU64; MAX_CLIENTS] = [const { AtomicU64::new(0) }; MAX_CLIENTS];
/// Memorie condivise. Appartengono a questa lista.
static MEMORIES: [AtomicU64; MAX_CLIENTS] = [const { AtomicU64::new(0) }; MAX_CLIENTS];
static SENDER: AtomicU64 = AtomicU64::new(0);

/// Consegna i client al prossimo servizio. Da qui in poi questo non può più usarli, e deve terminare senza chiudere nulla.
pub(crate) fn hand_over() {
    let Some(sender) = Handle::from_raw(SENDER.swap(0, Ordering::AcqRel)) else {
        return;
    };
    let sender = Sender(sender);
    for (place, (channel, memory)) in CHANNELS.iter().zip(&MEMORIES).enumerate() {
        let [channel, memory] =
            [channel, memory].map(|raw| Handle::from_raw(raw.swap(0, Ordering::AcqRel)));
        if channel.is_none() {
            continue;
        }
        let data = (place as u32).to_le_bytes();
        let count = 1 + usize::from(memory.is_some());
        let mut handles = [channel, memory];
        // La coda ha posto per tutti. Se il kernel non ha memoria il canale si chiude.
        let _ = sender.try_send(&data, &[], &mut handles[..count]);
    }
}

/// Un client nella coda.
struct Record {
    place: usize,
    channel: Handle,
    memory: Option<Handle>,
}

impl Keeper {
    /// `None` se la memoria non va bene: il servizio lavora lo stesso.
    pub(crate) fn new(board: Handle, taker: Handle, sender: Handle) -> Option<Self> {
        let memory = SharedMemory(board).map(true).ok()?;
        // Uno in più: il posto di chi non ne ha trovati.
        let board = Board::new(ClientMemory(memory), MAX_CLIENTS + 1)?;
        SENDER.store(sender.raw(), Ordering::Release);
        // Lo userà `hand_over`.
        mem::forget(sender);
        nova_rt::before_panic_exit(hand_over);
        Some(Self {
            board,
            taker: Taker(taker),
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
        let mut records = Vec::new();
        while records.len() < MAX_CLIENTS
            && let Some(record) = self.take()
        {
            records.push(record);
        }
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

    fn take(&self) -> Option<Record> {
        let mut data = [0; 4];
        let mut handles = [None, None];
        let taken = self
            .taker
            .try_take(&mut data, &mut [], &mut handles, Reading::Whole)
            .ok()?;
        let [channel, memory] = handles;
        let place = u32::from_le_bytes(data) as usize;
        (taken.length == data.len() && place < MAX_CLIENTS).then_some(Record {
            place,
            channel: channel?,
            memory,
        })
    }
}
