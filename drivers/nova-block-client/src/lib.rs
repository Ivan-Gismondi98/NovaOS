//! Disco, o parte di un disco, raggiunto tramite il suo driver.

#![no_std]
#![forbid(unsafe_code)]

use core::ops::Range;
use core::time::Duration;

pub use nova_block::SECTOR;
use nova_block::{Description, MAX_LENGTH, PROTOCOL, Part, Request, Transfer, reply};
use nova_rt::Rights;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_vfs::Disk;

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
            .filter(|description| {
                kind == reply::DESCRIPTION
                    && description.largest >= description.block
                    && description.is_aligned(description.largest.into())
            })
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
    /// riceve ogni richiesta, il primo byte utile nella memoria, e posizione e lunghezza dei dati.
    ///
    /// Se il disco ha settori più grandi le richieste li comprendono interi.
    fn split(
        &self,
        sector: u64,
        length: usize,
        mut action: impl FnMut(Transfer, usize, Range<usize>) -> Result<(), DiskError>,
    ) -> Result<(), DiskError> {
        let largest = u64::from(self.description.largest).min((MEMORY / SECTOR) as u64);
        let block = u64::from(self.description.block);
        let count = (length / SECTOR) as u64;
        let end = sector.checked_add(count).ok_or(DiskError)?;
        if !length.is_multiple_of(SECTOR) || end > self.description.sectors {
            return Err(DiskError);
        }
        let mut position = sector;
        while position < end {
            let first = position - position % block;
            let next = end.min(first + largest);
            let transfer = Transfer {
                sector: first,
                count: (next.next_multiple_of(block) - first) as u32,
                offset: 0,
            };
            let [start, stop] = [position, next].map(|place| (place - sector) as usize * SECTOR);
            action(transfer, (position - first) as usize * SECTOR, start..stop)?;
            position = next;
        }
        Ok(())
    }

    /// Legge settori interi.
    pub fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.split(sector, target.len(), |transfer, offset, part| {
            self.request(Request::Read(transfer))?;
            self.memory.read(offset, &mut target[part]);
            Ok(())
        })
    }

    /// Scrive settori interi, che diventano permanenti con [`Self::flush`].
    ///
    /// Se il disco ha settori più grandi e i dati non li riempiono, il resto si legge e si riscrive com'era. Nessun altro
    /// deve scrivervi nello stesso momento.
    pub fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.split(sector, source.len(), |transfer, offset, part| {
            if transfer.length() != part.len() as u64 {
                self.request(Request::Read(transfer))?;
            }
            self.memory.write(offset, &source[part]);
            self.request(Request::Write(transfer))
        })
    }

    pub fn flush(&mut self) -> Result<(), DiskError> {
        self.request(Request::Flush)
    }
}

/// Per i filesystem.
impl Disk for RemoteDisk {
    fn sectors(&self) -> u64 {
        self.description.sectors
    }

    fn is_read_only(&self) -> bool {
        self.description.read_only
    }

    fn block(&self) -> u32 {
        self.description.block
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), nova_vfs::DiskError> {
        self.read(sector, target).map_err(|_| nova_vfs::DiskError)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), nova_vfs::DiskError> {
        self.write(sector, source).map_err(|_| nova_vfs::DiskError)
    }

    fn flush(&mut self) -> Result<(), nova_vfs::DiskError> {
        self.flush().map_err(|_| nova_vfs::DiskError)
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
