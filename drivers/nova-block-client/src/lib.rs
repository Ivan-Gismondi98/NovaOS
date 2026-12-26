//! Disco, o parte di un disco, raggiunto tramite il suo driver.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

pub use nova_block::SECTOR;
use nova_block::{Description, MAX_LENGTH, PROTOCOL, Part, Request, Transfer, reply};
use nova_rt::Rights;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::{Mapping, SharedMemory};

/// Memoria per scambiare dati con il driver.
const MEMORY: usize = 256 * 1024;
/// Un driver bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Il driver ha rifiutato la richiesta, il disco non l'ha eseguita oppure non c'è più.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskError;

pub struct RemoteDisk {
    channel: Channel,
    memory: Mapping,
    description: Description,
}

impl RemoteDisk {
    /// Usa il disco raggiunto dal canale.
    pub fn new(channel: Channel) -> Result<Self, DiskError> {
        let shared = SharedMemory::new(MEMORY).map_err(|_| DiskError)?;
        let memory = shared.map(true).map_err(|_| DiskError)?;
        let rights = Rights::READ | Rights::WRITE | Rights::TRANSFER;
        let copy = shared.0.duplicate(rights).map_err(|_| DiskError)?;
        let mut answer = [0; Description::LENGTH];
        expect_done(ask(&channel, Request::Attach, Some(copy), &mut answer)?.0)?;
        let (kind, length, _) = ask(&channel, Request::Describe, None, &mut answer)?;
        let description = Description::decode(&answer[..length])
            .filter(|description| kind == reply::DESCRIPTION && description.largest > 0)
            .ok_or(DiskError)?;
        Ok(Self {
            channel,
            memory,
            description,
        })
    }

    /// Canale su cui il driver avvisa quando termina, chiudendolo.
    #[must_use]
    pub fn channel(&self) -> &Channel {
        &self.channel
    }

    #[must_use]
    pub fn description(&self) -> &Description {
        &self.description
    }

    /// Chiede un canale limitato a una parte: chi lo riceve non può raggiungere il resto.
    pub fn share(&self, first: u64, sectors: u64) -> Result<Channel, DiskError> {
        let request = Request::Share(Part { first, sectors });
        let answer = &mut [0; Description::LENGTH];
        match ask(&self.channel, request, None, answer)? {
            (reply::SHARED, _, Some(channel)) => Ok(Channel(channel)),
            _ => Err(DiskError),
        }
    }

    /// Come [`Self::share`], ma chi riceve il canale può solo leggere.
    pub fn share_read_only(&self, first: u64, sectors: u64) -> Result<Channel, DiskError> {
        let channel = self.share(first, sectors)?;
        let answer = &mut [0; Description::LENGTH];
        expect_done(ask(&channel, Request::Protect, None, answer)?.0)?;
        Ok(channel)
    }

    fn request(&self, request: Request) -> Result<(), DiskError> {
        let mut answer = [0; Description::LENGTH];
        expect_done(ask(&self.channel, request, None, &mut answer)?.0)
    }

    /// Divide `length` byte, a partire da `sector`, in richieste che il driver accetta. L'azione
    /// riceve posizione e lunghezza di ogni parte.
    fn split(
        &self,
        sector: u64,
        length: usize,
        mut action: impl FnMut(Transfer, usize, usize) -> Result<(), DiskError>,
    ) -> Result<(), DiskError> {
        let largest = (self.description.largest as usize).min(MEMORY / SECTOR) * SECTOR;
        for start in (0..length).step_by(largest) {
            let part = largest.min(length - start);
            let sector = sector + (start / SECTOR) as u64;
            let count = (part / SECTOR) as u32;
            let end = sector.checked_add(count.into()).ok_or(DiskError)?;
            if !part.is_multiple_of(SECTOR) || end > self.description.sectors {
                return Err(DiskError);
            }
            let transfer = Transfer {
                sector,
                count,
                offset: 0,
            };
            action(transfer, start, part)?;
        }
        Ok(())
    }

    /// Legge settori interi.
    pub fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.split(sector, target.len(), |transfer, start, length| {
            self.request(Request::Read(transfer))?;
            self.memory.read(0, &mut target[start..start + length]);
            Ok(())
        })
    }

    /// Scrive settori interi, che diventano permanenti con [`Self::flush`].
    pub fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.split(sector, source.len(), |transfer, start, length| {
            self.memory.write(0, &source[start..start + length]);
            self.request(Request::Write(transfer))
        })
    }

    pub fn flush(&mut self) -> Result<(), DiskError> {
        self.request(Request::Flush)
    }
}

fn expect_done(kind: u32) -> Result<(), DiskError> {
    if kind == reply::DONE {
        Ok(())
    } else {
        Err(DiskError)
    }
}

/// Restituisce tipo, lunghezza e handle della risposta.
fn ask(
    channel: &Channel,
    request: Request,
    handle: Option<Handle>,
    answer: &mut [u8; Description::LENGTH],
) -> Result<(u32, usize, Option<Handle>), DiskError> {
    let mut data = [0; MAX_LENGTH];
    let (kind, length) = request.encode(&mut data);
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data: &data[..length],
        handles: [handle, None, None, None],
    };
    channel.send(&mut message, TIMEOUT).map_err(|_| DiskError)?;
    let received = channel.receive(answer, TIMEOUT).map_err(|_| DiskError)?;
    if received.protocol == PROTOCOL {
        let [handle, ..] = received.handles;
        Ok((received.kind, received.length, handle))
    } else {
        Err(DiskError)
    }
}
