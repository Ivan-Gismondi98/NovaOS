//! Cartelle create, spostate ed eliminate, con più interruzioni dello stesso disco.

use crate::disk::{Event, Memory, Random, Volume, check, check_recovery, linux_format, name};
use nova_vfs::{Error, FileSystem, Kind, Node, Position};

/// Cartella di un utente, che a ogni giro si sposta tra quelle da eliminare.
const HOME: &str = "ospite";
/// Un disco scrive per intero almeno questa parte.
const BLOCK: usize = 4096;
const REMOVED: &str = "eliminate";

fn directory(volume: &mut Volume, parent: Node, directory: &str) -> Result<Node, Error> {
    match volume.create(parent, name(directory), Kind::Directory) {
        Ok(created) => Ok(created.node),
        Err(Error::Exists) => Ok(volume.find(parent, name(directory))?.node),
        Err(error) => Err(error),
    }
}

fn entries(volume: &mut Volume, node: Node) -> Result<Vec<(String, Kind)>, Error> {
    let mut found = vec![];
    let mut position = Position::Start;
    while position != Position::End {
        position = volume.list(node, position, &mut |name, _, kind| {
            found.push((String::from_utf8(name.bytes().to_vec()).unwrap(), kind));
            true
        })?;
    }
    Ok(found)
}

/// Elimina il contenuto di una cartella.
fn empty(volume: &mut Volume, node: Node) -> Result<(), Error> {
    for (entry, kind) in entries(volume, node)? {
        if kind == Kind::Directory {
            let inner = volume.find(node, name(&entry))?.node;
            empty(volume, inner)?;
        }
        if let Some(removed) = volume.remove(node, name(&entry))? {
            volume.release(removed)?;
        }
    }
    Ok(())
}

/// Come fa `nova-system` per ogni sessione, vedere `homes.rs`.
fn use_home(volume: &mut Volume, random: &mut Random) -> Result<(), Error> {
    let root = volume.root();
    let homes = directory(volume, root, "utenti")?;
    let removed = directory(volume, homes, REMOVED)?;
    match volume.rename((homes, name(HOME)), (removed, name("0"))) {
        Ok(_) | Err(Error::NotFound) => {}
        Err(error) => return Err(error),
    }
    empty(volume, removed)?;
    let home = directory(volume, homes, HOME)?;
    for number in 0..random.below(5) {
        let inner = directory(volume, home, &format!("cartella{number}"))?;
        let file = volume.create(inner, name("file"), Kind::File)?.node;
        let data = vec![number as u8; 1 + random.below(9000)];
        volume.write(file, 0, &data)?;
        if random.below(3) == 0 {
            volume.sync()?;
        }
    }
    Ok(())
}

fn interrupt(seed: u64) {
    let mut random = Random((seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut data = linux_format(16 << 20);
    for round in 0..8 {
        let disk = Memory::new(data.clone());
        let mut volume = disk.mount();
        assert!(!volume.is_read_only(), "seme {seed}, giro {round}");
        // Il primo uso di un disco chiuso segna che il registro contiene modifiche, e solo dopo ne aggiunge:
        // in quel momento non c'è nulla da perdere, ma `e2fsck` chiede conferma.
        let first = if round == 0 {
            disk.0.events.borrow().len()
        } else {
            0
        };
        for session in 0..1 + random.below(4) {
            let result = use_home(&mut volume, &mut random);
            result.unwrap_or_else(|error| {
                panic!("seme {seed}, giro {round}, sessione {session}: {error:?}")
            });
        }
        let events = disk.0.events.borrow();
        let end = first + random.below(events.len() - first + 1);
        let is_flush = |event: &Event| matches!(event, Event::Flush);
        let flushed = events[..end].iter().rposition(is_flush).unwrap_or(0);
        // Un programma interrotto non perde nulla di ciò che ha scritto, un disco spento sì.
        let kept = [100, random.below(101)][random.below(2)];
        for (index, event) in events[..end].iter().enumerate() {
            let Event::Write(start, source) = event else {
                continue;
            };
            for (block, source) in source.chunks(BLOCK).enumerate() {
                if index < flushed || random.below(100) < kept {
                    let start = start + block * BLOCK;
                    data[start..start + source.len()].copy_from_slice(source);
                }
            }
        }
        eprintln!(
            "seme {seed}, giro {round}: evento {end} di {}, conservato {kept}%",
            events.len()
        );
        check_recovery(&data);
    }
    let disk = Memory::new(data);
    disk.mount().unmount().unwrap();
    check(&disk.0.data.borrow());
}

#[test]
fn moved_directories_survive_interruptions() {
    // Senza le correzioni di `third_party/rsext4` fallisce in ognuno dei due casi.
    for seed in 0..60 {
        interrupt(seed);
    }
}
