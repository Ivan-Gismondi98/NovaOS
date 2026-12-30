//! Ciò che sopravvive a questo servizio: chi lo ha avviato conserva la memoria e la coda, e le consegna al successivo.
//!
//! La memoria dice che cosa stava facendo ogni client. La coda contiene per ognuno il suo numero, il canale e la memoria
//! condivisa: finché sono lì il canale non si chiude, e il client attende la risposta.

use alloc::vec::Vec;
use core::cell::Cell;

use nova_file_protocol::Reply;
use nova_file_server::Server;
use nova_file_server::saved::{Board, Stage};
use nova_rt::Rights;
use nova_rt::ipc::{Channel, Handle};
use nova_rt::memory::SharedMemory;
use nova_rt::queue::{Reading, Sender, Taker};
use nova_vfs::{Error as FileError, FileSystem};

use crate::{ClientMemory, Connection, MAX_CLIENTS, attach, send};

pub(crate) struct Keeper {
    pub(crate) board: Board<ClientMemory>,
    taker: Taker,
    sender: Sender,
    /// Richieste da eseguire prima di interrompersi, zero per non farlo.
    requests: Cell<u64>,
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
        Some(Self {
            // Uno in più: il posto di chi non ne ha trovati.
            board: Board::new(ClientMemory(memory), MAX_CLIENTS + 1)?,
            taker: Taker(taker),
            sender: Sender(sender),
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

    /// Conserva un client nuovo. Se non è possibile il client perderà il canale insieme al servizio.
    pub(crate) fn add<F>(&self, connection: &Connection, server: &Server<F>) {
        let place = connection.place;
        self.board.save_client(place, &connection.client, server);
        let rights = Rights::SEND | Rights::RECEIVE | Rights::WAIT | Rights::TRANSFER;
        let rights = rights | Rights::DUPLICATE;
        let Ok(channel) = connection.channel.0.duplicate(rights) else {
            return;
        };
        self.put(Record {
            place,
            channel,
            memory: None,
        });
        self.board.set_stage(place, Stage::Idle);
    }

    /// Dimentica un client: solo così il suo canale si chiude davvero.
    pub(crate) fn remove(&self, place: usize) {
        self.board.set_stage(place, Stage::Free);
        drop(self.find(place));
    }

    /// Conserva la memoria condivisa di un client, al posto di quella precedente.
    pub(crate) fn set_memory(&self, place: usize, memory: Handle) {
        if let Some(mut record) = self.find(place) {
            record.memory = Some(memory);
            self.put(record);
        }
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
            let (Some(client), Ok(channel)) = (
                client,
                record
                    .channel
                    .duplicate(Rights::SEND | Rights::RECEIVE | Rights::WAIT | Rights::DUPLICATE),
            ) else {
                self.board.set_stage(place, Stage::Free);
                continue;
            };
            let record_memory = record.memory.map(SharedMemory);
            let memory = record_memory.as_ref().and_then(attach);
            let connection = Connection {
                channel: Channel(channel),
                client,
                memory,
                place,
            };
            self.board.save_client(place, &connection.client, server);
            self.put(Record {
                place,
                channel: record.channel,
                memory: record_memory.map(|memory| memory.0),
            });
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

    /// Prende il client indicato e rimette gli altri in coda.
    fn find(&self, place: usize) -> Option<Record> {
        for _ in 0..MAX_CLIENTS {
            let record = self.take()?;
            if record.place == place {
                return Some(record);
            }
            self.put(record);
        }
        None
    }

    fn put(&self, record: Record) {
        let data = (record.place as u32).to_le_bytes();
        let mut handles = [Some(record.channel), record.memory];
        let count = 1 + usize::from(handles[1].is_some());
        // La coda ha posto per tutti. Se il kernel non ha memoria il client non sarà conservato.
        let _ = self.sender.try_send(&data, &[], &mut handles[..count]);
    }
}
