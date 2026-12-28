//! Eliminazione di ciò che non si può recuperare, una perdita alla volta e solo dopo una conferma.
//!
//! Ciò che resta si scrive sempre in blocchi liberi. Una sola scrittura, quella della descrizione del file, lo mette
//! al posto di prima: dopo un'interruzione vale il vecchio oppure il nuovo.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;
use core::fmt;

use nova_filesystem::Now;
use nova_vfs::Disk;

use crate::directory;
use crate::inode::{self, Inode, Kind};
use crate::layout::{put_u32, u16_at, u32_at};
use crate::losses::{Loss, find};
use crate::map::{self, Free};
use crate::overlay::Overlay;
use crate::pieces::{MAGIC, Piece, Pieces, is_free, push};
use crate::rescue::length;
use crate::rescued::Shown;
use crate::scan::{ROOT, Scan, attributes_sum, scan};
use crate::volume::{Used, Volume};
use crate::{Error, Problem};

/// Perdita accettata dall'utente. Vale per una sola operazione.
///
/// La crea solo [`Loss::confirm`], da chiamare quando l'utente ha visto la perdita e ha detto di sì.
#[derive(Debug)]
pub struct Confirmed(Loss);

impl Loss {
    #[must_use]
    pub const fn confirm(self) -> Confirmed {
        Confirmed(self)
    }
}

/// Che cosa resta dopo l'operazione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Il file resta, con le parti leggibili. Al posto delle altre ci sono zeri.
    Kept { size: u64, readable: u64 },
    /// Il file ha una copia propria dei blocchi in comune. Nulla è eliminato, ma il contenuto può essere sbagliato.
    Separated,
    /// La cartella resta, con i nomi che si leggono. Il resto torna in `lost+found` con la riparazione.
    Folder { names: u32 },
    /// La cartella perde i nomi di troppo. Se non ne resta nessuno torna in `lost+found` con la riparazione.
    Moved,
    /// Il file e i suoi nomi sono eliminati: non si legge nulla di utile.
    Removed,
    /// Solo il nome è eliminato.
    Name,
    /// Il file resta. Vero se conserva una parte degli attributi.
    Attributes { is_part_kept: bool },
    /// Le modifiche non completate sono dimenticate.
    Journal,
}

/// Operazione conclusa, da conservare nel rapporto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    /// Secondi dal 1970.
    pub date: u64,
    pub loss: Loss,
    pub effect: Effect,
}

/// Riga del rapporto, per l'utente.
impl fmt::Display for Operation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { loss, effect, .. } = self;
        write!(formatter, "{loss}: {effect}")
    }
}

/// I nomi di ciò che è danneggiato, per l'utente.
impl fmt::Display for Loss {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.paths[..] {
            [] if self.number == 0 => formatter.write_str("registro delle modifiche"),
            [] => write!(formatter, "#{}", self.number),
            paths => {
                for (index, path) in paths.iter().enumerate() {
                    let separator = if index == 0 { "" } else { ", " };
                    write!(formatter, "{separator}{}", Shown(&path.bytes))?;
                }
                Ok(())
            }
        }
    }
}

impl fmt::Display for Effect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Kept { size, readable } => {
                write!(formatter, "conservati {readable} byte su {size}")
            }
            Self::Separated => formatter.write_str(
                "separato dai file con cui aveva parti in comune, il contenuto può essere sbagliato",
            ),
            Self::Folder { names } => {
                write!(formatter, "cartella ricostruita con {names} nomi leggibili")
            }
            Self::Moved => formatter.write_str("tolti i nomi di troppo della cartella"),
            Self::Removed => formatter.write_str("eliminato, non era leggibile"),
            Self::Name => formatter.write_str("eliminato il solo nome, il file non esisteva più"),
            Self::Attributes { is_part_kept: true } => {
                formatter.write_str("conservati i soli attributi validi")
            }
            Self::Attributes {
                is_part_kept: false,
            } => formatter.write_str("eliminati gli attributi aggiuntivi"),
            Self::Journal => formatter.write_str("dimenticate le modifiche non completate"),
        }
    }
}

/// Prova l'operazione in memoria e dice che cosa resterebbe. Il disco non cambia.
///
/// Prima vanno completate le modifiche in sospeso, con [`repair`](crate::repair).
pub fn preview<D: Disk>(disk: &mut D, loss: &Loss, now: Now) -> Result<Effect, Error> {
    attempt(disk, loss, now).map(|(_, effect)| effect)
}

/// Elimina ciò che l'utente ha accettato di perdere, e nient'altro. Se il disco è cambiato dopo l'esame si rifiuta.
///
/// Prima esegue la stessa operazione in memoria: se danneggerebbe altri file non scrive nulla. Il filesystem resta in
/// sola lettura fino alla riparazione, da ripetere dopo l'ultima eliminazione.
pub fn eliminate<D: Disk>(
    disk: &mut D,
    Confirmed(loss): Confirmed,
    now: Now,
) -> Result<Operation, Error> {
    if disk.is_read_only() {
        return Err(Error::ReadOnly);
    }
    let (problem, _) = attempt(disk, &loss, now)?;
    let effect = run(disk, problem, loss.number)?;
    Ok(Operation {
        date: now(),
        loss,
        effect,
    })
}

fn attempt<D: Disk>(disk: &mut D, loss: &Loss, now: Now) -> Result<(Problem, Effect), Error> {
    let (found, _) = find(disk, now)?;
    let found = found.into_iter().find(|(_, other)| other == loss);
    let (problem, _) = found.ok_or(Error::Changed)?;
    let mut overlay = Overlay::new(disk);
    let (_, before) = scan(&mut overlay)?;
    let is_pending = |scan: &Scan| scan.report.problems.contains(&Problem::Pending);
    let was_pending = is_pending(&before);
    if was_pending && problem != Problem::Journal {
        return Err(Error::Changed);
    }
    let effect = run(&mut overlay, problem, loss.number)?;

    let (_, after) = scan(&mut overlay)?;
    let is_solved = match problem {
        // Lo stesso blocco può servire ad altri file.
        Problem::Attributes(_) => true,
        _ => !after.report.lossy.contains(&problem),
    };
    // Senza il registro non si sapeva ancora che cosa fosse danneggiato.
    let is_new = |problem: &Problem| {
        matches!(problem, Problem::File(_) | Problem::Shared(_))
            && !before.report.lossy.contains(problem)
    };
    let is_harmless = was_pending || {
        let mut numbers = after.numbers();
        numbers.insert(loss.number);
        before.numbers().is_subset(&numbers) && !after.report.lossy.iter().any(is_new)
    };
    if is_pending(&after) || !is_solved || !is_harmless {
        return Err(Error::Unsupported);
    }
    Ok((problem, effect))
}

fn run<D: Disk>(disk: &mut D, problem: Problem, number: u32) -> Result<Effect, Error> {
    let (mut volume, scan) = scan(disk)?;
    // Da qui il filesystem si apre in sola lettura, finché una riparazione non lo trova a posto.
    volume.superblock.set_errors();
    volume.write_superblock()?;
    volume.flush()?;
    let journal = volume.superblock.journal();
    let own = match problem {
        Problem::Journal => journal.unwrap_or(0),
        _ => number,
    };
    let mut work = Work::new(&mut volume, own)?;
    let effect = match problem {
        Problem::Journal => work.journal(),
        Problem::File(number) | Problem::Shared(number) if Some(number) == journal => {
            work.journal()
        }
        Problem::File(number) => work.file(number, false),
        Problem::Shared(number) => work.file(number, true),
        Problem::Directory(number) => {
            let mut effect = Err(Error::Unsupported);
            if scan.misplaced.contains(&number) {
                effect = work.place(number);
            }
            if scan.broken.contains(&number) {
                effect = work.file(number, false);
            }
            effect
        }
        Problem::Name { directory, file } => {
            for name in work.names(file)? {
                if name.folder == directory {
                    work.erase(&name)?;
                }
            }
            Ok(Effect::Name)
        }
        Problem::Attributes(_) => work.attributes(number),
        _ => Err(Error::Unsupported),
    }?;
    volume.flush()?;
    Ok(effect)
}

/// Un nome in una cartella.
struct Entry {
    folder: u32,
    seed: u32,
    block: u64,
    at: usize,
}

struct Folder {
    number: u32,
    seed: u32,
    blocks: Vec<u64>,
}

struct Work<'a, 'b, D> {
    volume: &'a mut Volume<'b, D>,
    system: Used,
    /// Contenuto degli altri file, anche danneggiati.
    others: Used,
    /// Attributi degli altri file. Più file possono usare gli stessi.
    attributes: Used,
    free: Free,
    folders: Vec<Folder>,
}

impl<'a, 'b, D: Disk> Work<'a, 'b, D> {
    /// `number` è il file da correggere: i suoi blocchi non sono di altri, ma non sono nemmeno liberi.
    fn new(volume: &'a mut Volume<'b, D>, number: u32) -> Result<Self, Error> {
        let system = volume.system_blocks()?;
        let mut others = Used::new(&volume.superblock);
        let mut attributes = others.clone();
        let mut taken = system.clone();
        let mut folders = Vec::new();
        volume.each_inode(|volume, inode| {
            let is_empty = inode.raw.iter().all(|byte| *byte == 0);
            let is_deleted = !inode.is_used() && inode.is_intact(&volume.superblock);
            if is_empty || is_deleted {
                return Ok(());
            }
            let pieces = Pieces::of(&inode, volume, &system)?;
            for (start, count) in pieces.places() {
                taken.mark(start, count);
                if inode.number == number {
                    continue;
                }
                if (start, count) == (inode.attributes(), 1) {
                    attributes.mark(start, count);
                } else {
                    others.mark(start, count);
                }
            }
            if inode.kind() == Some(Kind::Directory) {
                let blocks = pieces.list.iter();
                folders.push(Folder {
                    number: inode.number,
                    seed: inode.seed(&volume.superblock),
                    blocks: blocks
                        .flat_map(|piece| piece.block..piece.block + piece.count)
                        .collect(),
                });
            }
            Ok(())
        })?;
        let free = Free::new(taken, volume.superblock.first_block);
        Ok(Self {
            volume,
            system,
            others,
            attributes,
            free,
            folders,
        })
    }

    /// Dove una cartella nomina un file.
    fn names(&mut self, number: u32) -> Result<Vec<Entry>, Error> {
        let mut found = Vec::new();
        for folder in &self.folders {
            for block in &folder.blocks {
                let data = self.volume.block(*block)?;
                let entries = directory::readable(&data).into_iter();
                let entries = entries.filter(|entry| entry.number == number);
                found.extend(entries.map(|entry| Entry {
                    folder: folder.number,
                    seed: folder.seed,
                    block: *block,
                    at: entry.at,
                }));
            }
        }
        Ok(found)
    }

    fn erase(&mut self, name: &Entry) -> Result<(), Error> {
        let mut data = self.volume.block(name.block)?;
        directory::set_number(&mut data, name.at, 0);
        if self.volume.superblock.has_sums && directory::has_seal(&data) {
            directory::seal(&mut data, name.seed);
        }
        Ok(self.volume.write_block(name.block, &data)?)
    }

    /// Toglie un file di cui non resta nulla, con i suoi nomi.
    fn remove(&mut self, mut inode: Inode) -> Result<Effect, Error> {
        for name in self.names(inode.number)? {
            self.erase(&name)?;
        }
        self.volume.flush()?;
        inode.raw.fill(0);
        let (block, at) = self.volume.inode_place(inode.number);
        let mut data = self.volume.block(block)?;
        data[at..at + inode.raw.len()].copy_from_slice(&inode.raw);
        self.volume.write_block(block, &data)?;
        Ok(Effect::Removed)
    }

    /// Conserva ciò che si legge di un file. I blocchi che appartengono anche ad altri si copiano.
    fn file(&mut self, number: u32, is_shared: bool) -> Result<Effect, Error> {
        let superblock = self.volume.superblock.clone();
        if number < superblock.first_inode && number != ROOT {
            return Err(Error::Unsupported);
        }
        let mut inode = self.volume.inode(number)?;
        let is_intact = inode.is_intact(&superblock);
        let block_size = superblock.block_size as u64;
        let pieces = Pieces::of(&inode, self.volume, &self.system)?;
        let kind = match inode.kind() {
            _ if number == ROOT => Kind::Directory,
            Some(kind) if is_intact && superblock.has_sums => kind,
            kind => self.guess(&inode, kind, &pieces)?,
        };
        if kind == Kind::Directory {
            return self.folder(number);
        }
        let is_lost = match kind {
            Kind::Link => !is_link(&inode, &pieces, block_size),
            Kind::File => pieces.list.is_empty() && self.names(number)?.is_empty(),
            _ => false,
        };
        if is_lost {
            return self.remove(inode);
        }

        let is_certain = if superblock.has_sums {
            is_intact
        } else {
            !pieces.has_gaps && is_shared
        };
        let size = length(&inode, &pieces, is_certain, block_size);
        let is_old = inode.has_blocks()
            && !inode.has_extents()
            && u16_at(inode.area(), 0) != MAGIC
            && !pieces.list.is_empty();
        let is_short = inode.is_short_link();
        inode.clean(kind, is_intact);
        if matches!(kind, Kind::Special(_)) {
            inode.set_no_extents();
            inode.set_size(0);
        } else if !is_short {
            let list = self.own(&pieces)?;
            self.set_blocks(&mut inode, &list, is_old)?;
            inode.set_size(size);
        }
        self.keep_attributes(&mut inode)?;
        self.save(&mut inode)?;
        let readable = pieces.bytes(block_size, size);
        Ok(match is_shared && !pieces.has_gaps {
            true => Effect::Separated,
            false => Effect::Kept { size, readable },
        })
    }

    /// Che cos'è davvero un file la cui descrizione è cambiata: se ha un contenuto, non va scambiato per altro.
    fn guess(&mut self, inode: &Inode, kind: Option<Kind>, pieces: &Pieces) -> Result<Kind, Error> {
        let kind = kind.unwrap_or(Kind::File);
        let first = pieces.list.first().filter(|piece| piece.at == 0);
        let Some(first) = first else {
            return Ok(kind);
        };
        let data = self.volume.block(first.block)?;
        let is_folder = u32_at(&data, 0) == inode.number && (data[6], data[8]) == (1, b'.');
        Ok(match kind {
            _ if is_folder => Kind::Directory,
            Kind::Link if is_link(inode, pieces, self.volume.superblock.block_size as u64) => kind,
            _ => Kind::File,
        })
    }

    /// Blocchi del file, con una copia di quelli che non sono soltanto suoi.
    fn own(&mut self, pieces: &Pieces) -> Result<Vec<Piece>, Error> {
        let mut own = Used::new(&self.volume.superblock);
        let mut list = Vec::new();
        for piece in &pieces.list {
            for index in 0..piece.count {
                let (at, mut block) = (piece.at + index, piece.block + index);
                let is_taken = |used: &Used| used.is_any(block, 1);
                if [&self.others, &self.attributes, &own]
                    .into_iter()
                    .any(is_taken)
                {
                    let data = self.volume.block(block)?;
                    block = self.free.take()?;
                    self.volume.write_block(block, &data)?;
                }
                own.mark(block, 1);
                push(&mut list, at, block);
            }
        }
        Ok(list)
    }

    fn set_blocks(&mut self, inode: &mut Inode, list: &[Piece], is_old: bool) -> Result<(), Error> {
        let superblock = &self.volume.superblock;
        let has_extents = superblock.has_extents() && !is_old;
        let seed = inode.seed(superblock);
        let area = if has_extents {
            map::extents(self.volume, &mut self.free, list, seed)?
        } else {
            map::old(self.volume, &mut self.free, list)?
        };
        inode.set_area(&area, has_extents);
        Ok(())
    }

    /// Il blocco degli attributi resta solo se è valido e non contiene altro.
    fn keep_attributes(&mut self, inode: &mut Inode) -> Result<(), Error> {
        let block = inode.attributes();
        let is_kept = block != 0
            && is_free(&self.system, block, 1)
            && !self.others.is_any(block, 1)
            && u32_at(&self.volume.block(block)?, 0) == inode::ATTRIBUTES_MAGIC;
        if !is_kept {
            inode.set_attributes(0);
        }
        Ok(())
    }

    /// Mette al loro posto le parti già scritte.
    fn save(&mut self, inode: &mut Inode) -> Result<(), Error> {
        self.volume.flush()?;
        Ok(self.volume.write_inode(inode)?)
    }

    /// Scrive di nuovo una cartella, con i nomi che si leggono ancora.
    fn folder(&mut self, number: u32) -> Result<Effect, Error> {
        let superblock = self.volume.superblock.clone();
        let mut inode = self.volume.inode(number)?;
        let pieces = Pieces::of(&inode, self.volume, &self.system)?;
        let mut names = Vec::new();
        let mut known = BTreeSet::new();
        for piece in &pieces.list {
            for block in piece.block..piece.block + piece.count {
                let data = self.volume.block(block)?;
                // I primi due elementi indicano la cartella stessa e quella superiore, anche con un nome sbagliato.
                let is_first = piece.at == 0 && block == piece.block;
                for entry in directory::readable(&data) {
                    if is_first && matches!(entry.at, 0 | 12) || entry.number == number {
                        continue;
                    }
                    if known.insert(entry.name.to_vec()) {
                        names.push((entry.number, entry.kind, entry.name.to_vec()));
                    }
                }
            }
        }
        let parent = match number {
            ROOT => ROOT,
            _ => self.names(number)?.first().map_or(ROOT, |name| name.folder),
        };
        let is_intact = inode.is_intact(&superblock);
        inode.clean(Kind::Directory, is_intact);
        let seed = superblock.has_sums.then(|| inode.seed(&superblock));
        let blocks = directory::build((number, parent), &names, superblock.block_size, seed);
        let mut list = Vec::new();
        for (at, data) in (0..).zip(&blocks) {
            let block = self.free.take()?;
            self.volume.write_block(block, data)?;
            push(&mut list, at, block);
        }
        self.set_blocks(&mut inode, &list, false)?;
        inode.set_size((blocks.len() * superblock.block_size) as u64);
        self.keep_attributes(&mut inode)?;
        self.save(&mut inode)?;
        let names = names.len() as u32;
        Ok(Effect::Folder { names })
    }

    /// Lascia a una cartella solo il nome che si trova nella cartella superiore che lei stessa indica.
    fn place(&mut self, number: u32) -> Result<Effect, Error> {
        let names = self.names(number)?;
        let own = self.folders.iter().find(|folder| folder.number == number);
        let first = own.and_then(|folder| folder.blocks.first().copied());
        let data = self.volume.block(first.ok_or(Error::Unsupported)?)?;
        let parent = u32_at(&data, 12);
        let kept = match names.len() {
            1 => None,
            _ => Some(
                names
                    .iter()
                    .position(|name| name.folder == parent)
                    .unwrap_or(0),
            ),
        };
        for (index, name) in names.iter().enumerate() {
            if Some(index) != kept {
                self.erase(name)?;
            }
        }
        Ok(Effect::Moved)
    }

    /// Dà al file un blocco con i soli attributi validi.
    fn attributes(&mut self, number: u32) -> Result<Effect, Error> {
        let mut inode = self.volume.inode(number)?;
        let data = self.volume.block(inode.attributes())?;
        let mut new = 0;
        if let Some(mut data) = inode::valid_attributes(&data) {
            new = self.free.take()?;
            if self.volume.superblock.has_sums {
                let sum = attributes_sum(&data, new, &self.volume.superblock);
                put_u32(&mut data, 0x10, sum);
            }
            self.volume.write_block(new, &data)?;
        }
        inode.set_attributes(new);
        self.save(&mut inode)?;
        let is_part_kept = new != 0;
        Ok(Effect::Attributes { is_part_kept })
    }

    /// Rende di nuovo utilizzabile il registro, vuoto.
    fn journal(&mut self) -> Result<Effect, Error> {
        const VERSION: u32 = 4;
        const MIN_BLOCKS: u64 = 1024;
        let superblock = self.volume.superblock.clone();
        let number = superblock.journal().ok_or(Error::Unsupported)?;
        if !(1..superblock.first_inode).contains(&number) {
            return Err(Error::Unsupported);
        }
        let mut inode = self.volume.inode(number)?;
        if !inode.is_intact(&superblock) || !self.is_journal(&inode)? {
            // La descrizione del filesystem conserva una copia di dove si trova il registro.
            const COPY: usize = 0x10c;
            if superblock.raw[0xfd] != 1 {
                return Err(Error::Unsupported);
            }
            let area = superblock.raw[COPY..]
                .first_chunk()
                .ok_or(Error::Unsupported)?;
            let size =
                u64::from(superblock.u32(COPY + 60)) << 32 | u64::from(superblock.u32(COPY + 64));
            inode.raw.fill(0);
            inode.set_area(area, u16_at(area, 0) == MAGIC);
            inode.set_size(size);
            inode.clean(Kind::File, false);
            if !self.is_journal(&inode)? {
                return Err(Error::Unsupported);
            }
        }
        let pieces = Pieces::of(&inode, self.volume, &self.system)?;
        let is_taken = |(start, count)| self.others.is_any(start, count);
        if pieces.places().any(is_taken) || pieces.blocks() < MIN_BLOCKS {
            return Err(Error::Unsupported);
        }

        // Le modifiche nuove devono avere numeri mai usati, altrimenti si confonderebbero con quelle vecchie.
        let field = |data: &[u8], at| u32_at(data, at).swap_bytes();
        let mut sequence = 0;
        for piece in &pieces.list {
            for block in piece.block..piece.block + piece.count {
                let data = self.volume.block(block)?;
                if field(&data, 0) == JOURNAL_MAGIC {
                    let at = if (piece.at, block) == (0, piece.block) {
                        0x18
                    } else {
                        8
                    };
                    sequence = sequence.max(field(&data, at));
                }
            }
        }
        let first = pieces.list[0].block;
        let mut data = self.volume.block(first)?;
        let mut put = |at, value: u32| put_u32(&mut data, at, value.swap_bytes());
        put(0, JOURNAL_MAGIC);
        put(4, VERSION);
        put(8, 0);
        put(0xc, superblock.block_size as u32);
        put(0x10, pieces.blocks() as u32);
        put(0x14, 1);
        put(0x18, sequence.wrapping_add(1).max(1));
        // Nessuna modifica da completare, nessun errore.
        put(0x1c, 0);
        put(0x20, 0);
        // Senza funzioni aggiuntive: chi usa il filesystem attiva quelle che gli servono.
        for at in [0x24, 0x28, 0x2c, 0x50, 0xfc] {
            put(at, 0);
        }
        put(0x40, 1);
        data[0x30..0x40].copy_from_slice(&superblock.raw[0x68..0x78]);
        self.volume.write_block(first, &data)?;
        self.save(&mut inode)?;
        self.volume.superblock.clear_pending();
        self.volume.write_superblock()?;
        Ok(Effect::Journal)
    }

    /// Il file può contenere il registro: ha tutti i blocchi, uno dopo l'altro.
    fn is_journal(&mut self, inode: &Inode) -> Result<bool, Error> {
        let mut used = self.system.clone();
        let content = match inode.walk(self.volume, &mut used) {
            Ok(content) => content,
            Err(inode::Bad::Disk(_)) => return Err(Error::Disk),
            Err(_) => return Ok(false),
        };
        let blocks = Pieces::of(inode, self.volume, &self.system)?.blocks();
        Ok(content.first.is_some() && blocks > 0 && blocks == content.end)
    }
}

/// Il testo di un collegamento si legge per intero.
fn is_link(inode: &Inode, pieces: &Pieces, block_size: u64) -> bool {
    let size = inode.size();
    if inode.is_short_link() {
        let (text, rest) = inode.area().split_at(size as usize);
        return !text.is_empty() && !text.contains(&0) && rest[0] == 0;
    }
    let is_one = |piece: &Piece| (piece.at, piece.count) == (0, 1);
    matches!(&pieces.list[..], [piece] if is_one(piece)) && (1..block_size).contains(&size)
}

const JOURNAL_MAGIC: u32 = 0xc03b_3998;
