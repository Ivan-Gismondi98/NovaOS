//! Cartelle e file osservati con `inotify`.
//!
//! Il servizio dei file non avvisa dei cambiamenti: qui si confronta ogni tanto ciò che c'è con ciò che c'era. Un
//! programma li viene a sapere con circa un secondo di ritardo, e di due cambiamenti vicini può vedere solo il risultato.
//! Chi osserva molto aspetta di più: i confronti occupano al massimo un ventesimo del tempo.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::time::Duration;

use nova_linux_abi::{Errno, FileKind, FileRecord};

use crate::files::{Files, INPUT};

/// Opzioni ed eventi di `inotify_add_watch`.
mod bits {
    pub(super) const MODIFIED: u32 = 0x2;
    pub(super) const WRITTEN: u32 = 0x8;
    pub(super) const MOVED_FROM: u32 = 0x40;
    pub(super) const MOVED_TO: u32 = 0x80;
    pub(super) const CREATED: u32 = 0x100;
    pub(super) const DELETED: u32 = 0x200;
    pub(super) const SELF_DELETED: u32 = 0x400;
    pub(super) const ALL: u32 = 0xfff;
    /// Il file non è più osservato.
    pub(super) const IGNORED: u32 = 0x8000;
    /// Notizie perse.
    pub(super) const LOST: u32 = 0x4000;
    pub(super) const ONLY_FOLDERS: u32 = 0x0100_0000;
    pub(super) const KEEP_LINK: u32 = 0x0200_0000;
    pub(super) const EVEN_REMOVED: u32 = 0x0400_0000;
    pub(super) const ONLY_NEW: u32 = 0x1000_0000;
    pub(super) const ADD: u32 = 0x2000_0000;
    pub(super) const FOLDER: u32 = 0x4000_0000;
    pub(super) const ONCE: u32 = 0x8000_0000;
}

const PAUSE: Duration = Duration::from_secs(1);
/// Tempo di un confronto prima di lasciare il posto al programma.
const TURN: Duration = Duration::from_millis(5);
/// Riposo dopo ogni confronto, rispetto alla sua durata.
const REST: u32 = 20;
/// Notizie in attesa, come su Linux.
const MAX_NEWS: usize = 16_384;
const MAX_WATCHES: usize = 65_536;

/// Ciò che cambia quando cambia un file.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    is_folder: bool,
    node: u64,
    length: u64,
    modified: u64,
}

struct Watched {
    number: u32,
    path: Vec<u8>,
    wanted: u32,
    own: Stamp,
    /// Contenuto, se è una cartella.
    entries: BTreeMap<Vec<u8>, Stamp>,
}

#[derive(Default)]
pub(crate) struct Watcher {
    list: RefCell<Vec<Watched>>,
    news: RefCell<VecDeque<Vec<u8>>>,
    last: Cell<u32>,
    last_move: Cell<u32>,
    /// Il prossimo da confrontare, e quando.
    turn: Cell<usize>,
    next: Cell<Duration>,
}

fn stamp(record: &FileRecord) -> Stamp {
    let is_folder = record.kind == FileKind::Directory;
    Stamp {
        is_folder,
        node: record.node,
        // Del contenuto di una cartella si occupa l'elenco.
        length: if is_folder { 0 } else { record.length },
        modified: if is_folder { 0 } else { record.modified },
    }
}

impl Watched {
    /// Ciò che c'è adesso. `None` se il file non esiste più.
    fn look(&self, files: &mut Files) -> Option<(Stamp, BTreeMap<Vec<u8>, Stamp>)> {
        let own = stamp(&files.describe_path(self.path.clone(), true).ok()?);
        let mut entries = BTreeMap::new();
        if own.is_folder {
            for (name, kind, node) in files.names(&self.path).ok()? {
                let mut entry = Stamp {
                    is_folder: kind == FileKind::Directory,
                    node,
                    length: 0,
                    modified: 0,
                };
                if !entry.is_folder && self.wanted & (bits::MODIFIED | bits::WRITTEN) != 0 {
                    let mut path = self.path.clone();
                    path.push(b'/');
                    path.extend(&name);
                    match files.describe_path(path, true) {
                        Ok(record) => {
                            entry = Stamp {
                                node,
                                ..stamp(&record)
                            }
                        }
                        // Eliminato proprio adesso.
                        Err(Errno::NotFound) => continue,
                        Err(_) => {}
                    }
                }
                entries.insert(name, entry);
            }
        }
        Some((own, entries))
    }
}

impl Watcher {
    /// Osserva un percorso assoluto. Restituisce il suo numero.
    pub(crate) fn add(&self, files: &mut Files, path: Vec<u8>, options: u64) -> Result<u64, Errno> {
        const KNOWN: u32 = bits::ALL
            | bits::ONLY_FOLDERS
            | bits::KEEP_LINK
            | bits::EVEN_REMOVED
            | bits::ONLY_NEW
            | bits::ADD
            | bits::ONCE;
        let options = options as u32;
        if options & bits::ALL == 0 || options & !KNOWN != 0 {
            return Err(Errno::Invalid);
        }
        let record = files.describe_path(path.clone(), true)?;
        if options & bits::ONLY_FOLDERS != 0 && record.kind != FileKind::Directory {
            return Err(Errno::NotDirectory);
        }
        let mut list = self.list.borrow_mut();
        let known = list.iter_mut().find(|watched| watched.path == path);
        let wanted = options & (bits::ALL | bits::ONCE);
        if let Some(watched) = known {
            if options & bits::ONLY_NEW != 0 {
                return Err(Errno::Exists);
            }
            if options & bits::ADD != 0 {
                watched.wanted |= wanted;
            } else {
                watched.wanted = wanted;
            }
            return Ok(watched.number.into());
        }
        if list.len() == MAX_WATCHES {
            return Err(Errno::NoSpace);
        }
        let number = self.last.get() + 1;
        let mut watched = Watched {
            number,
            path,
            wanted,
            own: stamp(&record),
            entries: BTreeMap::new(),
        };
        (watched.own, watched.entries) = watched.look(files).ok_or(Errno::NotFound)?;
        self.last.set(number);
        if list.is_empty() {
            self.next.set(nova_rt::now() + PAUSE);
        }
        list.push(watched);
        Ok(number.into())
    }

    pub(crate) fn remove(&self, number: u64) -> Result<(), Errno> {
        let mut list = self.list.borrow_mut();
        let found = list
            .iter()
            .position(|watched| watched.number == number as u32);
        list.remove(found.ok_or(Errno::Invalid)?);
        self.push(number as u32, bits::IGNORED, 0, b"");
        Ok(())
    }

    /// Quando serve il prossimo confronto, se osserva qualcosa.
    pub(crate) fn next(&self) -> Option<Duration> {
        (!self.list.borrow().is_empty()).then(|| self.next.get())
    }

    /// Confronta una parte dei file, se è ora.
    pub(crate) fn look(&self, files: &mut Files) {
        let start = nova_rt::now();
        if self.next().is_none_or(|next| start < next) {
            return;
        }
        let mut list = self.list.take();
        let mut turn = self.turn.get();
        let rest = loop {
            let Some(watched) = list.get_mut(turn) else {
                turn = 0;
                break PAUSE;
            };
            let is_over = match watched.look(files) {
                Some((own, _)) if own.node != watched.own.node => {
                    // Al suo posto c'è un altro file.
                    self.end(watched);
                    true
                }
                Some((own, entries)) => {
                    let has_news = self.compare(watched, own, entries);
                    has_news && watched.wanted & bits::ONCE != 0
                }
                None => {
                    self.end(watched);
                    true
                }
            };
            if is_over {
                self.push(watched.number, bits::IGNORED, 0, b"");
                list.remove(turn);
            } else {
                turn += 1;
            }
            if nova_rt::now() - start > TURN {
                break Duration::ZERO;
            }
        };
        self.turn.set(turn);
        // Intanto nessun altro ha potuto usarlo: il programma attende.
        self.list.replace(list);
        let now = nova_rt::now();
        self.next.set(now + rest.max((now - start) * REST));
    }

    fn end(&self, watched: &Watched) {
        self.tell(watched, bits::SELF_DELETED, 0, b"", false);
    }

    /// Racconta le differenze e ricorda il nuovo stato. Vero se ce ne sono.
    fn compare(
        &self,
        watched: &mut Watched,
        own: Stamp,
        entries: BTreeMap<Vec<u8>, Stamp>,
    ) -> bool {
        const CHANGED: u32 = bits::MODIFIED | bits::WRITTEN;
        let old = core::mem::replace(&mut watched.entries, entries);
        let mut told = false;
        if watched.own != own {
            told |= self.tell(watched, CHANGED, 0, b"", false);
            watched.own = own;
        }
        // Un file con lo stesso numero e un altro nome è stato spostato.
        let mut moved = BTreeMap::new();
        let new = &watched.entries;
        for (name, stamp) in &old {
            let is_same = |other: &Stamp| other.node == stamp.node;
            if new.get(name).is_some_and(is_same) {
                continue;
            }
            let target = new.iter().find(|(other, new)| {
                is_same(new) && old.get(*other).is_none_or(|before| !is_same(before))
            });
            if let Some((target, _)) = target {
                let number = self.last_move.get().wrapping_add(1).max(1);
                self.last_move.set(number);
                moved.insert(target, number);
                told |= self.tell(watched, bits::MOVED_FROM, number, name, stamp.is_folder);
            } else if !new.contains_key(name) {
                told |= self.tell(watched, bits::DELETED, 0, name, stamp.is_folder);
            }
        }
        for (name, stamp) in new {
            if let Some(number) = moved.get(name) {
                told |= self.tell(watched, bits::MOVED_TO, *number, name, stamp.is_folder);
                continue;
            }
            match old.get(name) {
                Some(before) if before == stamp => {}
                Some(before) if before.node == stamp.node => {
                    told |= self.tell(watched, CHANGED, 0, name, stamp.is_folder);
                }
                // Molti programmi salvano in un nuovo file, che prende il posto del vecchio.
                Some(_) => {
                    let event = if watched.wanted & bits::MOVED_TO != 0 {
                        bits::MOVED_TO
                    } else {
                        CHANGED
                    };
                    told |= self.tell(watched, event, 0, name, stamp.is_folder);
                }
                None => {
                    told |= self.tell(watched, bits::CREATED, 0, name, stamp.is_folder);
                    if !stamp.is_folder {
                        told |= self.tell(watched, bits::WRITTEN, 0, name, false);
                    }
                }
            }
        }
        told
    }

    /// Aggiunge una notizia per ognuno degli eventi che interessano.
    fn tell(
        &self,
        watched: &Watched,
        events: u32,
        moved: u32,
        name: &[u8],
        is_folder: bool,
    ) -> bool {
        let events = events & watched.wanted;
        for event in (0..12).map(|bit| 1 << bit).filter(|bit| events & bit != 0) {
            let kind = if is_folder { bits::FOLDER } else { 0 };
            self.push(watched.number, event | kind, moved, name);
        }
        events != 0
    }

    fn push(&self, number: u32, event: u32, moved: u32, name: &[u8]) {
        let mut news = self.news.borrow_mut();
        let (number, event) = match news.len() {
            0..MAX_NEWS => (number, event),
            MAX_NEWS => (u32::MAX, bits::LOST),
            _ => return,
        };
        // Il nome finisce con almeno uno zero, e la notizia successiva è allineata.
        let length = match name {
            [] => 0,
            name => (name.len() + 1).next_multiple_of(16),
        };
        let words = [number, event, moved, length as u32];
        let mut data: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        data.extend(name);
        data.resize(16 + length, 0);
        news.push_back(data);
    }

    pub(crate) fn events(&self) -> u16 {
        if self.news.borrow().is_empty() {
            0
        } else {
            INPUT
        }
    }

    /// Byte che si possono leggere.
    pub(crate) fn available(&self) -> usize {
        self.news.borrow().iter().map(Vec::len).sum()
    }

    /// Consegna le notizie intere che trovano posto.
    pub(crate) fn read(&self, target: &mut [u8]) -> Result<usize, Errno> {
        let mut news = self.news.borrow_mut();
        if news.is_empty() {
            return Err(Errno::TryAgain);
        }
        let mut count = 0;
        while let Some(length) = news.front().map(Vec::len)
            && count + length <= target.len()
            && let Some(data) = news.pop_front()
        {
            target[count..count + length].copy_from_slice(&data);
            count += length;
        }
        match count {
            0 => Err(Errno::Invalid),
            count => Ok(count),
        }
    }
}
