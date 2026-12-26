//! Protocollo tra i dischi e chi li usa, uguale per ogni driver.
//!
//! Un disco è una sequenza di settori di [`SECTOR`] byte. Il client consegna al driver una memoria
//! condivisa con [`Request::Attach`], poi indica quali settori leggere o scrivere e in quale punto
//! della memoria. I dati passano direttamente tra il disco e la memoria.

#![no_std]
#![forbid(unsafe_code)]

/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x424b_0002;
pub const SECTOR: usize = 512;
/// Spazio per ogni richiesta e ogni risposta.
pub const MAX_LENGTH: usize = 16;

/// Tipi delle risposte.
pub mod reply {
    /// Dati: [`super::Description`].
    pub const DESCRIPTION: u32 = 1;
    /// La richiesta è riuscita. Una scrittura può trovarsi ancora nella memoria del disco.
    pub const DONE: u32 = 2;
    /// Richiesta non valida: settori inesistenti, disco in sola lettura, memoria assente, fuori dai
    /// limiti o senza i diritti necessari, formato errato.
    pub const REFUSED: u32 = 3;
    /// Il disco non è riuscito a eseguire la richiesta. Il contenuto della destinazione è incerto:
    /// la memoria dopo una lettura, i settori dopo una scrittura.
    pub const FAILED: u32 = 4;
}

const DESCRIBE: u32 = 1;
const ATTACH: u32 = 2;
const READ: u32 = 3;
const WRITE: u32 = 4;
const FLUSH: u32 = 5;

/// Settori consecutivi e posizione dei loro dati nella memoria condivisa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub sector: u64,
    /// Numero di settori, da 1 a [`Description::largest`].
    pub count: u32,
    /// Primo byte nella memoria, multiplo di [`SECTOR`].
    pub offset: u32,
}

impl Transfer {
    /// Numero di byte, che può superare la memoria: va controllato con [`Self::fits`].
    #[must_use]
    pub fn length(&self) -> u64 {
        u64::from(self.count) * SECTOR as u64
    }

    /// Vero se il disco ha tutti i settori e una memoria di `memory` byte li contiene.
    #[must_use]
    pub fn fits(&self, disk: &Description, memory: u64) -> bool {
        let end = self.sector.checked_add(self.count.into());
        (1..=disk.largest).contains(&self.count)
            && end.is_some_and(|end| end <= disk.sectors)
            && self.offset.is_multiple_of(SECTOR as u32)
            && u64::from(self.offset) + self.length() <= memory
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Describe,
    /// Consegna la memoria per le richieste successive, con l'handle nel messaggio. Sostituisce
    /// quella precedente. Per le letture l'handle deve consentire anche la scrittura in memoria.
    Attach,
    Read(Transfer),
    /// Può restare nella memoria del disco fino a [`Request::Flush`].
    Write(Transfer),
    /// Rende permanenti le scritture già concluse.
    Flush,
}

impl Request {
    /// Interpreta tipo e dati di un messaggio. `None` se il formato è errato.
    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let transfer = || {
            let (sector, rest) = data.split_first_chunk()?;
            let (count, offset) = rest.split_first_chunk()?;
            Some(Transfer {
                sector: u64::from_le_bytes(*sector),
                count: u32::from_le_bytes(*count),
                offset: u32::from_le_bytes(offset.try_into().ok()?),
            })
        };
        match kind {
            DESCRIBE if data.is_empty() => Some(Self::Describe),
            ATTACH if data.is_empty() => Some(Self::Attach),
            FLUSH if data.is_empty() => Some(Self::Flush),
            READ => transfer().map(Self::Read),
            WRITE => transfer().map(Self::Write),
            _ => None,
        }
    }

    /// Scrive i dati del messaggio. Restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let (kind, transfer) = match self {
            Self::Describe => return (DESCRIBE, 0),
            Self::Attach => return (ATTACH, 0),
            Self::Flush => return (FLUSH, 0),
            Self::Read(transfer) => (READ, transfer),
            Self::Write(transfer) => (WRITE, transfer),
        };
        buffer[..8].copy_from_slice(&transfer.sector.to_le_bytes());
        buffer[8..12].copy_from_slice(&transfer.count.to_le_bytes());
        buffer[12..].copy_from_slice(&transfer.offset.to_le_bytes());
        (kind, MAX_LENGTH)
    }
}

/// Caratteristiche di un disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Description {
    pub sectors: u64,
    /// Numero massimo di settori per richiesta.
    pub largest: u32,
    pub read_only: bool,
}

impl Description {
    pub const LENGTH: usize = 13;

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (sectors, rest) = data.split_first_chunk()?;
        let (largest, rest) = rest.split_first_chunk()?;
        let read_only = match rest {
            [0] => false,
            [1] => true,
            _ => return None,
        };
        Some(Self {
            sectors: u64::from_le_bytes(*sectors),
            largest: u32::from_le_bytes(*largest),
            read_only,
        })
    }

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..8].copy_from_slice(&self.sectors.to_le_bytes());
        data[8..12].copy_from_slice(&self.largest.to_le_bytes());
        data[12] = self.read_only.into();
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISK: Description = Description {
        sectors: 16384,
        largest: 128,
        read_only: true,
    };

    #[test]
    fn requests_survive_the_conversion() {
        let transfer = Transfer {
            sector: 0x0102_0304_0506_0708,
            count: 0x090a_0b0c,
            offset: 0x0d0e_0f10,
        };
        for request in [
            Request::Describe,
            Request::Attach,
            Request::Flush,
            Request::Read(transfer),
            Request::Write(transfer),
        ] {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = request.encode(&mut buffer);
            assert_eq!(Request::decode(kind, &buffer[..length]), Some(request));
        }
    }

    #[test]
    fn wrong_requests_are_refused() {
        let data = [0; MAX_LENGTH + 1];
        for (kind, length) in [
            (0, 0),
            (6, 0),
            (DESCRIBE, 1),
            (ATTACH, 16),
            (FLUSH, 8),
            (READ, 0),
            (READ, 8),
            (READ, 12),
            (READ, 15),
            (WRITE, 15),
            (WRITE, 17),
        ] {
            assert_eq!(Request::decode(kind, &data[..length]), None);
        }
    }

    #[test]
    fn transfers_stay_inside_disk_and_memory() {
        const MEMORY: u64 = 65536;
        let fits = |sector, count, offset| {
            let transfer = Transfer {
                sector,
                count,
                offset,
            };
            transfer.fits(&DISK, MEMORY)
        };
        for (sector, count, offset) in
            [(0, 1, 0), (16256, 128, 0), (16383, 1, 65024), (5, 127, 512)]
        {
            assert!(fits(sector, count, offset));
        }
        for (sector, count, offset) in [
            (0, 0, 0),
            (0, 129, 0),
            (0, u32::MAX, 0),
            (16384, 1, 0),
            (16257, 128, 0),
            (u64::MAX, 1, 0),
            (0, 1, 1),
            (0, 1, 65536),
            (0, 128, 512),
            (0, 1, u32::MAX - 511),
        ] {
            assert!(!fits(sector, count, offset), "{sector} {count} {offset}");
        }
        // Senza memoria non si trasferisce nulla.
        let transfer = Transfer {
            sector: 0,
            count: 1,
            offset: 0,
        };
        assert!(!transfer.fits(&DISK, 0));
    }

    #[test]
    fn descriptions_are_checked() {
        let mut data = DISK.encode();
        assert_eq!(Description::decode(&data), Some(DISK));
        assert_eq!(Description::decode(&data[..12]), None);
        data[12] = 2;
        assert_eq!(Description::decode(&data), None);
        assert_eq!(Description::decode(&[0; 14]), None);
    }
}
