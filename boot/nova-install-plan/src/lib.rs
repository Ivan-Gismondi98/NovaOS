//! Piano di installazione: che cosa cambia in un disco, prima di cambiarlo.
//!
//! 1. [`inspect`] legge il disco, senza modificarlo.
//! 2. [`Plan::new`] decide le partizioni, e [`Plan::steps`] le elenca insieme a ciò che andrà perso.
//! 3. Solo dopo la conferma dell'utente, [`Plan::apply`] scrive la tabella. Se intanto il disco è cambiato
//!    non scrive nulla: l'utente ha confermato un'altra cosa.
//!
//! Le partizioni esistenti non si spostano e non si ridimensionano mai. Il contenuto di quelle nuove spetta
//! a chi installa.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;

use nova_boot_slots::{SECTORS as STATE_SECTORS, STATE_PARTITION, Slot, State, Version};
use nova_partition::{Guid, LINUX_DATA, MAX_PARTITIONS, Partition, SECTOR, Table, crc32};

/// Partizione da cui il firmware avvia il programma di scelta.
pub const EFI_SYSTEM: Guid = Guid::new(0xc12a_7328_f81f_11d2_ba4b_00a0_c93e_c93b);
/// Partizione con loader e kernel di una versione. Il firmware non la usa da solo.
pub const SYSTEM_BOOT: Guid = Guid::new(0x6b1f_3c52_9a0e_4d77_8f25_4e4f_5641_0002);

/// Settori di 1 MiB: ogni partizione inizia da un suo multiplo.
pub const ALIGNMENT: u64 = (1 << 20) / SECTOR as u64;
/// Settori all'inizio del disco, che contengono la tabella e spesso un vecchio programma di avvio.
const HEAD: u64 = ALIGNMENT;
/// Settori alla fine del disco, per la seconda copia della tabella.
const TAIL: u64 = (MAX_PARTITIONS / 4) as u64 + 1;
/// FAT32 richiede almeno 33 MiB.
const EFI_SECTORS: u64 = 100 * ALIGNMENT;

type Sector = [u8; SECTOR];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// Nessun dato nel primo MiB.
    Blank,
    Partitions(Box<Table>),
    /// Dati che non si riconoscono: una tabella di altro tipo o danneggiata, oppure un filesystem che
    /// occupa tutto il disco.
    Unknown,
}

/// Disco come si presentava alla lettura.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    pub sectors: u64,
    pub content: Content,
    /// Controllo del primo MiB, per riconoscere ogni modifica successiva.
    checksum: u32,
}

/// Legge un disco di `sectors` settori.
pub fn inspect<E>(
    sectors: u64,
    mut read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
) -> Result<Disk, E> {
    let mut checksum = 0;
    let mut is_blank = true;
    for position in 0..sectors.min(HEAD) {
        let mut sector = [0; SECTOR];
        read(position, &mut sector)?;
        checksum = crc32(checksum, &sector);
        is_blank &= sector == [0; SECTOR];
    }
    let content = match nova_partition::read(sectors, read) {
        Ok(table) => Content::Partitions(Box::new(table)),
        Err(nova_partition::Error::Disk(error)) => return Err(error),
        Err(nova_partition::Error::Missing) if is_blank => Content::Blank,
        Err(_) => Content::Unknown,
    };
    Ok(Disk {
        sectors,
        content,
        checksum,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Tutto il disco. **Ciò che contiene va perso.**
    WholeDisk,
    /// Solo lo spazio che nessuna partizione usa, per convivere con altri sistemi.
    FreeSpace,
}

/// Settori delle partizioni che dipendono dal sistema da installare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizes {
    /// Loader e kernel, per ogni versione.
    pub boot: u64,
    /// Servizi e programmi, per ogni versione.
    pub system: u64,
    /// Il minimo per i dati, che poi ricevono tutto lo spazio rimasto.
    pub data: u64,
}

impl Sizes {
    /// Per un sistema delle dimensioni indicate in byte. Gli aggiornamenti possono arrivare almeno al
    /// doppio.
    #[must_use]
    pub fn for_system(boot: u64, system: u64) -> Self {
        const MIB: u64 = 1 << 20;
        let sectors = |bytes: u64, minimum: u64| {
            bytes.saturating_mul(2).max(minimum).div_ceil(MIB) * ALIGNMENT
        };
        Self {
            boot: sectors(boot, 256 * MIB),
            system: sectors(system, 4096 * MIB),
            data: 8192 * ALIGNMENT,
        }
    }

    fn total(&self) -> u64 {
        let versions = self.boot.saturating_add(self.system).saturating_mul(2);
        let fixed = EFI_SECTORS + ALIGNMENT;
        fixed.saturating_add(versions).saturating_add(self.data)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Programma di scelta della versione.
    Efi,
    /// Versione attiva e tentativi.
    State,
    Boot(Slot),
    System(Slot),
    /// Utenti, applicazioni e impostazioni.
    Data,
}

const ROLES: [Role; 7] = [
    Role::Efi,
    Role::State,
    Role::Boot(Slot::A),
    Role::System(Slot::A),
    Role::Boot(Slot::B),
    Role::System(Slot::B),
    Role::Data,
];

impl Role {
    fn kind(self) -> Guid {
        match self {
            Self::Efi => EFI_SYSTEM,
            Self::State => STATE_PARTITION,
            Self::Boot(_) => SYSTEM_BOOT,
            Self::System(_) | Self::Data => LINUX_DATA,
        }
    }

    fn sectors(self, sizes: &Sizes) -> u64 {
        match self {
            Self::Efi => EFI_SECTORS,
            Self::State => const { STATE_SECTORS.next_multiple_of(ALIGNMENT) },
            Self::Boot(_) => sizes.boot,
            Self::System(_) => sizes.system,
            Self::Data => sizes.data,
        }
    }
}

/// Una riga del riepilogo da mostrare all'utente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// La partizione e ciò che contiene vanno persi. `number` conta da uno.
    Erase {
        number: usize,
        partition: Partition,
    },
    /// Va perso un contenuto che NOVA OS non sa riconoscere.
    EraseUnknown,
    /// La partizione non cambia.
    Keep {
        number: usize,
        partition: Partition,
    },
    Create {
        role: Role,
        partition: Partition,
    },
}

impl Step {
    /// Vero se dei dati vanno persi: serve una conferma a parte.
    #[must_use]
    pub fn is_destructive(&self) -> bool {
        matches!(self, Self::Erase { .. } | Self::EraseUnknown)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Settori necessari, tutti di seguito, e quelli che ci sono.
    Space { needed: u64, available: u64 },
    /// Il disco non ha partizioni leggibili accanto a cui installare, o la tabella è danneggiata.
    Table,
    /// La tabella non ha posto per altre partizioni.
    Partitions,
    /// Mancano identificatori diversi tra loro.
    Identifiers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    Disk(E),
    /// Il disco non è più quello mostrato all'utente. Non si è scritto nulla.
    Changed,
    /// Non si può scrivere questa tabella. Non si è scritto nulla.
    Table,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    disk: Disk,
    mode: Mode,
    id: Guid,
    partitions: [Partition; ROLES.len()],
}

impl Plan {
    /// Decide le partizioni. `identifier` fornisce identificatori casuali.
    pub fn new(
        disk: Disk,
        mode: Mode,
        sizes: &Sizes,
        mut identifier: impl FnMut() -> Guid,
    ) -> Result<Self, Refusal> {
        let (first, available) = match (mode, &disk.content) {
            (Mode::WholeDisk, _) => (HEAD, usable_end(disk.sectors).saturating_sub(HEAD)),
            (Mode::FreeSpace, Content::Partitions(table)) if !table.from_backup => {
                let present = table.partitions.iter().flatten().count();
                if present + ROLES.len() > MAX_PARTITIONS {
                    return Err(Refusal::Partitions);
                }
                largest_gap(disk.sectors, table)
            }
            (Mode::FreeSpace, _) => return Err(Refusal::Table),
        };
        // Tutte le partizioni restano allineate.
        let sizes = Sizes {
            boot: sizes.boot.next_multiple_of(ALIGNMENT),
            system: sizes.system.next_multiple_of(ALIGNMENT),
            data: sizes.data.next_multiple_of(ALIGNMENT),
        };
        let needed = sizes.total();
        let Some(rest) = available.checked_sub(needed) else {
            return Err(Refusal::Space { needed, available });
        };
        let mut next = first;
        let partitions = ROLES.map(|role| {
            let mut sectors = role.sectors(&sizes);
            if role == Role::Data {
                sectors += rest / ALIGNMENT * ALIGNMENT;
            }
            let partition = Partition {
                kind: role.kind(),
                id: identifier(),
                first: next,
                sectors,
            };
            next += sectors;
            partition
        });
        let plan = Self {
            id: identifier(),
            disk,
            mode,
            partitions,
        };
        if plan.has_repeated_identifiers() {
            return Err(Refusal::Identifiers);
        }
        Ok(plan)
    }

    fn has_repeated_identifiers(&self) -> bool {
        let new = self.partitions.iter().map(|partition| partition.id);
        let old = self.existing().map(|(_, partition)| partition.id);
        let all: Vec<_> = new.chain([self.id]).chain(old).collect();
        // Quelli già presenti possono ripetersi: il disco è di altri.
        (0..=ROLES.len())
            .any(|index| all[index] == Guid([0; 16]) || all[index + 1..].contains(&all[index]))
    }

    /// Partizioni del disco, con il loro numero.
    fn existing(&self) -> impl Iterator<Item = (usize, Partition)> {
        let table = match &self.disk.content {
            Content::Partitions(table) => table.partitions.as_slice(),
            _ => &[],
        };
        let numbered = (1..).zip(table);
        numbered.filter_map(|(number, partition)| Some((number, (*partition)?)))
    }

    /// Tutto ciò che accadrà, prima ciò che si perde.
    #[must_use]
    pub fn steps(&self) -> Vec<Step> {
        let mut steps: Vec<_> = self
            .existing()
            .map(|(number, partition)| match self.mode {
                Mode::WholeDisk => Step::Erase { number, partition },
                Mode::FreeSpace => Step::Keep { number, partition },
            })
            .collect();
        if self.disk.content == Content::Unknown {
            steps.push(Step::EraseUnknown);
        }
        steps.extend(
            self.partitions()
                .map(|(role, partition)| Step::Create { role, partition }),
        );
        steps
    }

    pub fn partitions(&self) -> impl Iterator<Item = (Role, Partition)> {
        ROLES.into_iter().zip(self.partitions)
    }

    /// Stato iniziale, con la versione installata nel primo posto.
    #[must_use]
    pub fn state(&self, version: Version) -> State {
        let [_, _, boot_a, system_a, boot_b, system_b, data] =
            self.partitions.map(|partition| partition.id);
        State::new([(boot_a, system_a), (boot_b, system_b)], version, data)
    }

    /// Scrive la tabella. **Da chiamare solo dopo la conferma dell'utente.**
    pub fn apply<E>(
        &self,
        mut read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
        write: impl FnMut(u64, &Sector) -> Result<(), E>,
    ) -> Result<(), Error<E>> {
        if inspect(self.disk.sectors, &mut read).map_err(Error::Disk)? != self.disk {
            return Err(Error::Changed);
        }
        let sectors = self.disk.sectors;
        let result = match (self.mode, &self.disk.content) {
            (Mode::FreeSpace, Content::Partitions(table)) => {
                nova_partition::add(sectors, table, &self.partitions, read, write)
            }
            _ => nova_partition::create(sectors, self.id, &self.partitions, write),
        };
        result.map_err(|error| match error {
            nova_partition::Error::Disk(error) => Error::Disk(error),
            nova_partition::Error::Changed => Error::Changed,
            _ => Error::Table,
        })
    }
}

/// Fine dello spazio utilizzabile, allineata.
fn usable_end(sectors: u64) -> u64 {
    sectors.saturating_sub(TAIL) / ALIGNMENT * ALIGNMENT
}

/// Inizio e lunghezza dello spazio libero più grande, allineati.
fn largest_gap(sectors: u64, table: &Table) -> (u64, u64) {
    let mut used: Vec<_> = table
        .partitions
        .iter()
        .flatten()
        .map(|partition| (partition.first, partition.first + partition.sectors))
        .collect();
    used.sort_unstable();
    let end = usable_end(sectors);
    used.push((end, end));
    let mut largest = (HEAD, 0);
    let mut next = HEAD;
    for (start, end) in used {
        let start = start / ALIGNMENT * ALIGNMENT;
        let length = start.saturating_sub(next);
        if length > largest.1 {
            largest = (next, length);
        }
        next = next.max(end.next_multiple_of(ALIGNMENT));
    }
    largest
}

#[cfg(test)]
mod tests;
