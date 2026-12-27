//! Protocollo tra i dischi e chi li usa, uguale per ogni driver.
//!
//! Un disco è una sequenza di settori di [`SECTOR`] byte. Il client consegna al driver una memoria
//! condivisa con [`Request::Attach`], poi indica quali settori leggere o scrivere e in quale punto
//! della memoria. I dati passano direttamente tra il disco e la memoria.
//!
//! Un canale può valere per una sola parte del disco: [`Request::Share`] ne crea uno, e chi lo riceve
//! vede quella parte come se fosse un disco intero.

#![no_std]
#![forbid(unsafe_code)]

/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x424b_0004;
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
    /// Handle: un canale verso la parte richiesta.
    pub const SHARED: u32 = 5;
}

/// Protocollo con cui un driver consegna i propri dischi, quando possono essere più di uno o si possono collegare e
/// togliere.
///
/// Un canale verso un disco si chiude quando il disco viene tolto. Se lo si ricollega è un altro disco.
pub mod removable {
    /// I 16 bit bassi sono la versione.
    pub const PROTOCOL: u32 = 0x4252_0001;
    /// Chiede di sapere quando c'è un disco nuovo. Risposta: [`WATCHING`], oppure [`BUSY`].
    pub const WATCH: u32 = 1;
    /// Chiede un disco che nessuno sta usando. Risposta: [`DISK`] oppure [`NONE`].
    pub const TAKE: u32 = 2;

    /// Handle: un evento, segnalato per ogni disco nuovo e subito se ce ne sono già.
    pub const WATCHING: u32 = 1;
    /// Handle: un canale verso il disco, con [`super::PROTOCOL`].
    pub const DISK: u32 = 2;
    pub const NONE: u32 = 3;
    /// Un altro client riceve già gli avvisi.
    pub const BUSY: u32 = 4;
    pub const REFUSED: u32 = 5;
}

const DESCRIBE: u32 = 1;
const ATTACH: u32 = 2;
const READ: u32 = 3;
const WRITE: u32 = 4;
const FLUSH: u32 = 5;
const SHARE: u32 = 6;
const PROTECT: u32 = 7;

/// Settori consecutivi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub first: u64,
    pub sectors: u64,
}

impl Part {
    /// Posizione, sul disco intero, di una parte di questa. `None` se è vuota o ne esce.
    #[must_use]
    pub fn part(&self, inner: Self) -> Option<Self> {
        let end = inner.first.checked_add(inner.sectors)?;
        let first = self.first.checked_add(inner.first)?;
        (inner.sectors > 0 && end <= self.sectors).then_some(Self { first, ..inner })
    }
}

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
            && disk.is_aligned(self.sector)
            && disk.is_aligned(self.count.into())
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
    /// Chiede un canale limitato a questa parte, da cui non si raggiunge il resto. Le posizioni
    /// partono dalla parte di chi lo chiede.
    Share(Part),
    /// Da ora questo canale, e quelli che se ne ottengono, consentono solo di leggere. Non si torna
    /// indietro.
    Protect,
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
            PROTECT if data.is_empty() => Some(Self::Protect),
            READ => transfer().map(Self::Read),
            WRITE => transfer().map(Self::Write),
            SHARE => {
                let (first, sectors) = data.split_first_chunk()?;
                Some(Self::Share(Part {
                    first: u64::from_le_bytes(*first),
                    sectors: u64::from_le_bytes(sectors.try_into().ok()?),
                }))
            }
            _ => None,
        }
    }

    /// Scrive i dati del messaggio. Restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let (kind, transfer) = match self {
            Self::Describe => return (DESCRIBE, 0),
            Self::Attach => return (ATTACH, 0),
            Self::Flush => return (FLUSH, 0),
            Self::Protect => return (PROTECT, 0),
            Self::Share(part) => {
                buffer[..8].copy_from_slice(&part.first.to_le_bytes());
                buffer[8..].copy_from_slice(&part.sectors.to_le_bytes());
                return (SHARE, MAX_LENGTH);
            }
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
    /// Settori che il disco legge e scrive insieme, una potenza di due non superiore a [`MAX_BLOCK`]: posizioni e
    /// lunghezze di ogni richiesta ne sono multipli. Di solito è 1, ed è 8 con settori da 4096 byte.
    pub block: u32,
}

/// Limite di [`Description::block`].
pub const MAX_BLOCK: u32 = 8;

impl Description {
    pub const LENGTH: usize = 14;

    #[must_use]
    pub fn is_aligned(&self, sectors: u64) -> bool {
        sectors.is_multiple_of(self.block.into())
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (sectors, rest) = data.split_first_chunk()?;
        let (largest, rest) = rest.split_first_chunk()?;
        let (read_only, block) = match rest {
            [read_only @ 0..=1, block] => (*read_only == 1, u32::from(*block)),
            _ => return None,
        };
        if !block.is_power_of_two() || block > MAX_BLOCK {
            return None;
        }
        Some(Self {
            sectors: u64::from_le_bytes(*sectors),
            largest: u32::from_le_bytes(*largest),
            read_only,
            block,
        })
    }

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..8].copy_from_slice(&self.sectors.to_le_bytes());
        data[8..12].copy_from_slice(&self.largest.to_le_bytes());
        data[12] = self.read_only.into();
        data[13] = self.block as u8;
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
        block: 1,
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
            Request::Protect,
            Request::Read(transfer),
            Request::Write(transfer),
            Request::Share(Part {
                first: 0x0102_0304_0506_0708,
                sectors: 0x090a_0b0c_0d0e_0f10,
            }),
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
            (8, 0),
            (PROTECT, 1),
            (SHARE, 0),
            (SHARE, 15),
            (SHARE, 17),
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
        // Con settori grandi si trasferiscono solo quelli interi.
        let large = Description { block: 8, ..DISK };
        for (sector, count, is_whole) in [(8, 16, true), (0, 9, false), (4, 8, false)] {
            let transfer = Transfer {
                sector,
                count,
                offset: 512,
            };
            assert_eq!(transfer.fits(&large, MEMORY), is_whole);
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
    fn parts_stay_inside_the_outer_one() {
        let part = |first, sectors| Part { first, sectors };
        let outer = part(100, 50);
        assert_eq!(outer.part(part(0, 50)), Some(outer));
        assert_eq!(outer.part(part(49, 1)), Some(part(149, 1)));
        for inner in [
            part(0, 0),
            part(0, 51),
            part(50, 1),
            part(49, 2),
            part(u64::MAX, 1),
            part(1, u64::MAX),
        ] {
            assert_eq!(outer.part(inner), None);
        }
        assert_eq!(part(u64::MAX, 5).part(part(1, 1)), None);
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
