//! Che cosa si perderebbe eliminando le parti irrecuperabili. Legge soltanto.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use nova_filesystem::{Ext4FileSystem, Now};
use nova_vfs::{Disk, Kind};

use crate::directory;
use crate::inode::{self, Inode};
use crate::overlay::Overlay;
use crate::pieces::Pieces;
use crate::scan::{ROOT, scan};
use crate::sum::sum;
use crate::volume::{Used, Volume};
use crate::{Borrowed, Error, MAX_LOSSES, Problem, apply};

/// Oltre questa profondità il percorso non si completa: le cartelle potrebbero stare una dentro l'altra senza fine.
const MAX_DEPTH: usize = 256;
/// Nomi dello stesso file, e file con cui condivide blocchi, elencati al massimo.
const MAX_RELATED: usize = 64;

/// Dove si trova un file. I nomi possono contenere qualunque byte: vanno adattati prima di mostrarli.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Path {
    pub bytes: Vec<u8>,
    /// Falso se una cartella superiore è persa: il percorso comincia da ciò che resta.
    pub is_whole: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Damage {
    /// Non si conoscono più tutti i blocchi del file o della cartella.
    Content {
        /// Dimensione dichiarata, in byte. Assente se la descrizione è cambiata: può essere sbagliata anche lei.
        size: Option<u64>,
        /// Byte che si trovano ancora. Le parti mai scritte di un file non si contano.
        readable: u64,
    },
    /// Alcuni blocchi appartengono anche ad altri file: solo uno può avere il contenuto giusto.
    Shared {
        size: u64,
        /// Vuoto se i blocchi appartengono alle strutture del filesystem.
        with: Vec<Path>,
    },
    /// La cartella è danneggiata. I file che conteneva restano, ma senza nome e posizione.
    Folder {
        /// Nomi che si leggono ancora.
        names: u32,
    },
    /// Il file non esiste più: resta il suo nome.
    Name,
    /// Gli attributi aggiuntivi non sono validi. Il contenuto non è coinvolto.
    Attributes,
    /// Il registro delle modifiche non si può usare: le ultime modifiche non completate si perdono.
    Journal,
}

/// Un file o una cartella coinvolti. Ognuno richiede una propria conferma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    /// Numero nel filesystem, zero per il registro.
    pub number: u32,
    /// Assente se la descrizione non lo dice più.
    pub kind: Option<Kind>,
    /// Un file può avere più nomi, oppure nessuno.
    pub paths: Vec<Path>,
    pub damage: Damage,
    /// Cambia se cambia ciò che è danneggiato: una conferma vale solo per ciò che è stato mostrato.
    pub(crate) seal: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Losses {
    pub list: Vec<Loss>,
    /// Ce ne sono altre, che si conosceranno solo dopo aver risolto queste.
    pub is_partial: bool,
}

/// Elenca ciò che [`repair`](crate::repair) non può correggere. Vuoto se non si perde nulla. Il disco non cambia: se
/// restano modifiche in sospeso, si completano solo in memoria.
pub fn losses<D: Disk>(disk: &mut D, now: Now) -> Result<Losses, Error> {
    let (found, is_partial) = find(disk, now)?;
    let list = found.into_iter().map(|(_, loss)| loss).collect();
    Ok(Losses { list, is_partial })
}

/// Le perdite, ognuna con il problema da cui viene. Il secondo valore è vero se ce ne sono altre.
pub(crate) fn find<D: Disk>(disk: &mut D, now: Now) -> Result<(Vec<(Problem, Loss)>, bool), Error> {
    let mut overlay = Overlay::new(disk);
    if !complete(&mut overlay, now)? {
        let (mut volume, _) = scan(&mut overlay)?;
        let journal = Loss {
            number: 0,
            kind: None,
            paths: Vec::new(),
            damage: Damage::Journal,
            seal: seal(&mut volume, Problem::Journal, 0)?,
        };
        return Ok(([(Problem::Journal, journal)].into(), true));
    }
    let (mut volume, scan) = scan(&mut overlay)?;
    let broken = scan.broken;
    let problems = scan.report.lossy;
    let mut is_partial = problems.len() == MAX_LOSSES;
    let mut found = Vec::new();
    if problems.is_empty() {
        return Ok((found, false));
    }
    let search = Search::run(&mut volume, &problems)?;
    let mut names = BTreeSet::new();
    for problem in problems {
        if let Problem::Name { directory, file } = problem {
            // Prima va risolta la cartella: i suoi nomi possono cambiare.
            if broken.contains(&directory) {
                is_partial = true;
                continue;
            }
            if !names.insert((directory, file)) {
                continue;
            }
        }
        let mut list = Vec::new();
        search.add(problem, &mut list);
        for mut loss in list {
            loss.seal = seal(&mut volume, problem, loss.number)?;
            found.push((problem, loss));
        }
    }
    Ok((found, is_partial))
}

/// Somma di ciò da cui dipende una perdita.
fn seal<D: Disk>(volume: &mut Volume<'_, D>, problem: Problem, number: u32) -> Result<u32, Error> {
    let number = match problem {
        Problem::Journal => volume.superblock.journal().unwrap_or(0),
        Problem::Name { directory, .. } => directory,
        _ => number,
    };
    let superblock = &volume.superblock;
    if !(1..=superblock.groups * superblock.inodes_per_group).contains(&number) {
        return Ok(0);
    }
    let inode = volume.inode(number)?;
    let mut value = sum(!0, &inode.raw);
    if let Problem::Attributes(block) = problem {
        value = sum(value, &volume.block(block)?);
    }
    if inode.kind() == Some(inode::Kind::Directory) {
        let system = volume.system_blocks()?;
        for piece in Pieces::of(&inode, volume, &system)?.list {
            for block in piece.block..piece.block + piece.count {
                value = sum(value, &volume.block(block)?);
            }
        }
    }
    Ok(value)
}

/// Completa le modifiche in sospeso. Falso se il registro non lo permette.
pub(crate) fn complete<D: Disk>(overlay: &mut Overlay<'_, D>, now: Now) -> Result<bool, Error> {
    let (mut volume, scan) = scan(overlay)?;
    if !scan.report.problems.contains(&Problem::Pending) {
        return Ok(true);
    }
    apply(&mut volume, scan)?;
    let completed = Ext4FileSystem::mount(Borrowed(overlay), now);
    if completed.and_then(Ext4FileSystem::unmount).is_err() {
        return Ok(false);
    }
    let (_, scan) = crate::scan::scan(overlay)?;
    Ok(!scan.report.problems.contains(&Problem::Pending))
}

/// Ciò che si sa di un file danneggiato.
struct Details {
    kind: Option<Kind>,
    size: u64,
    is_size_certain: bool,
    readable: u64,
}

#[derive(Default)]
struct Search {
    /// File di cui si cercano nome e contenuto.
    wanted: BTreeSet<u32>,
    /// File danneggiati, ma ancora presenti.
    damaged: BTreeSet<u32>,
    details: BTreeMap<u32, Details>,
    /// Cartella e nome, per i file cercati e per ogni cartella.
    names: BTreeMap<u32, Vec<(u32, Vec<u8>)>>,
    /// Nomi leggibili in ogni cartella danneggiata.
    readable: BTreeMap<u32, u32>,
    /// File con blocchi in comune.
    shared: BTreeSet<(u32, u32)>,
    /// File che usano un blocco di attributi non valido.
    attributes: BTreeMap<u64, Vec<u32>>,
}

/// Blocchi di un file che ne condivide alcuni.
struct Interval {
    start: u64,
    end: u64,
    file: u32,
}

impl Search {
    fn run<D: Disk>(volume: &mut Volume<'_, D>, problems: &[Problem]) -> Result<Self, Error> {
        let mut search = Self::default();
        let mut owners = BTreeSet::new();
        for problem in problems {
            match *problem {
                Problem::Directory(number) => {
                    search.wanted.insert(number);
                }
                Problem::File(number) => {
                    search.wanted.insert(number);
                    search.damaged.insert(number);
                }
                Problem::Name { file, .. } => {
                    search.wanted.insert(file);
                }
                Problem::Shared(number) => {
                    search.wanted.insert(number);
                    search.damaged.insert(number);
                    owners.insert(number);
                }
                Problem::Attributes(block) => {
                    search.attributes.insert(block, Vec::new());
                }
                _ => {}
            }
        }

        let system = volume.system_blocks()?;
        let contested = contested(volume, &system, &owners)?;
        let mut intervals = Vec::new();
        let mut folders = Vec::new();
        volume.each_inode(|volume, inode| {
            let number = inode.number;
            let is_wanted = search.wanted.contains(&number);
            if !(inode.is_used() || is_wanted) {
                return Ok(());
            }
            let is_folder = inode.kind() == Some(inode::Kind::Directory);
            if let Some(users) = search.attributes.get_mut(&inode.attributes()) {
                users.push(number);
                search.wanted.insert(number);
            }
            if !(is_wanted || is_folder || contested.is_some()) {
                return Ok(());
            }
            let pieces = Pieces::of(&inode, volume, &system)?;
            if is_wanted {
                let details = Details::of(&inode, &pieces, volume);
                search.details.insert(number, details);
            }
            if let Some(contested) = &contested {
                let places = pieces.places();
                let places = places.filter(|(start, count)| contested.is_any(*start, *count));
                intervals.extend(places.map(|(start, count)| Interval {
                    start,
                    end: start + count,
                    file: number,
                }));
            }
            if is_folder {
                folders.push((number, pieces.list));
            }
            Ok(())
        })?;
        search.compare(intervals, &owners);

        let directories: BTreeSet<_> = folders.iter().map(|(number, _)| *number).collect();
        for (folder, pieces) in folders {
            let mut count = 0;
            for block in pieces
                .iter()
                .flat_map(|piece| piece.block..piece.block + piece.count)
            {
                let data = volume.block(block)?;
                for entry in directory::readable(&data) {
                    let (number, name) = (entry.number, entry.name);
                    count += 1;
                    if !(search.wanted.contains(&number) || directories.contains(&number)) {
                        continue;
                    }
                    let names = search.names.entry(number).or_default();
                    if names.len() < MAX_RELATED {
                        names.push((folder, name.to_vec()));
                    }
                }
            }
            if search.wanted.contains(&folder) {
                search.readable.insert(folder, count);
            }
        }
        Ok(search)
    }

    /// Trova quali file occupano gli stessi blocchi di uno in `owners`.
    fn compare(&mut self, mut intervals: Vec<Interval>, owners: &BTreeSet<u32>) {
        intervals.sort_by_key(|interval| interval.start);
        let mut open = Vec::<Interval>::new();
        for interval in intervals {
            open.retain(|other| other.end > interval.start);
            for other in &open {
                for (file, with) in [(interval.file, other.file), (other.file, interval.file)] {
                    let known = self.shared.range((file, 0)..=(file, u32::MAX)).count();
                    if file != with && owners.contains(&file) && known < MAX_RELATED {
                        self.shared.insert((file, with));
                        self.wanted.insert(with);
                    }
                }
            }
            open.push(interval);
        }
    }

    fn add(&self, problem: Problem, list: &mut Vec<Loss>) {
        let loss = |number, damage| Loss {
            number,
            kind: self.details.get(&number).and_then(|details| details.kind),
            paths: self.paths(number),
            damage,
            seal: 0,
        };
        match problem {
            Problem::File(number) => {
                let details = self.details.get(&number);
                let size = details.filter(|details| details.is_size_certain);
                let damage = Damage::Content {
                    size: size.map(|details| details.size),
                    readable: details.map_or(0, |details| details.readable),
                };
                list.push(loss(number, damage));
            }
            Problem::Shared(number) => {
                let others = self.shared.range((number, 0)..=(number, u32::MAX));
                let damage = Damage::Shared {
                    size: self.details.get(&number).map_or(0, |details| details.size),
                    with: others.flat_map(|(_, other)| self.paths(*other)).collect(),
                };
                list.push(loss(number, damage));
            }
            Problem::Directory(number) => {
                let names = self.readable.get(&number).copied().unwrap_or(0);
                list.push(Loss {
                    kind: Some(Kind::Directory),
                    ..loss(number, Damage::Folder { names })
                });
            }
            Problem::Name { directory, file } => {
                // Se il file c'è ma è danneggiato, compare già da solo.
                if self.damaged.contains(&file) {
                    return;
                }
                let names = self.names.get(&file).into_iter().flatten();
                let names = names.filter(|(folder, _)| *folder == directory);
                list.push(Loss {
                    number: file,
                    kind: None,
                    paths: names
                        .map(|(folder, name)| self.path(*folder, name))
                        .collect(),
                    damage: Damage::Name,
                    seal: 0,
                });
            }
            Problem::Attributes(block) => {
                let users = self.attributes.get(&block).into_iter().flatten();
                list.extend(users.map(|number| loss(*number, Damage::Attributes)));
            }
            Problem::Journal => list.push(loss(0, Damage::Journal)),
            _ => {}
        }
    }

    fn paths(&self, number: u32) -> Vec<Path> {
        if number == ROOT {
            let bytes = b"/".to_vec();
            return [Path {
                bytes,
                is_whole: true,
            }]
            .into();
        }
        let names = self.names.get(&number).into_iter().flatten();
        names
            .map(|(folder, name)| self.path(*folder, name))
            .collect()
    }

    fn path(&self, mut folder: u32, name: &[u8]) -> Path {
        let mut parts = Vec::from([name]);
        while folder != ROOT && parts.len() < MAX_DEPTH {
            let Some((parent, name)) = self.names.get(&folder).and_then(|names| names.first())
            else {
                break;
            };
            parts.push(name);
            folder = *parent;
        }
        let is_whole = folder == ROOT;
        if is_whole {
            parts.push(b"");
        }
        parts.reverse();
        let bytes = parts.join(&b'/');
        Path { bytes, is_whole }
    }
}

impl Details {
    fn of<D: Disk>(inode: &Inode, pieces: &Pieces, volume: &Volume<'_, D>) -> Self {
        let superblock = &volume.superblock;
        let size = inode.size();
        let is_size_certain = superblock.has_sums && inode.is_intact(superblock);
        let limit = if is_size_certain { size } else { u64::MAX };
        Self {
            kind: inode.kind().map(|kind| match kind {
                inode::Kind::File => Kind::File,
                inode::Kind::Directory => Kind::Directory,
                _ => Kind::Other,
            }),
            size,
            is_size_certain,
            readable: pieces.bytes(superblock.block_size as u64, limit),
        }
    }
}

/// Blocchi dei file in `owners`. Assente se non ce n'è nessuno.
pub(crate) fn contested<D: Disk>(
    volume: &mut Volume<'_, D>,
    system: &Used,
    owners: &BTreeSet<u32>,
) -> Result<Option<Used>, Error> {
    if owners.is_empty() {
        return Ok(None);
    }
    let mut used = Used::new(&volume.superblock);
    volume.each_inode(|volume, inode| {
        if owners.contains(&inode.number) {
            for (start, count) in Pieces::of(&inode, volume, system)?.places() {
                used.mark(start, count);
            }
        }
        Ok(())
    })?;
    Ok(Some(used))
}
