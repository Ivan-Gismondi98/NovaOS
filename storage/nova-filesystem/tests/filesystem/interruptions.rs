//! Spegnimenti improvvisi in punti casuali.
//!
//! Le scritture successive all'ultimo svuotamento si perdono in parte, settore per settore e in
//! qualsiasi ordine, come può accadere in un disco reale.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::disk::{Event, Memory, Random, Volume, check, check_recovery, linux_format, name};
use nova_filesystem::SECTOR;
use nova_vfs::{Error, FileSystem, Info, Kind, Node};

const DIRECTORIES: usize = 3;

/// Percorso di un file: cartella e nome.
type Path = (usize, String);
type Files = BTreeMap<Path, Rc<Vec<u8>>>;

/// Contenuto reso permanente da un `sync`.
struct Saved {
    /// Eventi del disco già avvenuti.
    events: usize,
    /// Operazioni già concluse.
    operations: usize,
    files: Files,
}

struct Operation {
    /// Eventi del disco che la precedono.
    events: usize,
    changed: Vec<Path>,
}

struct Session {
    disk: Memory,
    volume: Volume,
    directories: Vec<Node>,
    files: Files,
    random: Random,
    names: usize,
}

impl Session {
    fn path(&mut self) -> Path {
        let directory = self.random.below(DIRECTORIES);
        (directory, format!("file{}", self.random.below(self.names)))
    }

    fn find(&mut self, (directory, file): &Path) -> Result<Info, Error> {
        self.volume.find(self.directories[*directory], name(file))
    }

    fn events(&self) -> usize {
        self.disk.0.events.borrow().len()
    }

    /// Modifica un file a caso. Restituisce falso se è il momento di un `sync`.
    fn change(&mut self, path: &Path, changed: &mut Vec<Path>) -> Result<bool, Error> {
        let directory = self.directories[path.0];
        match self.random.below(10) {
            0..5 => {
                let node = if self.files.contains_key(path) {
                    self.find(path)?.node
                } else {
                    let created = self.volume.create(directory, name(&path.1), Kind::File)?;
                    self.files.insert(path.clone(), Rc::default());
                    created.node
                };
                let limit = if self.random.below(6) == 0 {
                    150_000
                } else {
                    9000
                };
                let length = 1 + self.random.below(limit);
                let seed = self.random.below(256);
                let data: Vec<_> = (0..length).map(|byte| (seed + byte / 7) as u8).collect();
                let content = Rc::make_mut(self.files.entry(path.clone()).or_default());
                let start = self.random.below(content.len() + 1);
                self.volume.write(node, start as u64, &data)?;
                content.resize(content.len().max(start + length), 0);
                content[start..start + length].copy_from_slice(&data);
            }
            5 if self.files.contains_key(path) => {
                let node = self.find(path)?.node;
                let content = Rc::make_mut(self.files.entry(path.clone()).or_default());
                let length = self.random.below(content.len() + 5000);
                self.volume.set_length(node, length as u64)?;
                content.resize(length, 0);
            }
            6 if self.files.contains_key(path) => {
                let removed = self.volume.remove(directory, name(&path.1))?;
                self.files.remove(path);
                if let Some(removed) = removed {
                    self.volume.release(removed)?;
                }
            }
            7 if self.files.contains_key(path) => {
                let new = self.path();
                if new != *path {
                    changed.push(new.clone());
                    let to = (self.directories[new.0], name(&new.1));
                    let replaced = self.volume.rename((directory, name(&path.1)), to)?;
                    if let Some(content) = self.files.remove(path) {
                        self.files.insert(new, content);
                    }
                    if let Some(replaced) = replaced {
                        self.volume.release(replaced)?;
                    }
                }
            }
            8 => return Ok(false),
            _ => {}
        }
        Ok(true)
    }
}

/// Confronta con il disco i file che nessuna operazione successiva ha toccato.
fn compare(volume: &mut Volume, directories: &[Node], files: &Files, changed: &BTreeSet<&Path>) {
    for (path, content) in files {
        if changed.contains(path) {
            continue;
        }
        let info = volume.find(directories[path.0], name(&path.1));
        let info = info.unwrap_or_else(|error| panic!("{path:?}: {error:?}"));
        let mut data = vec![0; info.length as usize];
        assert_eq!(volume.read(info.node, 0, &mut data), Ok(data.len()));
        assert!(data == **content, "contenuto di {path:?}");
    }
}

fn interrupt(seed: u64, megabytes: usize, names: usize, operations: usize, interruptions: usize) {
    let original = linux_format(megabytes << 20);
    let disk = Memory::new(original.clone());
    let mut volume = disk.mount();
    let root = volume.root();
    let directories = (0..DIRECTORIES)
        .map(|number| {
            let directory = format!("cartella{number}");
            let created = volume.create(root, name(&directory), Kind::Directory);
            created.unwrap().node
        })
        .collect();
    volume.sync().unwrap();
    let mut session = Session {
        disk: disk.clone(),
        volume,
        directories,
        files: Files::new(),
        random: Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
        names,
    };

    let mut saved = vec![Saved {
        events: session.events(),
        operations: 0,
        files: Files::new(),
    }];
    let mut history = vec![];
    while history.len() < operations {
        let path = session.path();
        let events = session.events();
        let mut changed = vec![path.clone()];
        let result = session.change(&path, &mut changed);
        history.push(Operation { events, changed });
        match result {
            Ok(true) => {}
            Ok(false) => {
                session.volume.sync().unwrap();
                saved.push(Saved {
                    events: session.events(),
                    operations: history.len(),
                    files: session.files.clone(),
                });
            }
            // Anche un disco pieno può spegnersi.
            Err(Error::Full) => break,
            Err(error) => panic!("operazione {}: {error:?}", history.len()),
        }
    }

    let events = disk.0.events.borrow();
    let first = saved[0].events;
    for number in 0..interruptions {
        // La prima volta non manca nulla: verifica anche il confronto.
        let end = match number {
            0 => events.len(),
            _ => first + session.random.below(events.len() - first + 1),
        };
        let is_flush = |event: &Event| matches!(event, Event::Flush);
        let flushed = events[..end].iter().rposition(is_flush).unwrap_or(0);
        let kept = session.random.below(101);
        let mut data = original.clone();
        for (index, event) in events[..end].iter().enumerate() {
            let Event::Write(start, source) = event else {
                continue;
            };
            for (sector, source) in source.chunks(SECTOR).enumerate() {
                if index < flushed || session.random.below(100) < kept {
                    let start = start + sector * SECTOR;
                    data[start..start + SECTOR].copy_from_slice(source);
                }
            }
        }

        let is_past = |saved: &&Saved| saved.events <= end;
        let last = saved.iter().rev().find(is_past).unwrap();
        let changed = history[last.operations..]
            .iter()
            .take_while(|operation| operation.events <= end)
            .flat_map(|operation| &operation.changed)
            .collect();
        eprintln!("seme {seed}, interruzione {number}: evento {end}");
        check_recovery(&data);
        let recovered = Memory::new(data);
        let mut volume = recovered.mount();
        assert!(!volume.is_read_only());
        compare(&mut volume, &session.directories, &last.files, &changed);
        volume.unmount().unwrap();
        check(&recovered.0.data.borrow());
    }
}

#[test]
fn saved_files_survive_interruptions() {
    interrupt(1, 32, 40, 400, 40);
}

#[test]
fn large_directories_survive_interruptions() {
    interrupt(2, 48, 1200, 1500, 25);
}

#[test]
fn full_disks_survive_interruptions() {
    interrupt(3, 8, 200, 3000, 25);
}
