//! Controllo e riparazione di un filesystem ext4 che nessuno sta usando.
//!
//! [`examine`] legge soltanto. [`repair`] corregge ciò che si può ricavare dal resto del filesystem e **non elimina
//! mai nulla**: se anche un solo file è danneggiato in modo che i suoi blocchi non si conoscono più, non scrive niente,
//! perché potrebbe considerarli liberi. Si può ripetere dopo un'interruzione. In quel caso [`losses`] dice quali file
//! sono coinvolti e quanto se ne legge ancora, anche questa volta senza scrivere. [`rescue`] copia su un altro disco
//! tutto ciò che si legge, ed [`eliminate`] toglie ciò che è perso, un file alla volta e solo con una conferma.
//!
//! [`plan_growth`] ingrandisce un filesystem integro.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod directory;
mod eliminate;
mod grow;
mod hash;
mod inode;
mod layout;
mod losses;
mod map;
mod overlay;
mod patient;
mod pieces;
mod rescue;
mod rescued;
mod scan;
mod sum;
mod volume;

use alloc::format;
use alloc::vec::Vec;

use nova_filesystem::{Ext4FileSystem, Now};
use nova_vfs::{Disk, DiskError, FileSystem, Kind, Name};

pub use eliminate::{Confirmed, Effect, Operation, eliminate, preview};
pub use grow::{Growth, is_short, plan_growth};
pub use losses::{Damage, Loss, Losses, Path, losses};
pub use overlay::Overlay;
pub use rescue::{CONTENT, NAMELESS, REPORT, rescue, rescue_folder};
pub use rescued::{Fate, Item, Rescued};

use inode::Inode;
use scan::{Change, FOUND, Fix, Scan, scan};
use volume::Volume;

/// Problemi elencati al massimo. Gli altri si contano.
const MAX_LISTED: usize = 1000;
/// Problemi che farebbero perdere qualcosa, conservati al massimo.
const MAX_LOSSES: usize = 10_000;
/// Ogni passaggio può rivelare altro: un file che ritrova il nome cambia i collegamenti di una cartella.
const MAX_PASSES: usize = 8;

/// File e cartelle si indicano con il loro numero nel filesystem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// La descrizione del filesystem è danneggiata. Esiste una seconda copia.
    Description,
    /// La descrizione di un gruppo è danneggiata. Esiste una seconda copia.
    Group(u32),
    /// L'uso precedente si è interrotto e restano modifiche da completare. Il resto si controlla dopo.
    Pending,
    /// Un errore era già stato segnalato durante l'uso.
    Marked,
    /// Le mappe dello spazio libero di un gruppo non corrispondono a ciò che è in uso.
    Map(u32),
    /// I conteggi dello spazio libero sono sbagliati.
    Count,
    /// Una struttura è cambiata ma resta coerente. Una proprietà, come la data o un nome, può essere sbagliata.
    Altered(u32),
    /// Dimensione o spazio occupato non corrispondono al contenuto.
    Size(u32),
    /// Il numero di collegamenti è sbagliato.
    Links(u32),
    /// Nessuna cartella contiene il file. Torna in `lost+found`.
    Nameless(u32),
    /// Attributi aggiuntivi condivisi: conteggio o somma sbagliati. Il numero è quello del blocco.
    AttributeOwners(u64),

    /// Il file è danneggiato e non si sa quali blocchi occupa.
    File(u32),
    /// Un blocco del file appartiene anche ad altri.
    Shared(u32),
    /// La struttura della cartella è danneggiata.
    Directory(u32),
    /// Una cartella contiene il nome di un file che non esiste più.
    Name { directory: u32, file: u32 },
    /// Attributi aggiuntivi danneggiati.
    Attributes(u64),
    /// Il registro delle modifiche è danneggiato.
    Journal,
}

impl Problem {
    /// Si corregge senza perdere nulla.
    #[must_use]
    pub const fn is_repairable(self) -> bool {
        !matches!(
            self,
            Self::File(_)
                | Self::Shared(_)
                | Self::Directory(_)
                | Self::Name { .. }
                | Self::Attributes(_)
                | Self::Journal
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    problems: Vec<Problem>,
    total: usize,
    /// Quelli che non si correggono senza perdere qualcosa, anche se non sono tra i primi.
    lossy: Vec<Problem>,
}

impl Report {
    fn add(&mut self, problem: Problem) {
        if self.problems.last() == Some(&problem) || self.lossy.last() == Some(&problem) {
            return;
        }
        if !problem.is_repairable() && self.lossy.len() < MAX_LOSSES {
            self.lossy.push(problem);
        }
        self.total += 1;
        if self.problems.len() < MAX_LISTED {
            self.problems.push(problem);
        }
    }

    /// I primi problemi trovati.
    #[must_use]
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    /// Tutti i problemi, anche quelli non elencati.
    #[must_use]
    pub const fn total(&self) -> usize {
        self.total
    }

    #[must_use]
    pub const fn is_clean(&self) -> bool {
        self.total == 0
    }

    /// Ogni problema si può correggere senza perdere nulla.
    #[must_use]
    pub const fn is_repairable(&self) -> bool {
        self.lossy.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Disk,
    /// Mancano entrambe le copie della descrizione, oppure il disco contiene altro.
    Damaged,
    /// Il filesystem usa funzioni che questo controllo non conosce.
    Unsupported,
    /// Il disco si può solo leggere.
    ReadOnly,
    /// L'esame non corrisponde più al disco, o restano modifiche in sospeso: va ripetuto.
    Changed,
    /// Prima vanno riparati i problemi trovati.
    Unrepaired,
    /// Lo spazio libero non basta per conservare ciò che resta.
    Full,
    /// Il disco su cui si copia non permette di continuare.
    Target(nova_vfs::Error),
}

impl From<DiskError> for Error {
    fn from(_: DiskError) -> Self {
        Self::Disk
    }
}

/// Risultato di una riparazione.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub found: Report,
    /// Ciò che non si è potuto correggere.
    pub left: Report,
}

/// Esamina il disco, senza modificarlo.
pub fn examine(disk: &mut impl Disk) -> Result<Report, Error> {
    scan(disk).map(|(_, scan)| scan.report)
}

/// Corregge ciò che si può. Se resta anche un solo problema che non si può correggere senza perdite, il disco non
/// cambia, a parte le modifiche rimaste in sospeso e le seconde copie delle descrizioni.
pub fn repair<D: Disk>(disk: &mut D, now: Now) -> Result<Outcome, Error> {
    if disk.is_read_only() {
        return Err(Error::ReadOnly);
    }
    let mut found = None;
    let mut has_found_folder = true;
    for _ in 0..MAX_PASSES {
        let (mut volume, scan) = scan(disk)?;
        let left = scan.report.clone();
        let found: &Report = found.get_or_insert_with(|| left.clone());
        let is_pending = left.problems.contains(&Problem::Pending);
        let outcome = |left: &Report| Outcome {
            found: found.clone(),
            left: left.clone(),
        };
        if left.is_clean() || !left.is_repairable() {
            return Ok(outcome(&left));
        }
        let is_stuck = !apply(&mut volume, scan)?;
        if is_pending {
            let completed = Ext4FileSystem::mount(Borrowed(disk), now);
            if completed.and_then(Ext4FileSystem::unmount).is_err() {
                return Ok(outcome(&left));
            }
        } else if is_stuck {
            // Restano solo file senza nome, e nessun posto dove metterli.
            if !core::mem::take(&mut has_found_folder) || create_found(disk, now).is_err() {
                return Ok(outcome(&left));
            }
        }
    }
    let left = examine(disk)?;
    let found = found.unwrap_or_default();
    Ok(Outcome { found, left })
}

/// Disco prestato a [`Ext4FileSystem`].
struct Borrowed<'a, D>(&'a mut D);

impl<D: Disk> Disk for Borrowed<'_, D> {
    fn sectors(&self) -> u64 {
        self.0.sectors()
    }

    fn is_read_only(&self) -> bool {
        self.0.is_read_only()
    }

    fn block(&self) -> u32 {
        self.0.block()
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.0.read(sector, target)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.0.write(sector, source)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.0.flush()
    }
}

fn create_found<D: Disk>(disk: &mut D, now: Now) -> Result<(), nova_vfs::Error> {
    let mut filesystem = Ext4FileSystem::mount(Borrowed(disk), now)?;
    let root = filesystem.root();
    match filesystem.create(root, Name::new(FOUND)?, Kind::Directory) {
        // `rsext4` la crea già all'apertura, se manca.
        Ok(_) | Err(nova_vfs::Error::Exists) => {}
        Err(error) => return Err(error),
    }
    filesystem.unmount()
}

/// Falso se non c'era più nulla da correggere.
fn apply<D: Disk>(volume: &mut Volume<'_, D>, scan: Scan) -> Result<bool, Error> {
    let is_pending = scan.report.problems.contains(&Problem::Pending);
    let mut has_changed = scan.report.total > scan.nameless.len();
    if has_changed && !is_pending {
        // Se la riparazione si interrompe, il filesystem resta in sola lettura finché non si ripete.
        volume.superblock.set_errors();
        volume.write_superblock()?;
        volume.flush()?;
    }
    for fix in &scan.fixes {
        fix.apply(volume)?;
    }
    has_changed |= attach(volume, &scan)?;
    if has_changed {
        volume.write_groups()?;
        volume.flush()?;
        volume.superblock.clear_errors();
        volume.write_superblock()?;
        volume.flush()?;
    }
    Ok(has_changed)
}

impl Fix {
    fn apply<D: Disk>(&self, volume: &mut Volume<'_, D>) -> Result<(), DiskError> {
        let superblock = volume.superblock.clone();
        let (block, data) = match self {
            Self::Inode {
                number,
                size,
                occupied,
                links,
            } => {
                let (block, at) = volume.inode_place(*number);
                let mut data = volume.block(block)?;
                let place = at..at + superblock.inode_size;
                let mut inode = Inode {
                    raw: data[place.clone()].to_vec(),
                    number: *number,
                };
                if let Some(size) = size {
                    inode.set_size(*size);
                }
                if let Some(blocks) = occupied {
                    inode.set_occupied(*blocks, &superblock);
                }
                if let Some(links) = links {
                    inode.set_links(*links);
                }
                inode.seal(&superblock);
                data[place].copy_from_slice(&inode.raw);
                (block, data)
            }
            Self::Extents { block, seed } => {
                let mut data = volume.block(*block)?;
                inode::seal_extents(&mut data, *seed);
                (*block, data)
            }
            Self::Attributes { block, owners } => {
                let mut data = volume.block(*block)?;
                layout::put_u32(&mut data, 4, *owners);
                if superblock.has_sums {
                    let sum = scan::attributes_sum(&data, *block, &superblock);
                    layout::put_u32(&mut data, 0x10, sum);
                }
                (*block, data)
            }
            Self::Index { block, start, seed } => {
                let mut data = volume.block(*block)?;
                directory::seal_index(&mut data, *start, *seed);
                (*block, data)
            }
            Self::Entry {
                block,
                seed,
                change,
            } => {
                let mut data = volume.block(*block)?;
                match change {
                    Some((at, Change::Number(number))) => {
                        directory::set_number(&mut data, *at, *number);
                    }
                    Some((at, Change::Kind(kind))) => directory::set_kind(&mut data, *at, *kind),
                    None => {}
                }
                if superblock.has_sums {
                    directory::seal(&mut data, *seed);
                }
                (*block, data)
            }
            Self::Map { block, data } => (*block, data.clone()),
            Self::Reserved => return volume.list_reserved(),
        };
        volume.write_block(block, &data)
    }
}

/// Dà un nome in `lost+found` ai file che non ne hanno, finché c'è posto. Falso se non ne ha aggiunto nessuno.
fn attach<D: Disk>(volume: &mut Volume<'_, D>, scan: &Scan) -> Result<bool, Error> {
    let Some(folder) = scan.lost_and_found().filter(|folder| !folder.is_indexed) else {
        return Ok(false);
    };
    let has_sum = volume.superblock.has_sums;
    let mut nameless = scan.nameless.iter().peekable();
    let mut has_changed = false;
    for block in &folder.blocks {
        let mut data = volume.block(*block)?;
        let mut is_changed = false;
        while let Some((number, kind)) = nameless.peek() {
            let name = format!("#{number}");
            if !directory::insert(&mut data, has_sum, *number, name.as_bytes(), kind.code()) {
                break;
            }
            is_changed = true;
            nameless.next();
        }
        if is_changed {
            if has_sum {
                directory::seal(&mut data, folder.seed);
            }
            volume.write_block(*block, &data)?;
            has_changed = true;
        }
    }
    Ok(has_changed)
}
