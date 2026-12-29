//! Base comune dei driver dei dischi: client, memoria e parti di un disco, secondo il protocollo di `nova-block`.
//!
//! Controlla ogni richiesta. Al driver resta da eseguire un'[`Operation`] già valida.

#![no_std]

use nova_block::{Description, Part, Request, Transfer, reply};
use nova_driver::{Error, MAX_CLIENTS, MAX_MESSAGE, MAX_STATE, Reply, Saved};
use nova_rt::device::Control;
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CONTIGUOUS_MEMORY, CallError};

/// Come il driver raggiunge la memoria di un client.
pub trait Memory {
    /// Ciò che serve per usarla.
    type Place;

    /// Rende raggiungibile una memoria. `None` se non è possibile.
    fn attach(
        &mut self,
        memory: &SharedMemory,
        mapping: Mapping,
    ) -> Result<Option<Self::Place>, Error>;

    /// Nessuno userà più la memoria.
    fn detach(&mut self, place: Self::Place) -> Result<(), Error>;
}

/// Memoria dei client, che il disco raggiunge da sé.
pub struct Direct(pub Control);

impl Memory for Direct {
    /// Indirizzo valido per il disco.
    type Place = u64;

    fn attach(&mut self, memory: &SharedMemory, _: Mapping) -> Result<Option<u64>, Error> {
        match self.0.attach(memory) {
            Ok(address) => Ok(Some(address)),
            Err(CallError::Closed) => Err(CallError::Closed.into()),
            // Già collegata per un altro client, oppure memoria del driver esaurita.
            Err(_) => Ok(None),
        }
    }

    fn detach(&mut self, address: u64) -> Result<(), Error> {
        Ok(self.0.detach(address)?)
    }
}

/// Byte consecutivi nella memoria di un client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Data {
    pub offset: u32,
    /// Al massimo quella di [`Description::largest`].
    pub length: u32,
}

/// Lavoro per il disco, con la posizione sul disco intero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Read { sector: u64, data: Data },
    Write { sector: u64, data: Data },
    Flush,
}

pub enum Step {
    /// La richiesta è conclusa.
    Reply(Reply),
    /// Va eseguito il lavoro, poi si risponde `DONE` o `FAILED`.
    Execute(Operation),
}

/// Memoria di un client, raggiungibile dal driver.
struct Attached<P> {
    memory: SharedMemory,
    place: P,
    length: u64,
    /// Il disco la può modificare.
    is_writable: bool,
}

pub struct Server<M: Memory> {
    pub memory: M,
    attached: [Option<Attached<M::Place>>; MAX_CLIENTS],
    /// Parte del disco che ogni client può raggiungere, se non è il disco intero.
    parts: [Option<Part>; MAX_CLIENTS],
    /// Client che possono solo leggere.
    protected: [bool; MAX_CLIENTS],
}

impl<M: Memory> Server<M> {
    pub fn new(memory: M) -> Self {
        Self {
            memory,
            attached: [const { None }; MAX_CLIENTS],
            parts: [None; MAX_CLIENTS],
            protected: [false; MAX_CLIENTS],
        }
    }

    /// Controlla una richiesta. `disk` è la descrizione del disco intero.
    pub fn handle(
        &mut self,
        request: nova_driver::Request,
        buffer: &mut [u8; MAX_MESSAGE],
        disk: Description,
    ) -> Result<Step, Error> {
        let client = request.client;
        let kind = match Request::decode(request.kind, &buffer[..request.length]) {
            Some(Request::Describe) => {
                let description = self.describe(client, disk);
                buffer[..Description::LENGTH].copy_from_slice(&description.encode());
                return Ok(Step::Reply(Reply {
                    length: Description::LENGTH,
                    ..Reply::new(reply::DESCRIPTION)
                }));
            }
            Some(Request::Attach) => {
                let [memory, ..] = request.handles;
                self.detach(client)?;
                match memory {
                    Some(memory) => self.attach(client, SharedMemory(memory))?,
                    None => reply::REFUSED,
                }
            }
            Some(Request::Read(transfer)) => match self.transfer(client, disk, false, transfer) {
                Some(operation) => return Ok(Step::Execute(operation)),
                None => reply::REFUSED,
            },
            Some(Request::Write(transfer)) => match self.transfer(client, disk, true, transfer) {
                Some(operation) => return Ok(Step::Execute(operation)),
                None => reply::REFUSED,
            },
            Some(Request::Flush) => return Ok(Step::Execute(Operation::Flush)),
            Some(Request::Share(part)) => {
                let is_whole = disk.is_aligned(part.first) && disk.is_aligned(part.sectors);
                let part = self.part(client, disk).part(part).filter(|_| is_whole);
                match (part, request.free) {
                    (Some(part), Some(free)) => {
                        self.parts[free] = Some(part);
                        self.protected[free] = self.protected[client];
                        reply::SHARED
                    }
                    _ => reply::REFUSED,
                }
            }
            Some(Request::Protect) => {
                self.protected[client] = true;
                reply::DONE
            }
            None => reply::REFUSED,
        };
        Ok(Step::Reply(Reply {
            share: kind == reply::SHARED,
            ..Reply::new(kind)
        }))
    }

    pub fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.parts[client] = None;
        self.protected[client] = false;
        self.detach(client)
    }

    /// Ciò che serve a [`Self::restore`] per ritrovare un client, con la sua memoria e la sua parte del disco. I byte da
    /// 2 a 7 restano liberi per il driver.
    pub fn save(&mut self, client: usize) -> Saved {
        let mut state = [0; MAX_STATE];
        let part = self.parts[client];
        state[0] = part.is_some().into();
        state[1] = self.protected[client].into();
        if let Some(Part { first, sectors }) = part {
            state[8..16].copy_from_slice(&first.to_le_bytes());
            state[16..].copy_from_slice(&sectors.to_le_bytes());
        }
        // Il disco viene fermato subito dopo: la memoria non va scollegata.
        let memory = self.attached[client].take();
        Saved {
            state,
            handle: memory.map(|attached| attached.memory.0),
        }
    }

    /// Ritrova un client lasciato da un altro driver dello stesso disco, `disk`. Falso se non è più possibile.
    pub fn restore(
        &mut self,
        client: usize,
        saved: Saved,
        disk: Description,
    ) -> Result<bool, Error> {
        let (words, _) = saved.state.as_chunks::<8>();
        let part = Part {
            first: u64::from_le_bytes(words[1]),
            sectors: u64::from_le_bytes(words[2]),
        };
        if saved.state[0] != 0 {
            let whole = Part {
                first: 0,
                sectors: disk.sectors,
            };
            // Il disco può essere stato sostituito con uno più piccolo.
            let Some(part) = whole.part(part) else {
                return Ok(false);
            };
            self.parts[client] = Some(part);
        }
        self.protected[client] = saved.state[1] != 0;
        match saved.handle {
            Some(memory) => Ok(self.attach(client, SharedMemory(memory))? == reply::DONE),
            None => Ok(true),
        }
    }

    /// Memoria a cui si riferisce un'[`Operation`] di questo client.
    pub fn place(&self, client: usize) -> Option<&M::Place> {
        Some(&self.attached[client].as_ref()?.place)
    }

    /// Parte del disco che il client può raggiungere.
    fn part(&self, client: usize, disk: Description) -> Part {
        self.parts[client].unwrap_or(Part {
            first: 0,
            sectors: disk.sectors,
        })
    }

    /// Descrizione della parte raggiungibile, come se fosse un disco.
    fn describe(&self, client: usize, disk: Description) -> Description {
        Description {
            sectors: self.part(client, disk).sectors,
            read_only: disk.read_only || self.protected[client],
            ..disk
        }
    }

    fn detach(&mut self, client: usize) -> Result<(), Error> {
        // Tra una richiesta e l'altra il disco non usa la memoria del client.
        match self.attached[client].take() {
            Some(memory) => self.memory.detach(memory.place),
            None => Ok(()),
        }
    }

    /// Collega la memoria di un client. Restituisce il tipo della risposta.
    fn attach(&mut self, client: usize, memory: SharedMemory) -> Result<u32, Error> {
        // Renderla accessibile ne rivela lunghezza e diritti. Il disco va protetto da richieste oltre la
        // memoria o contrarie ai diritti: può reagire bloccandosi per tutti.
        let (mapping, is_writable) = match memory.map(true) {
            Err(CallError::Rights) => (memory.map(false), false),
            mapping => (mapping, true),
        };
        let Ok(mapping) = mapping else {
            return Ok(reply::REFUSED);
        };
        let length = mapping.length() as u64;
        // Un disco può ricevere un solo indirizzo: oltre questa dimensione raggiungerebbe memoria altrui.
        if length > CONTIGUOUS_MEMORY {
            return Ok(reply::REFUSED);
        }
        let Some(place) = self.memory.attach(&memory, mapping)? else {
            return Ok(reply::REFUSED);
        };
        self.attached[client] = Some(Attached {
            memory,
            place,
            length,
            is_writable,
        });
        Ok(reply::DONE)
    }

    /// `None` se la richiesta non è valida.
    fn transfer(
        &self,
        client: usize,
        disk: Description,
        is_write: bool,
        transfer: Transfer,
    ) -> Option<Operation> {
        let description = self.describe(client, disk);
        let memory = self.attached[client].as_ref()?;
        let is_allowed = if is_write {
            !description.read_only
        } else {
            memory.is_writable
        };
        if !is_allowed || !transfer.fits(&description, memory.length) {
            return None;
        }
        let data = Data {
            offset: transfer.offset,
            // `fits` limita la lunghezza a quella massima.
            length: transfer.length() as u32,
        };
        let sector = self.part(client, disk).first + transfer.sector;
        Some(if is_write {
            Operation::Write { sector, data }
        } else {
            Operation::Read { sector, data }
        })
    }
}
