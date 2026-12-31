//! Diagnosi e riparazione di un disco con NOVA OS che non si avvia.
//!
//! Si usa da un altro ambiente, quando il sistema sul disco non è in esecuzione. [`inspect`] legge
//! soltanto. Ogni riparazione va confermata dall'utente e si rifiuta se intanto il disco è cambiato.
//! **Tra i dati dell'utente scrivono solo [`repair_data`], che non elimina nulla, ed [`eliminate_data`], che richiede una
//! conferma per ogni file.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod copy;
mod data;

use alloc::boxed::Box;
use alloc::vec;
use core::cell::RefCell;

pub use copy::{Destination, HOMES, Saved, destinations, save_documents};
pub use data::unlock;
use nova_boot_slots::{COPIES, STATE_PARTITION, Sector, Slot, State, Status, Version};
use nova_encrypted_volume::VolumeKey;
pub use nova_ext4_check::{
    CONTENT, Confirmed, Damage, Effect, Error as DataError, Fate, Item, Loss, Losses, NAMELESS,
    Operation, Outcome, Overlay, Path, Problem, REPORT, Report as DataReport, Rescued,
};
use nova_filesystem::{Disk, DiskError, Ext4FileSystem, Now};
use nova_install_plan::{EFI_SYSTEM, SYSTEM_BOOT};
use nova_installer::{Area, Source, old_start, write_checked, write_system};
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR, Table};
use nova_system_image::{BLOCK, Image};
use nova_vfs::{FileSystem, Node};

const SECTORS_PER_BLOCK: u64 = (BLOCK / SECTOR) as u64;

/// Quante ne crea un'installazione.
const PARTITIONS: usize = 7;

/// Partizioni di un'installazione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub efi: Partition,
    pub state: Partition,
    /// Avvio e programmi di ogni versione.
    pub systems: [[Partition; 2]; 2],
    pub data: Partition,
}

/// Situazione di un disco.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    table: Box<Table>,
    pub parts: Parts,
    /// Quale versione si avvia. `None` se entrambe le copie sono danneggiate: allora non si avvia nulla.
    pub state: Option<State>,
    /// I dati si possono leggere.
    pub has_data: bool,
    /// I dati sono cifrati. Finché [`unlock`] non li apre non si possono né controllare né riparare.
    pub is_encrypted: bool,
    /// Presente dopo [`unlock`].
    key: Option<VolumeKey>,
}

impl Report {
    /// La prima copia della tabella delle partizioni è danneggiata: il firmware potrebbe non trovare il
    /// sistema.
    #[must_use]
    pub fn is_table_damaged(&self) -> bool {
        self.table.from_backup
    }

    /// I dati sono cifrati, e nessuno li ha ancora aperti.
    #[must_use]
    pub fn is_locked(&self) -> bool {
        self.is_encrypted && self.key.is_none()
    }

    /// Versione a cui si può tornare senza reinstallare.
    #[must_use]
    pub fn previous(&self) -> Option<Version> {
        let state = self.state.as_ref()?;
        let system = state.system(state.active().other());
        (system.status == Status::Confirmed).then_some(system.version)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Sul disco non c'è un'installazione riconoscibile.
    Missing,
    /// Il disco non è più quello esaminato. Non è cambiato.
    Changed,
    /// La riparazione non serve o non è possibile in questa situazione. Il disco non è cambiato.
    NotAllowed,
    /// I documenti sono cifrati, e nessuno li ha aperti. Il disco non è cambiato.
    Encrypted,
    /// La frase non apre i documenti.
    WrongSecret,
    /// Provare la frase richiede più memoria di quella libera.
    Memory,
    Disk,
    /// La nuova copia del sistema non si può installare.
    Install(nova_installer::Error),
    /// Il filesystem dei dati non si può controllare.
    Data(nova_ext4_check::Error),
}

impl From<DiskError> for Error {
    fn from(_: DiskError) -> Self {
        Self::Disk
    }
}

impl From<nova_installer::Error> for Error {
    fn from(error: nova_installer::Error) -> Self {
        match error {
            nova_installer::Error::Disk => Self::Disk,
            error => Self::Install(error),
        }
    }
}

impl From<nova_ext4_check::Error> for Error {
    fn from(error: nova_ext4_check::Error) -> Self {
        match error {
            nova_ext4_check::Error::Disk => Self::Disk,
            error => Self::Data(error),
        }
    }
}

impl From<nova_boot_slots::NotAllowed> for Error {
    fn from(_: nova_boot_slots::NotAllowed) -> Self {
        Self::NotAllowed
    }
}

impl From<nova_partition::Error<DiskError>> for Error {
    fn from(error: nova_partition::Error<DiskError>) -> Self {
        use nova_partition::Error as Table;
        match error {
            Table::Disk(_) => Self::Disk,
            Table::Changed => Self::Changed,
            Table::Missing | Table::Damaged => Self::Missing,
            Table::Unsupported | Table::Layout => Self::NotAllowed,
        }
    }
}

/// Esamina un disco, senza modificarlo.
pub fn inspect<D: Disk>(disk: &mut D) -> Result<Report, Error> {
    let sectors = disk.sectors();
    let table = nova_partition::read(sectors, |sector, target: &mut Sector| {
        disk.read(sector, target)
    })?;
    let table = Box::new(table);
    let mut parts = locate(&table).ok_or(Error::Missing)?;
    let mut area = Area::read_only(disk, parts.state);
    let state = match State::read(|sector, data| (&mut area).read(sector, data)) {
        Ok(state) => Some(state),
        Err(nova_boot_slots::Error::Damaged) => None,
        Err(nova_boot_slots::Error::Disk(_)) => return Err(Error::Disk),
    };
    if let Some(state) = &state {
        // Lo stato dice quali sono le partizioni in uso, ovunque si trovino.
        parts.follow(state, &table).ok_or(Error::Missing)?;
    }
    // In sola lettura l'ora non serve.
    let mut area = Area::read_only(disk, parts.data);
    let is_encrypted = nova_encrypted_volume::is_encrypted(&mut &mut area)?;
    let has_data = Ext4FileSystem::mount(&mut area, || 0).is_ok();
    Ok(Report {
        table,
        parts,
        state,
        has_data,
        is_encrypted,
        key: None,
    })
}

/// Trova la prima installazione: le sue partizioni stanno una dopo l'altra, come le crea il piano.
fn locate(table: &Table) -> Option<Parts> {
    let present = || table.partitions.iter().flatten().copied();
    let after = |previous: Partition, kind: Guid| {
        let first = previous.first + previous.sectors;
        present().find(|partition| partition.first == first && partition.kind == kind)
    };
    present()
        .filter(|partition| partition.kind == STATE_PARTITION)
        .find_map(|state| {
            let efi = present().find(|partition| {
                partition.kind == EFI_SYSTEM && partition.first + partition.sectors == state.first
            })?;
            let boot_a = after(state, SYSTEM_BOOT)?;
            let system_a = after(boot_a, LINUX_DATA)?;
            let boot_b = after(system_a, SYSTEM_BOOT)?;
            let system_b = after(boot_b, LINUX_DATA)?;
            Some(Parts {
                efi,
                state,
                systems: [[boot_a, system_a], [boot_b, system_b]],
                data: after(system_b, LINUX_DATA)?,
            })
        })
}

impl Parts {
    fn follow(&mut self, state: &State, table: &Table) -> Option<()> {
        let find = |id| {
            let mut present = table.partitions.iter().flatten().copied();
            present.find(|partition| partition.id == id)
        };
        for slot in Slot::ALL {
            let system = state.system(slot);
            self.systems[slot as usize] = [find(system.boot)?, find(system.volume)?];
        }
        self.data = find(state.data)?;
        Some(())
    }
}

/// Confronta una versione sul disco con l'immagine firmata da cui proviene. Falso se è diversa: è
/// alterata, oppure è un'altra versione.
pub fn verify<D: Disk>(
    disk: &mut D,
    report: &Report,
    slot: Slot,
    image: &Image,
) -> Result<bool, Error> {
    let mut block = vec![0; BLOCK];
    for (part, partition) in report.parts.systems[slot as usize].into_iter().enumerate() {
        let blocks = image.parts[part];
        if u64::from(blocks) > partition.sectors / SECTORS_PER_BLOCK {
            return Ok(false);
        }
        let mut area = Area::read_only(disk, partition);
        for index in 0..blocks {
            (&mut area).read(u64::from(index) * SECTORS_PER_BLOCK, &mut block)?;
            if !image.matches(part, index, &block) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Controlla per intero il filesystem dei dati, senza modificarlo. Con dischi grandi può richiedere alcuni minuti.
pub fn check_data<D: Disk>(disk: &mut D, report: &Report) -> Result<DataReport, Error> {
    let mut area = Area::read_only(disk, report.parts.data);
    let mut data = report.open_data(&mut area)?;
    Ok(nova_ext4_check::examine(&mut data)?)
}

/// Elenca i file che la riparazione dei dati non può correggere, e quanto se ne legge ancora. Non modifica il disco.
pub fn data_losses<D: Disk>(disk: &mut D, report: &Report, now: Now) -> Result<Losses, Error> {
    let mut area = Area::read_only(disk, report.parts.data);
    let mut data = report.open_data(&mut area)?;
    Ok(nova_ext4_check::losses(&mut data, now)?)
}

/// Copia in una cartella vuota di un altro disco i dati che si leggono ancora, anche se il filesystem non si può
/// riparare. Non modifica `disk`. `show` riceve i byte copiati di volta in volta.
pub fn rescue_data<D: Disk>(
    disk: &mut D,
    report: &Report,
    target: (&mut dyn FileSystem, Node),
    now: Now,
    show: &mut dyn FnMut(u64),
) -> Result<Rescued, Error> {
    let mut area = Area::read_only(disk, report.parts.data);
    let mut data = report.open_data(&mut area)?;
    Ok(nova_ext4_check::rescue(&mut data, target, now, show)?)
}

/// Dice che cosa resterebbe di un file dopo l'eliminazione delle parti irrecuperabili. Non modifica il disco.
pub fn preview_data<D: Disk>(
    disk: &mut D,
    report: &Report,
    loss: &Loss,
    now: Now,
) -> Result<Effect, Error> {
    let mut area = Area::read_only(disk, report.parts.data);
    let mut data = report.open_data(&mut area)?;
    Ok(nova_ext4_check::preview(&mut data, loss, now)?)
}

/// Elimina le parti irrecuperabili di un solo file o cartella, che l'utente ha visto e accettato di perdere. **Dopo
/// l'ultima va ripetuta [`repair_data`].**
pub fn eliminate_data<D: Disk>(
    disk: &mut D,
    report: &Report,
    loss: Confirmed,
    now: Now,
) -> Result<Operation, Error> {
    check(disk, report)?;
    let mut area = Area::new(disk, report.parts.data);
    let mut data = report.open_data(&mut area)?;
    Ok(nova_ext4_check::eliminate(&mut data, loss, now)?)
}

/// Corregge il filesystem dei dati, se si può fare senza perdere nulla. Altrimenti non scrive.
pub fn repair_data<D: Disk>(disk: &mut D, report: &Report, now: Now) -> Result<Outcome, Error> {
    check(disk, report)?;
    let mut area = Area::new(disk, report.parts.data);
    let mut data = report.open_data(&mut area)?;
    Ok(nova_ext4_check::repair(&mut data, now)?)
}

/// Ricostruisce la tabella delle partizioni dalla sua seconda copia.
pub fn restore_table<D: Disk>(disk: &mut D, report: &Report) -> Result<(), Error> {
    if !report.is_table_damaged() {
        return Err(Error::NotAllowed);
    }
    let sectors = disk.sectors();
    let shared = RefCell::new(&mut *disk);
    nova_partition::restore(
        sectors,
        &report.table,
        |sector, target| shared.borrow_mut().read(sector, target),
        |sector, source| shared.borrow_mut().write(sector, source),
    )?;
    Ok(disk.flush()?)
}

/// Torna alla versione [precedente](Report::previous), che restituisce. Quella attuale resta sul disco.
pub fn switch<D: Disk>(disk: &mut D, report: &Report) -> Result<Version, Error> {
    let mut state = check(disk, report)?.ok_or(Error::NotAllowed)?;
    let slot = state.switch()?;
    save(disk, report, &mut state)?;
    Ok(state.system(slot).version)
}

/// Rende di nuovo avviabile un disco senza un programma di avvio, in un computer senza firmware UEFI. Se ce n'è uno non lo
/// tocca: può essere di un altro sistema.
pub fn restore_old_start<D: Disk>(disk: &mut D, program: &[u8]) -> Result<(), Error> {
    if old_start::is_absent(disk)? {
        old_start::write(disk, program)?;
    }
    Ok(())
}

/// Reinstalla il sistema da un'immagine firmata, di qualunque versione, e conserva i dati. Se lo stato è
/// leggibile usa il posto della versione non attiva, che resta com'è fino alla fine; altrimenti il primo.
///
/// Un'interruzione lascia il disco nella situazione di prima, a parte il posto di destinazione e il
/// programma di scelta: si può ripetere. Senza firmware UEFI si avvia solo il primo posto, quindi si usa sempre quello, e il
/// disco non parte finché il lavoro non è finito. `content` e `progress` sono quelli di [`nova_installer::install`].
pub fn reinstall<D: Disk>(
    disk: &mut D,
    report: &Report,
    source: &Source<'_>,
    content: impl FnMut(&mut [u8]) -> bool,
    progress: impl FnMut(u64, u64),
) -> Result<Version, Error> {
    let previous = check(disk, report)?;
    if let Some(program) = source.old_start {
        return reinstall_first(disk, report, (source, program), content, progress);
    }
    let target = previous.map_or(Slot::A, |state| state.active().other());
    let parts = report.parts.systems[target as usize];
    source.check(report.parts.efi, parts)?;

    let state = match previous {
        Some(mut state) => {
            state.stop();
            state.begin_update()?;
            save(disk, report, &mut state)?;
            Some(state)
        }
        None => None,
    };
    let version = write_system(disk, parts, source, content, progress)?;
    write_checked(&mut Area::new(disk, report.parts.efi), source.efi)?;

    match state {
        Some(mut state) => {
            state.finish_update(version)?;
            state.confirm(target)?;
            save(disk, report, &mut state)?;
        }
        None => begin(disk, report, version)?,
    }
    Ok(version)
}

/// Come [`reinstall`], per un computer senza firmware UEFI.
fn reinstall_first<D: Disk>(
    disk: &mut D,
    report: &Report,
    (source, program): (&Source<'_>, &[u8]),
    content: impl FnMut(&mut [u8]) -> bool,
    progress: impl FnMut(u64, u64),
) -> Result<Version, Error> {
    // Con altre partizioni il programma di avvio può essere quello di un altro sistema.
    let is_shared = report.table.partitions.iter().flatten().count() > PARTITIONS;
    let is_ours = old_start::is_absent(disk)? || old_start::is_present(disk, program)?;
    if is_shared && !is_ours {
        return Err(Error::NotAllowed);
    }
    let parts = report.parts.systems[Slot::A as usize];
    source.check(report.parts.efi, parts)?;

    old_start::clear(disk)?;
    let mut area = &mut Area::new(disk, report.parts.state);
    for copy in COPIES {
        area.write(copy, &[0; SECTOR])?;
    }
    area.flush()?;
    let version = write_system(disk, parts, source, content, progress)?;
    write_checked(&mut Area::new(disk, report.parts.efi), source.efi)?;
    begin(disk, report, version)?;
    old_start::write(disk, program)?;
    Ok(version)
}

/// Scrive lo stato di un disco con una sola versione, nel primo posto.
fn begin<D: Disk>(disk: &mut D, report: &Report, version: Version) -> Result<(), Error> {
    let systems = report.parts.systems.map(|parts| (parts[0].id, parts[1].id));
    let mut state = State::new(systems, version, report.parts.data.id);
    for _ in COPIES {
        save(disk, report, &mut state)?;
    }
    Ok(())
}

/// Controlla che il disco sia ancora quello esaminato e che la tabella sia integra. Restituisce lo stato.
fn check<D: Disk>(disk: &mut D, report: &Report) -> Result<Option<State>, Error> {
    let mut now = inspect(disk)?;
    if report.key.is_some() {
        // Che la chiave valga ancora si controlla prima di usare i dati.
        now.key.clone_from(&report.key);
        now.has_data = report.has_data;
    }
    if now != *report {
        return Err(Error::Changed);
    }
    if report.is_table_damaged() {
        return Err(Error::NotAllowed);
    }
    Ok(report.state)
}

fn save<D: Disk>(disk: &mut D, report: &Report, state: &mut State) -> Result<(), Error> {
    let mut area = &mut Area::new(disk, report.parts.state);
    let (sector, data) = state.next_copy();
    area.write(sector, &data)?;
    Ok(area.flush()?)
}

#[cfg(test)]
mod tests;
