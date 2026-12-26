//! Partizione di un disco raggiunto tramite il suo driver.

use core::time::Duration;

use nova_block::{Description, MAX_LENGTH, PROTOCOL, Request, SECTOR, Transfer, reply};
use nova_filesystem::{Disk, DiskError};
use nova_rt::Rights;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::{Mapping, SharedMemory};

/// Memoria per scambiare dati con il driver.
const MEMORY: usize = 256 * 1024;
/// Un driver bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

pub(crate) struct RemoteDisk {
    channel: Channel,
    memory: Mapping,
    description: Description,
    /// Parte del disco da usare.
    first: u64,
    sectors: u64,
}

impl RemoteDisk {
    /// Si collega al disco, inizialmente tutto intero.
    pub(crate) fn new(channel: Channel) -> Result<Self, DiskError> {
        let shared = SharedMemory::new(MEMORY).map_err(|_| DiskError)?;
        let memory = shared.map(true).map_err(|_| DiskError)?;
        let rights = Rights::READ | Rights::WRITE | Rights::TRANSFER;
        let copy = shared.0.duplicate(rights).map_err(|_| DiskError)?;
        let mut answer = [0; Description::LENGTH];
        expect_done(ask(&channel, Request::Attach, Some(copy), &mut answer)?.0)?;
        let (kind, length) = ask(&channel, Request::Describe, None, &mut answer)?;
        let description = Description::decode(&answer[..length])
            .filter(|description| kind == reply::DESCRIPTION && description.largest > 0)
            .ok_or(DiskError)?;
        Ok(Self {
            channel,
            memory,
            description,
            first: 0,
            sectors: description.sectors,
        })
    }

    /// Limita il disco a una sua parte, già controllata.
    pub(crate) fn select(&mut self, first: u64, sectors: u64) {
        self.first = first;
        self.sectors = sectors;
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
            // Oltre la partizione inizia quella di qualcun altro.
            if !part.is_multiple_of(SECTOR) || end > self.sectors {
                return Err(DiskError);
            }
            let transfer = Transfer {
                sector: self.first + sector,
                count,
                offset: 0,
            };
            action(transfer, start, part)?;
        }
        Ok(())
    }
}

fn expect_done(kind: u32) -> Result<(), DiskError> {
    if kind == reply::DONE {
        Ok(())
    } else {
        Err(DiskError)
    }
}

/// Restituisce tipo e lunghezza della risposta.
fn ask(
    channel: &Channel,
    request: Request,
    handle: Option<Handle>,
    answer: &mut [u8; Description::LENGTH],
) -> Result<(u32, usize), DiskError> {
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
        Ok((received.kind, received.length))
    } else {
        Err(DiskError)
    }
}

impl Disk for RemoteDisk {
    fn sectors(&self) -> u64 {
        self.sectors
    }

    fn is_read_only(&self) -> bool {
        self.description.read_only
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.split(sector, target.len(), |transfer, start, length| {
            self.request(Request::Read(transfer))?;
            self.memory.read(0, &mut target[start..start + length]);
            Ok(())
        })
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.split(sector, source.len(), |transfer, start, length| {
            self.memory.write(0, &source[start..start + length]);
            self.request(Request::Write(transfer))
        })
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.request(Request::Flush)
    }
}
