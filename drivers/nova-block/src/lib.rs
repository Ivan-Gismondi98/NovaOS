//! Protocollo tra i dischi e chi li usa, uguale per ogni driver.
//!
//! Un disco è una sequenza di settori di [`SECTOR`] byte. Ogni messaggio ne trasporta uno: basta a
//! provare i driver, mentre i trasferimenti veloci richiederanno memoria condivisa.

#![no_std]
#![forbid(unsafe_code)]

/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x424b_0001;
pub const SECTOR: usize = 512;
/// Spazio per ogni richiesta e ogni risposta.
pub const MAX_LENGTH: usize = 8 + SECTOR;

/// Tipi delle risposte.
pub mod reply {
    /// Dati: [`super::Description`].
    pub const DESCRIPTION: u32 = 1;
    /// Dati: il settore chiesto.
    pub const DATA: u32 = 2;
    /// Scrittura accettata o svuotamento concluso.
    pub const DONE: u32 = 3;
    /// Richiesta non valida: settore inesistente, disco in sola lettura o formato errato.
    pub const REFUSED: u32 = 4;
    /// Il disco non è riuscito a eseguire la richiesta. Dopo una scrittura il contenuto del settore
    /// è incerto.
    pub const FAILED: u32 = 5;
}

const DESCRIBE: u32 = 1;
const READ: u32 = 2;
const WRITE: u32 = 3;
const FLUSH: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    Describe,
    Read {
        sector: u64,
    },
    /// Può restare nella memoria del disco fino a [`Request::Flush`].
    Write {
        sector: u64,
        data: &'a [u8; SECTOR],
    },
    /// Rende permanenti le scritture già concluse.
    Flush,
}

impl<'a> Request<'a> {
    /// Interpreta tipo e dati di un messaggio. `None` se il formato è errato.
    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        match (kind, data.split_first_chunk::<8>()) {
            (DESCRIBE, None) if data.is_empty() => Some(Self::Describe),
            (FLUSH, None) if data.is_empty() => Some(Self::Flush),
            (READ, Some((sector, []))) => Some(Self::Read {
                sector: u64::from_le_bytes(*sector),
            }),
            (WRITE, Some((sector, data))) => Some(Self::Write {
                sector: u64::from_le_bytes(*sector),
                data: data.try_into().ok()?,
            }),
            _ => None,
        }
    }

    /// Scrive i dati del messaggio. Restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        match self {
            Self::Describe => (DESCRIBE, 0),
            Self::Flush => (FLUSH, 0),
            Self::Read { sector } => {
                buffer[..8].copy_from_slice(&sector.to_le_bytes());
                (READ, 8)
            }
            Self::Write { sector, data } => {
                buffer[..8].copy_from_slice(&sector.to_le_bytes());
                buffer[8..].copy_from_slice(*data);
                (WRITE, MAX_LENGTH)
            }
        }
    }
}

/// Caratteristiche di un disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Description {
    pub sectors: u64,
    pub read_only: bool,
}

impl Description {
    pub const LENGTH: usize = 9;

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (sectors, rest) = data.split_first_chunk::<8>()?;
        let read_only = match rest {
            [0] => false,
            [1] => true,
            _ => return None,
        };
        Some(Self {
            sectors: u64::from_le_bytes(*sectors),
            read_only,
        })
    }

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..8].copy_from_slice(&self.sectors.to_le_bytes());
        data[8] = self.read_only.into();
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_survive_the_conversion() {
        let data = core::array::from_fn(|index| index as u8);
        for request in [
            Request::Describe,
            Request::Flush,
            Request::Read { sector: u64::MAX },
            Request::Write {
                sector: 0x0102_0304_0506_0708,
                data: &data,
            },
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
            (5, 0),
            (DESCRIBE, 1),
            (DESCRIBE, 8),
            (FLUSH, 8),
            (READ, 0),
            (READ, 7),
            (READ, 9),
            (WRITE, 8),
            (WRITE, MAX_LENGTH - 1),
            (WRITE, MAX_LENGTH + 1),
        ] {
            assert_eq!(Request::decode(kind, &data[..length]), None);
        }
    }

    #[test]
    fn descriptions_are_checked() {
        let description = Description {
            sectors: 16384,
            read_only: true,
        };
        let mut data = description.encode();
        assert_eq!(Description::decode(&data), Some(description));
        assert_eq!(Description::decode(&data[..8]), None);
        data[8] = 2;
        assert_eq!(Description::decode(&data), None);
        assert_eq!(Description::decode(&[0; 10]), None);
    }
}
