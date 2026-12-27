//! Le due versioni del sistema installate su un disco, e quale avviare.
//!
//! Una partizione conserva due copie dello stato, scritte a turno: un'interruzione può rovinare solo quella
//! più vecchia. Lo legge e aggiorna `boot/nova-boot-selector` prima di avviare il sistema, poi
//! `services/nova-system`.

#![no_std]
#![forbid(unsafe_code)]

use nova_partition::{Guid, SECTOR, crc32};

/// Tipo della partizione che contiene lo stato.
pub const STATE_PARTITION: Guid = Guid::new(0x6b1f_3c52_9a0e_4d77_8f25_4e4f_5641_0001);
/// Settori in cui stanno le due copie. Sono lontani perché un disco può scrivere 4 KiB alla volta.
pub const COPIES: [u64; 2] = [0, 8];
/// Settori che la partizione deve avere almeno.
pub const SECTORS: u64 = 16;
/// Volte in cui una versione nuova può non completare l'avvio.
pub const ATTEMPTS: u8 = 2;

const MAGIC: &[u8; 8] = b"NOVASLT\x01";
const CHECKSUM: usize = SECTOR - 4;

pub type Sector = [u8; SECTOR];

/// Posto per una versione del sistema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    A,
    B,
}

impl Slot {
    pub const ALL: [Self; 2] = [Self::A, Self::B];

    #[must_use]
    pub fn other(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Contenuto assente o incompleto.
    Empty,
    /// Da provare: restano questi tentativi.
    Trial(u8),
    /// Ha completato un avvio.
    Confirmed,
    /// Non ha completato l'avvio.
    Failed,
}

/// Versione del sistema: maggiore, minore e correzione.
pub type Version = [u32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct System {
    /// Partizione con loader e kernel.
    pub boot: Guid,
    /// Partizione con servizi e programmi del sistema.
    pub volume: Guid,
    pub version: Version,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    Disk(E),
    /// Nessuna delle due copie è valida.
    Damaged,
}

/// L'operazione non è possibile nello stato attuale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAllowed;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// Cresce a ogni scrittura.
    sequence: u64,
    /// Versione da avviare quando nessuna è in prova. È sempre confermata.
    active: Slot,
    /// Versione dell'ultimo avvio.
    running: Slot,
    systems: [System; 2],
    /// Partizione con utenti, applicazioni e registri, che nessun aggiornamento modifica.
    pub data: Guid,
}

impl State {
    /// Stato di un disco appena installato, con una sola versione.
    #[must_use]
    pub fn new(partitions: [(Guid, Guid); 2], version: Version, data: Guid) -> Self {
        let mut systems = partitions.map(|(boot, volume)| System {
            boot,
            volume,
            version: [0; 3],
            status: Status::Empty,
        });
        systems[0].version = version;
        systems[0].status = Status::Confirmed;
        Self {
            sequence: 1,
            active: Slot::A,
            running: Slot::A,
            systems,
            data,
        }
    }

    #[must_use]
    pub fn active(&self) -> Slot {
        self.active
    }

    #[must_use]
    pub fn system(&self, slot: Slot) -> &System {
        &self.systems[slot as usize]
    }

    /// Posto avviato da questa partizione.
    #[must_use]
    pub fn find(&self, boot: Guid) -> Option<Slot> {
        Slot::ALL
            .into_iter()
            .find(|slot| self.system(*slot).boot == boot)
    }

    /// Sceglie che cosa avviare. Lo stato va scritto prima di avviarlo, se è cambiato: così un tentativo
    /// interrotto in qualunque modo è già contato.
    #[must_use]
    pub fn choose(&mut self) -> Slot {
        self.running = self.count_attempt();
        self.running
    }

    fn count_attempt(&mut self) -> Slot {
        let other = self.active.other();
        let system = &mut self.systems[other as usize];
        match system.status {
            Status::Trial(0) => system.status = Status::Failed,
            Status::Trial(left) => {
                system.status = Status::Trial(left - 1);
                return other;
            }
            Status::Empty | Status::Confirmed | Status::Failed => {}
        }
        self.active
    }

    /// Vero se questa versione non ha ancora completato un avvio.
    #[must_use]
    pub fn is_trial(&self, slot: Slot) -> bool {
        matches!(self.system(slot).status, Status::Trial(_))
    }

    /// Numero che distingue l'ultimo fallimento di una versione in prova, finché il suo posto non viene
    /// liberato. Resta uguale a ogni avvio, così chi lo segnala può ricordare di averlo già fatto.
    #[must_use]
    pub fn failure(&self) -> Option<u64> {
        let other = self.system(self.active.other());
        (other.status == Status::Failed).then_some(self.sequence)
    }

    /// La versione in prova ha completato l'avvio: da ora è quella da usare.
    pub fn confirm(&mut self, slot: Slot) -> Result<(), NotAllowed> {
        if !self.is_trial(slot) {
            return Err(NotAllowed);
        }
        self.systems[slot as usize].status = Status::Confirmed;
        self.active = slot;
        Ok(())
    }

    /// Rinuncia alla versione in prova senza usare i tentativi rimasti.
    pub fn reject(&mut self, slot: Slot) -> Result<(), NotAllowed> {
        if !self.is_trial(slot) {
            return Err(NotAllowed);
        }
        self.systems[slot as usize].status = Status::Failed;
        Ok(())
    }

    /// Il computer è partito da un altro supporto: nessuna delle due versioni è in esecuzione.
    pub fn stop(&mut self) {
        self.running = self.active;
    }

    /// Passa all'altra versione, se in passato ha completato un avvio, e la restituisce.
    pub fn switch(&mut self) -> Result<Slot, NotAllowed> {
        let other = self.active.other();
        if self.system(other).status != Status::Confirmed {
            return Err(NotAllowed);
        }
        self.active = other;
        Ok(other)
    }

    /// Libera il posto che non si usa e lo restituisce. Lo stato va scritto prima di modificarne le
    /// partizioni. Non si può fare mentre è in esecuzione una versione in prova: quella attiva serve ancora.
    pub fn begin_update(&mut self) -> Result<Slot, NotAllowed> {
        if self.running != self.active {
            return Err(NotAllowed);
        }
        let target = self.active.other();
        self.systems[target as usize].status = Status::Empty;
        Ok(target)
    }

    /// La nuova versione è completa: il prossimo avvio la proverà.
    pub fn finish_update(&mut self, version: Version) -> Result<(), NotAllowed> {
        let target = self.active.other() as usize;
        if self.systems[target].status != Status::Empty {
            return Err(NotAllowed);
        }
        self.systems[target].version = version;
        self.systems[target].status = Status::Trial(ATTEMPTS);
        Ok(())
    }

    /// Legge la copia valida più recente.
    pub fn read<E>(
        mut read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
    ) -> Result<Self, Error<E>> {
        let mut best: Option<Self> = None;
        let mut failure = Error::Damaged;
        for position in COPIES {
            let mut sector = [0; SECTOR];
            if let Err(error) = read(position, &mut sector) {
                failure = Error::Disk(error);
                continue;
            }
            if let Some(state) = Self::decode(&sector)
                && best.is_none_or(|best| best.sequence < state.sequence)
            {
                best = Some(state);
            }
        }
        best.ok_or(failure)
    }

    /// Settore da scrivere e sua posizione, che è quella della copia più vecchia. La scrittura va resa
    /// permanente prima di proseguire.
    #[must_use]
    pub fn next_copy(&mut self) -> (u64, Sector) {
        self.sequence += 1;
        (COPIES[(self.sequence % 2) as usize], self.encode())
    }

    fn encode(&self) -> Sector {
        let mut sector = [0; SECTOR];
        let mut writer = Writer(&mut sector, 0);
        writer.put(*MAGIC);
        writer.put(self.sequence.to_le_bytes());
        writer.put([self.active as u8, self.running as u8]);
        writer.put(self.data.0);
        for system in &self.systems {
            writer.put(system.boot.0);
            writer.put(system.volume.0);
            for number in system.version {
                writer.put(number.to_le_bytes());
            }
            writer.put(match system.status {
                Status::Empty => [0, 0],
                Status::Trial(left) => [1, left],
                Status::Confirmed => [2, 0],
                Status::Failed => [3, 0],
            });
        }
        let checksum = crc32(0, &sector[..CHECKSUM]);
        sector[CHECKSUM..].copy_from_slice(&checksum.to_le_bytes());
        sector
    }

    fn decode(sector: &Sector) -> Option<Self> {
        let (content, checksum) = sector.split_last_chunk()?;
        if crc32(0, content) != u32::from_le_bytes(*checksum) {
            return None;
        }
        let mut reader = Reader(content);
        if reader.take()? != *MAGIC {
            return None;
        }
        // Nessun computer arriva a tanto, e dopo l'ultimo numero non ce ne sarebbe uno più recente.
        let sequence = u64::from_le_bytes(reader.take()?);
        if sequence > u64::MAX / 2 {
            return None;
        }
        let slot = |number| match number {
            0 => Some(Slot::A),
            1 => Some(Slot::B),
            _ => None,
        };
        let [active, running] = reader.take()?;
        let (active, running) = (slot(active)?, slot(running)?);
        let data = Guid(reader.take()?);
        let mut system = || {
            Some(System {
                boot: Guid(reader.take()?),
                volume: Guid(reader.take()?),
                version: [
                    u32::from_le_bytes(reader.take()?),
                    u32::from_le_bytes(reader.take()?),
                    u32::from_le_bytes(reader.take()?),
                ],
                status: match reader.take()? {
                    [0, 0] => Status::Empty,
                    [1, left @ 0..=ATTEMPTS] => Status::Trial(left),
                    [2, 0] => Status::Confirmed,
                    [3, 0] => Status::Failed,
                    _ => return None,
                },
            })
        };
        let state = Self {
            sequence,
            active,
            running,
            systems: [system()?, system()?],
            data,
        };
        (state.system(active).status == Status::Confirmed).then_some(state)
    }
}

struct Writer<'a>(&'a mut Sector, usize);

impl Writer<'_> {
    fn put<const N: usize>(&mut self, bytes: [u8; N]) {
        self.0[self.1..self.1 + N].copy_from_slice(&bytes);
        self.1 += N;
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*bytes)
    }
}

#[cfg(test)]
mod tests;
