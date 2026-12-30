//! Operazioni sui file, limiti ed errori.

use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::disk::{Memory, Random, Volume, check, check_recovery, linux_format, name, now};
use nova_vfs::{Error, FileSystem, Kind, Node, Position};

const LENGTH: usize = 16 << 20;

fn names(volume: &mut Volume, directory: Node) -> Vec<String> {
    let mut names = vec![];
    let end = volume.list(directory, Position::Start, &mut |name, _, _| {
        names.push(String::from_utf8_lossy(name.bytes()).into_owned());
        true
    });
    assert_eq!(end, Ok(Position::End));
    names.sort();
    names
}

fn add_file(volume: &mut Volume, directory: Node, file: &str, data: &[u8]) -> Result<Node, Error> {
    let node = volume.create(directory, name(file), Kind::File)?.node;
    volume.write(node, 0, data)?;
    Ok(node)
}

/// A pezzi, come fa il servizio dei file.
fn add_large(volume: &mut Volume, file: &str, data: &[u8]) -> Node {
    let root = volume.root();
    let node = add_file(volume, root, file, &[]).unwrap();
    for (index, part) in data.chunks(256 << 10).enumerate() {
        volume
            .write(node, index as u64 * (256 << 10), part)
            .unwrap();
    }
    node
}

fn content(volume: &mut Volume, node: Node) -> Vec<u8> {
    let length = volume.info(node).unwrap().length;
    let mut data = vec![0; length as usize + 10];
    let count = volume.read(node, 0, &mut data).unwrap();
    data.truncate(count);
    data
}

#[test]
fn files_and_directories_behave_as_described() {
    for data in [linux_format(LENGTH), {
        let disk = Memory::new(vec![0; 2 * LENGTH]);
        nova_filesystem::format(disk.clone(), now).unwrap();
        disk.0.data.take()
    }] {
        let disk = Memory::new(data);
        let mut volume = disk.mount();
        let root = volume.root();
        assert!(!volume.is_read_only());
        let folder = volume.create(root, name("documenti"), Kind::Directory);
        let folder = folder.unwrap().node;

        let file = add_file(&mut volume, folder, "nota", b"prima riga").unwrap();
        let info = volume.find(folder, name("nota")).unwrap();
        assert_eq!((info.node, info.kind, info.length), (file, Kind::File, 10));
        assert_eq!(info.modified, now());
        // Lo spazio saltato contiene zeri.
        volume.write(file, 5000, b"fine").unwrap();
        let mut expected = b"prima riga".to_vec();
        expected.resize(5000, 0);
        expected.extend(b"fine");
        assert_eq!(content(&mut volume, file), expected);
        volume.set_length(file, 5).unwrap();
        volume.set_length(file, 8).unwrap();
        assert_eq!(content(&mut volume, file), b"prima\0\0\0");
        assert_eq!(volume.read(file, 8, &mut [0; 4]), Ok(0));
        assert_eq!(volume.read(file, u64::MAX, &mut [0; 4]), Ok(0));

        // Errori.
        let missing = name("assente");
        assert_eq!(volume.find(root, missing).err(), Some(Error::NotFound));
        assert_eq!(volume.remove(root, missing), Err(Error::NotFound));
        assert_eq!(volume.find(file, missing).err(), Some(Error::NotDirectory));
        for kind in [Kind::File, Kind::Directory] {
            let again = volume.create(folder, name("nota"), kind);
            assert_eq!(again.err(), Some(Error::Exists));
        }
        let documents = name("documenti");
        assert_eq!(volume.remove(root, documents), Err(Error::NotEmpty));
        assert_eq!(volume.write(folder, 0, b"x"), Err(Error::IsDirectory));
        assert_eq!(volume.read(folder, 0, &mut [0]), Err(Error::IsDirectory));
        assert_eq!(volume.set_length(folder, 0), Err(Error::IsDirectory));
        for node in [Node(0), Node(1 << 20), Node(u64::MAX)] {
            assert!(volume.info(node).is_err());
        }

        // Una cartella non può finire dentro sé stessa.
        let inner = volume.create(folder, name("interna"), Kind::Directory);
        let inner = inner.unwrap().node;
        let moved = volume.rename((root, documents), (inner, name("x")));
        assert_eq!(moved, Err(Error::Invalid));

        // La sostituzione conserva il contenuto del file sostituito finché serve.
        let other = add_file(&mut volume, root, "bozza", b"nuova").unwrap();
        let replaced = volume.rename((root, name("bozza")), (folder, name("nota")));
        assert_eq!(replaced, Ok(Some(file)));
        assert_eq!(content(&mut volume, file), b"prima\0\0\0");
        volume.write(file, 0, b"P").unwrap();
        volume.release(file).unwrap();
        let found = volume.find(folder, name("nota")).unwrap();
        assert_eq!(found.node, other);
        assert_eq!(names(&mut volume, folder), ["interna", "nota"]);

        assert_eq!(volume.remove(folder, name("interna")), Ok(Some(inner)));
        volume.release(inner).unwrap();
        volume.unmount().unwrap();
        check(&disk.0.data.borrow());
        let mut volume = disk.mount();
        let found = volume.find(folder, name("nota")).unwrap();
        assert_eq!(content(&mut volume, found.node), b"nuova");
    }
}

#[test]
fn large_directories_are_listed_completely() {
    // Più immagini: la disposizione dipende da un valore casuale scelto da mkfs.
    for _ in 0..4 {
        let disk = Memory::new(linux_format(LENGTH));
        let mut volume = disk.mount();
        let root = volume.root();
        // I dati tra una voce e l'altra dividono la cartella in molte parti.
        let mut expected: Vec<_> = (0..900).map(|number| format!("file{number}")).collect();
        for file in &expected {
            add_file(&mut volume, root, file, &[1; 9000]).unwrap();
        }
        expected.push("lost+found".into());
        expected.sort();
        assert_eq!(names(&mut volume, root), expected);

        // A pezzi, riprendendo ogni volta da dove ci si era fermati.
        let mut found = vec![];
        let mut position = Position::Start;
        while position != Position::End {
            let mut left = 7;
            let next = volume.list(root, position, &mut |name, _, _| {
                if left == 0 {
                    return false;
                }
                left -= 1;
                found.push(String::from_utf8_lossy(name.bytes()).into_owned());
                true
            });
            position = next.unwrap();
        }
        found.sort();
        assert_eq!(found, expected);
        for position in [[u64::MAX, 0], [5, 0], [0, u64::MAX], [u64::MAX, 1 << 32]] {
            // Una posizione inventata può dare un errore o altri elementi, non un blocco.
            let _ = volume.list(root, Position::At(position), &mut |_, _, _| true);
        }
        volume.unmount().unwrap();
        // Rivela anche un conteggio errato dei blocchi della cartella: vedere third_party.
        check(&disk.0.data.borrow());
    }
}

#[test]
fn a_full_disk_stays_usable() {
    let disk = Memory::new(linux_format(LENGTH));
    let mut volume = disk.mount();
    let root = volume.root();
    let mut files = vec![];
    let error = loop {
        let file = format!("file{}", files.len());
        match add_file(&mut volume, root, &file, &[7; 70_000]) {
            Ok(_) => files.push(file),
            Err(error) => break error,
        }
    };
    assert_eq!(error, Error::Full);
    assert!(volume.space().free < 100_000);
    volume.sync().unwrap();
    for file in files.iter().skip(1).step_by(2) {
        let removed = volume.remove(root, name(file)).unwrap().unwrap();
        volume.release(removed).unwrap();
    }
    assert!(volume.space().free > volume.space().total / 4);
    add_file(&mut volume, root, "ancora", &[9; 200_000]).unwrap();
    let first = volume.find(root, name("file0")).unwrap().node;
    assert_eq!(content(&mut volume, first), [7; 70_000]);
    volume.unmount().unwrap();
    check(&disk.0.data.borrow());
}

/// Un file che occupa più gruppi di blocchi si accorcia, si svuota e si elimina senza perdere spazio.
#[test]
fn a_file_across_groups_gives_back_its_space() {
    const LARGE: usize = 9 << 20;
    const KEPT: usize = 700_001;
    let data: Vec<u8> = (0..LARGE).map(|index| (index / 1000) as u8).collect();
    for steps in [&[KEPT, 0][..], &[KEPT], &[0], &[]] {
        let disk = Memory::new(linux_format(LENGTH));
        let mut volume = disk.mount();
        let root = volume.root();
        volume.sync().unwrap();
        let free = volume.space().free;
        let node = add_large(&mut volume, "grande", &data);
        volume.sync().unwrap();
        assert!(volume.space().free <= free - LARGE as u64);
        for length in steps {
            volume.set_length(node, *length as u64).unwrap();
            assert!(content(&mut volume, node) == data[..*length]);
            volume.sync().unwrap();
            check_recovery(&disk.0.data.borrow());
        }
        let removed = volume.remove(root, name("grande")).unwrap().unwrap();
        volume.release(removed).unwrap();
        volume.sync().unwrap();
        assert_eq!(volume.space().free, free);
        // Lo spazio si può riusare tutto.
        let node = add_large(&mut volume, "altro", &data);
        assert!(content(&mut volume, node) == data);
        volume.unmount().unwrap();
        check(&disk.0.data.borrow());
    }
}

/// Come una copia su un disco troppo piccolo: ogni file che non ci sta viene tolto.
#[test]
fn a_file_that_does_not_fit_leaves_nothing_behind() {
    for (length, part) in [(8, 65_536), (8, 262_144), (9, 100_000), (16, 262_144)] {
        let disk = Memory::new(linux_format(length << 20));
        let mut volume = disk.mount();
        let root = volume.root();
        let data = vec![5; part];
        for index in 0..12 {
            let file = format!("file{index}");
            let node = volume.create(root, name(&file), Kind::File).unwrap().node;
            let mut position = 0;
            let result = loop {
                if position > 1_500_000 {
                    break Ok(());
                }
                match volume.write(node, position, &data) {
                    Ok(()) => position += part as u64,
                    Err(error) => break Err(error),
                }
            };
            if result.is_err() {
                assert_eq!(result, Err(Error::Full));
                let removed = volume.remove(root, name(&file)).unwrap().unwrap();
                volume.release(removed).unwrap();
                volume.sync().unwrap();
            }
        }
        volume.unmount().unwrap();
        check(&disk.0.data.borrow());
    }
}

#[test]
fn protected_broken_and_foreign_disks_are_recognized() {
    // Troppo piccolo per il registro delle modifiche.
    let small = Memory::new(vec![0; LENGTH]);
    assert!(nova_filesystem::format(small, now).is_err());
    for (length, byte) in [(LENGTH, 0), (LENGTH, 0xa5), (1024, 0), (0, 0)] {
        let foreign = Memory::new(vec![byte; length]);
        assert_eq!(Volume::mount(foreign, now).err(), Some(Error::Damaged));
    }

    let disk = Memory::new(linux_format(LENGTH));
    let mut volume = disk.mount();
    let root = volume.root();
    let file = add_file(&mut volume, root, "file", b"contenuto").unwrap();
    volume.unmount().unwrap();

    disk.0.read_only.set(true);
    let mut volume = disk.mount();
    assert!(volume.is_read_only());
    assert_eq!(content(&mut volume, file), b"contenuto");
    assert_eq!(volume.write(file, 0, b"x"), Err(Error::ReadOnly));
    let created = volume.create(root, name("altro"), Kind::File);
    assert_eq!(created.err(), Some(Error::ReadOnly));
    volume.unmount().unwrap();
    disk.0.read_only.set(false);

    let mut volume = disk.mount();
    disk.0.broken.set(true);
    let result = volume.write(file, 0, b"perso").and_then(|()| volume.sync());
    assert_eq!(result, Err(Error::Device));
    drop(volume);
    disk.0.broken.set(false);
    let mut volume = disk.mount();
    let data = content(&mut volume, file);
    assert!(data == b"contenuto" || data == b"personuto", "{data:?}");
    volume.unmount().unwrap();
    check(&disk.0.data.borrow());
}

/// Un disco danneggiato, o preparato da altri, non deve bloccare né interrompere il programma.
#[test]
fn damaged_disks_never_stop_the_program() {
    let disk = Memory::new(linux_format(LENGTH));
    let mut volume = disk.mount();
    let root = volume.root();
    let folder = volume.create(root, name("cartella"), Kind::Directory);
    let folder = folder.unwrap().node;
    for number in 0..200 {
        add_file(&mut volume, folder, &format!("file{number}"), &[3; 5000]).unwrap();
    }
    volume.unmount().unwrap();
    let good = disk.0.data.take();
    let used: Vec<_> = (0..good.len())
        .step_by(4096)
        .filter(|start| good[*start..*start + 4096].iter().any(|byte| *byte != 0))
        .collect();

    let mut random = Random(0x1234_5678_9abc_def1);
    for round in 0..150 {
        let mut data = good.clone();
        for _ in 0..1 + random.below(8) {
            // Metà delle modifiche riguarda i primi blocchi, che descrivono tutto il resto.
            let limit = if random.below(2) == 0 { 12 } else { used.len() };
            let start = used[random.below(limit)];
            data[start + random.below(4096)] = random.below(256) as u8;
        }
        let run = catch_unwind(AssertUnwindSafe(|| {
            let Ok(mut volume) = Volume::mount(Memory::new(data), now) else {
                return;
            };
            let root = volume.root();
            let mut nodes = vec![];
            for directory in [root, folder] {
                let _ = volume.list(directory, Position::Start, &mut |_, node, _| {
                    nodes.push(node);
                    nodes.len() < 1000
                });
            }
            for node in nodes {
                let _ = volume.read(node, 0, &mut [0; 6000]);
            }
            let _ = add_file(&mut volume, folder, "nuovo", &[1; 50_000]);
            let _ = volume.remove(folder, name("file7"));
            let _ = volume.unmount();
        }));
        assert!(run.is_ok(), "interruzione con il disco {round}");
    }
}
