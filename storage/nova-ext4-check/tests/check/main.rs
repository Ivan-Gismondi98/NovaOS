//! Danni a un filesystem ext4: ogni riparazione è giudicata da `e2fsck`, lo strumento ufficiale.

#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

mod disk;
mod eliminate;
mod grow;
mod rescue;

use disk::{Memory, block_of, contents, debugfs, e2fsck, linux, nova, now};
use nova_ext4_check::{
    Damage, Error, Loss, Losses, Path, Problem, Report, examine, losses, repair,
};
use nova_filesystem::Ext4FileSystem;
use nova_vfs::{FileSystem, Kind, Name};

const MIB: usize = 1024 * 1024;

fn disks() -> [(&'static str, Vec<u8>); 5] {
    [
        ("Linux", linux(140 * MIB, &["-b", "4096"])),
        ("blocchi piccoli", linux(40 * MIB, &["-b", "1024"])),
        (
            "ext3",
            linux(140 * MIB, &["-b", "4096", "-O", "^extent,^64bit"]),
        ),
        // Nessuna somma: ogni danno va riconosciuto dal contenuto.
        (
            "senza somme",
            linux(40 * MIB, &["-b", "1024", "-O", "^metadata_csum,^uninit_bg"]),
        ),
        ("NOVA", nova(140 * MIB)),
    ]
}

fn report(data: &[u8]) -> Result<Report, Error> {
    let mut disk = Memory::new(data.to_vec());
    let report = examine(&mut disk);
    assert_eq!(disk.writes.get(), 0, "l'esame ha scritto");
    report
}

#[test]
fn intact_disks_are_clean() {
    for (name, data) in disks() {
        assert_eq!(report(&data).unwrap().problems(), [], "{name}");
        let (is_clean, text) = e2fsck(&data);
        assert!(is_clean, "{name}: {text}");
    }
}

/// Ripara e controlla che non resti nulla, che `e2fsck` sia d'accordo e che ogni file ci sia ancora. Restituisce ciò
/// che è stato trovato e il disco riparato.
fn repaired(name: &str, damaged: &[u8]) -> (Report, Vec<u8>) {
    let disk = Memory::new(damaged.to_vec());
    let outcome = repair(&mut disk.clone(), now).unwrap();
    assert!(!outcome.found.is_clean(), "{name}: danno non trovato");
    assert!(outcome.left.is_clean(), "{name}: {outcome:?}");
    let data = disk.copy();
    let (is_clean, text) = e2fsck(&data);
    assert!(is_clean, "{name}: {text}");
    (outcome.found, data)
}

fn field(data: &[u8], at: usize) -> usize {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize
}

#[test]
fn structures_come_back_from_their_copies() {
    for (name, data) in disks() {
        let before = contents(&data);
        let size = 1024 << field(&data, 1024 + 0x18);
        let groups = (1024 / size + 1) * size;
        let mut damages = vec![
            (Problem::Description, 1024, 1024),
            (Problem::Group(0), groups, size),
        ];
        // Le mappe non hanno una copia: si ricavano da ciò che è in uso.
        for map in [0, 4] {
            damages.push((Problem::Map(0), field(&data, groups + map) * size, size));
        }
        for (problem, start, length) in damages {
            for value in [0, 0xff] {
                let mut damaged = data.clone();
                damaged[start..start + length].fill(value);
                let (found, after) = repaired(name, &damaged);
                assert!(found.problems().contains(&problem), "{name}: {found:?}");
                assert_eq!(contents(&after), before, "{name}, {problem:?}");
            }
        }
    }
}

#[test]
fn files_without_a_name_go_to_lost_and_found() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let before = contents(&data);
    // Un file, una cartella con il suo contenuto, un file con un altro nome e, alla fine, la cartella di destinazione.
    for (commands, lost) in [
        (&["unlink /uno/due/file4"][..], 1),
        (&["unlink /uno"], 8),
        (&["unlink /uno/due/file3"], 0),
        (&["rmdir /lost+found", "unlink /uno/due"], 5),
    ] {
        let damaged = commands
            .iter()
            .fold(data.clone(), |data, command| debugfs(&data, command));
        let (_, after) = repaired(commands[0], &damaged);
        let after = contents(&after);
        let found: Vec<_> = (after.iter())
            .filter(|(path, _)| path.starts_with("/lost+found/#"))
            .collect();
        assert_eq!(found.len(), lost, "{commands:?}");
        for (path, data) in &found {
            assert!(before.iter().any(|(_, before)| before == data), "{path}");
        }
        let missing = before.len() - after.len();
        assert_eq!(missing, usize::from(lost == 0), "{commands:?}");
    }
}

#[test]
fn wrong_links_are_corrected() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    for path in ["/uno/due/file3", "/uno", "/"] {
        let damaged = debugfs(&data, &format!("sif {path} links_count 9"));
        let (found, after) = repaired(path, &damaged);
        assert!(matches!(found.problems(), [Problem::Links(_)]), "{found:?}");
        assert_eq!(contents(&after), contents(&data));
    }
}

/// Finché non si sa quali blocchi occupa un file, nessuno può dire quali sono liberi.
#[test]
fn nothing_changes_if_something_would_be_lost() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    for (command, is_file) in [
        ("sif /uno/due/file4 block[0] 0", true),
        ("clri /uno/due/file4", false),
        ("sif /uno mode 0", true),
    ] {
        let mut damaged = debugfs(&data, command);
        // Anche ciò che da solo si correggerebbe resta com'è.
        let groups = field(&damaged, 2048) * 1024;
        damaged[groups] = 0;
        let disk = Memory::new(damaged.clone());
        let outcome = repair(&mut disk.clone(), now).unwrap();
        assert!(!outcome.left.is_repairable(), "{command}: {outcome:?}");
        let has_file = |problem: &Problem| matches!(problem, Problem::File(_));
        assert_eq!(
            outcome.left.problems().iter().any(has_file),
            is_file,
            "{command}"
        );
        assert_eq!(disk.writes.get(), 0, "{command}");
    }
}

/// Ciò che si perderebbe, senza scrivere nulla.
fn lost(data: &[u8]) -> Losses {
    let mut disk = Memory::new(data.to_vec());
    let found = losses(&mut disk, now).unwrap();
    assert_eq!(disk.writes.get(), 0, "l'elenco ha scritto");
    found
}

fn paths(paths: &[&str]) -> Vec<Path> {
    let path = |path: &&str| Path {
        bytes: path.as_bytes().to_vec(),
        is_whole: path.starts_with('/'),
    };
    paths.iter().map(path).collect()
}

/// L'unica perdita, con i suoi percorsi.
fn only_loss(data: &[u8], expected: &[&str]) -> Loss {
    let found = lost(data);
    let [loss] = &found.list[..] else {
        panic!("{expected:?}: {found:?}");
    };
    assert!(!found.is_partial);
    let mut names = loss.paths.clone();
    names.sort();
    assert_eq!(names, paths(expected));
    loss.clone()
}

#[test]
fn nothing_is_lost_from_an_intact_disk() {
    for (name, data) in disks() {
        assert_eq!(lost(&data), Losses::default(), "{name}");
    }
}

#[test]
fn a_damaged_file_says_what_can_still_be_read() {
    let extents = linux(40 * MIB, &["-b", "1024"]);
    let blocks = linux(140 * MIB, &["-b", "4096", "-O", "^extent,^64bit"]);
    for (data, path, command, names, size, readable) in [
        (
            &extents,
            "/uno/due/file4",
            "block[0] 0",
            &["/uno/due/file4"][..],
            900_000,
            0,
        ),
        // Restano i primi 12 blocchi, indicati nella descrizione.
        (
            &blocks,
            "/uno/due/file4",
            "block[IND] 0x7fffffff",
            &["/uno/due/file4"],
            900_000,
            12 * 4096,
        ),
        // Manca un blocco solo, in mezzo.
        (
            &blocks,
            "/uno/due/file3",
            "block[2] 0x7fffffff",
            &["/uno/altro nome", "/uno/due/file3"],
            70_000,
            70_000 - 4096,
        ),
    ] {
        let damaged = debugfs(data, &format!("sif {path} {command}"));
        let loss = only_loss(&damaged, names);
        assert_eq!(loss.kind, Some(Kind::File));
        let expected = Damage::Content {
            size: Some(size),
            readable,
        };
        assert_eq!(loss.damage, expected, "{path} {command}");
    }
}

#[test]
fn files_that_share_blocks_are_named_together() {
    let data = linux(140 * MIB, &["-b", "4096", "-O", "^extent,^64bit"]);
    let block = block_of(&data, "/uno/due/file4", 100);
    let damaged = debugfs(&data, &format!("sif /uno/due/file2 block[0] {block}"));
    let found = lost(&damaged);
    // Si segnala chi viene dopo nella tabella, che non è per forza quello sbagliato.
    let [
        Loss {
            paths: own,
            damage: Damage::Shared { with, .. },
            ..
        },
    ] = &found.list[..]
    else {
        panic!("{found:?}");
    };
    let mut both = [own.clone(), with.clone()].concat();
    both.sort();
    assert_eq!(both, paths(&["/uno/due/file2", "/uno/due/file4"]));
}

#[test]
fn a_missing_file_leaves_only_its_name() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let loss = only_loss(&debugfs(&data, "clri /uno/due/file4"), &["/uno/due/file4"]);
    assert_eq!((loss.kind, loss.damage), (None, Damage::Name));
}

#[test]
fn a_damaged_folder_says_how_many_names_are_left() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let mut damaged = data.clone();
    let start = block_of(&data, "/uno/due", 0) * 1024;
    let is_name = |at: &usize| damaged[*at..].starts_with(b"file3");
    let name = (start..start + 1024).find(is_name).unwrap();
    let block = &data[start..name];
    let before = block
        .windows(5)
        .filter(|name| name.starts_with(b"file"))
        .count();
    let has_folder = block.windows(3).any(|name| name == b"tre");
    // Lo spazio di un elemento, sempre multiplo di quattro.
    damaged[name - 4] = 1;
    let loss = only_loss(&damaged, &["/uno/due"]);
    let names = before as u32 + u32::from(has_folder);
    assert_eq!(loss.damage, Damage::Folder { names });
    assert_eq!(loss.kind, Some(Kind::Directory));
}

#[test]
fn damaged_attributes_name_their_file() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let long = [b'x'; 64];
    let value = data.windows(64).position(|part| part == long).unwrap();
    let mut damaged = data.clone();
    damaged[value / 1024 * 1024 + 32 + 4] = 1;
    let loss = only_loss(&damaged, &["/uno/due/file2"]);
    assert_eq!(loss.damage, Damage::Attributes);
}

#[test]
fn a_path_starts_where_the_folders_are_lost() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let damaged = debugfs(&data, "sif /uno/due/file4 block[0] 0");
    only_loss(&debugfs(&damaged, "unlink /uno"), &["due/file4"]);
}

/// Il registro si completa solo in memoria.
#[test]
fn losses_are_known_even_with_pending_changes() {
    let name = "un file con un nome piuttosto lungo 3";
    let path = format!("/cartella/{name}");
    let data = debugfs(&nova(140 * MIB), &format!("sif \"{path}\" block[0] 0"));
    let mut pending = 0;
    for limit in (5..200).step_by(35) {
        let mut disk = Memory::new(data.clone());
        disk.limit = limit;
        if let Ok(mut volume) = Ext4FileSystem::mount(disk.clone(), now) {
            let root = volume.root();
            for index in 0..60 {
                let name = format!("nuovo {index}");
                let name = Name::new(name.as_bytes()).unwrap();
                let created = volume.create(root, name, Kind::File);
                if created.and_then(|_| volume.sync()).is_err() {
                    break;
                }
            }
        }
        let interrupted = disk.copy();
        let is_pending = report(&interrupted).unwrap().problems() == [Problem::Pending];
        pending += usize::from(is_pending);
        only_loss(&interrupted, &[&path]);
    }
    assert!(pending > 1, "{pending}");
}

#[test]
fn an_interrupted_use_is_completed_first() {
    let data = nova(140 * MIB);
    let before = contents(&data);
    let mut pending = 0;
    for limit in (5..400).step_by(35) {
        let mut disk = Memory::new(data.clone());
        disk.limit = limit;
        let mut volume = Ext4FileSystem::mount(disk.clone(), now);
        for index in 0..60 {
            let Ok(volume) = &mut volume else { break };
            let name = format!("nuovo {index}");
            let root = volume.root();
            let written = volume
                .create(root, Name::new(name.as_bytes()).unwrap(), Kind::File)
                .and_then(|file| volume.write(file.node, 0, &[7; 9000]))
                .and_then(|()| volume.sync());
            if written.is_err() {
                break;
            }
        }
        let interrupted = disk.copy();
        if report(&interrupted).unwrap().is_clean() {
            continue;
        }
        pending += 1;
        // Se si perde anche la descrizione, la sua copia non sa che ci sono modifiche in sospeso.
        for is_damaged in [false, true] {
            let mut damaged = interrupted.clone();
            if is_damaged {
                damaged[1024..2048].fill(0);
            }
            let (found, after) = repaired("interruzione", &damaged);
            assert!(found.problems().contains(&Problem::Pending), "{found:?}");
            let after = contents(&after);
            let is_present = |file: &(String, Vec<u8>)| after.contains(file);
            assert!(before.iter().all(is_present));
        }
    }
    assert!(pending > 5, "{pending}");
}

#[test]
fn an_interrupted_repair_can_be_repeated() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let mut damaged = debugfs(&data, "unlink /uno/due");
    damaged = debugfs(&damaged, "sif /uno links_count 9");
    let map = field(&damaged, 2048) * 1024;
    damaged[map..map + 1024].fill(0);
    damaged[1024..2048].fill(0);
    let disk = Memory::new(damaged.clone());
    repair(&mut disk.clone(), now).unwrap();
    let writes = disk.writes.get();
    let after = contents(&disk.copy());
    for limit in 0..writes {
        let mut disk = Memory::new(damaged.clone());
        disk.limit = limit;
        assert_eq!(repair(&mut disk, now), Err(Error::Disk));
        let (_, repaired) = repaired(&format!("scrittura {limit}"), &disk.copy());
        assert_eq!(contents(&repaired), after, "scrittura {limit}");
    }
}

#[test]
fn other_disks_are_refused() {
    let mut empty = Memory::new(vec![0; 8 * MIB]);
    assert_eq!(examine(&mut empty), Err(Error::Damaged));
    let large = linux(40 * MIB, &["-b", "1024", "-O", "bigalloc"]);
    assert_eq!(report(&large), Err(Error::Unsupported));
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit
    }
}

/// Blocchi con le strutture del filesystem: descrizioni, mappe, tabelle, cartelle ed extent.
fn structures(data: &[u8]) -> Vec<Vec<usize>> {
    let field = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
    let size = 1024 << field(1024 + 0x18);
    let groups = field(1024 + 4).div_ceil(field(1024 + 0x20));
    let start = (1024 / size + 1) * size;
    let long = field(1024 + 0x60) & 0x80 != 0;
    let mut found = vec![
        vec![1024 / size * size],
        vec![start],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    ];
    for group in 0..groups {
        let group = start + group * if long { 64 } else { 32 };
        found[2].extend([field(group) * size, field(group + 4) * size]);
        let table = field(group + 8) * size;
        let is_used = |block: &usize| data[*block..*block + size].iter().any(|byte| *byte != 0);
        found[3].extend((0..64).map(|index| table + index * size).filter(is_used));
    }
    let is_directory = |block: &usize| {
        let block = &data[*block..*block + size];
        block[size - 5] == 0xde || block[..2] == [0x0a, 0xf3] || block[4..9] == [12, 0, 1, 2, b'.']
    };
    found[4].extend(
        (0..data.len() / size)
            .map(|index| index * size)
            .filter(is_directory),
    );
    found
}

/// Danni a caso nelle strutture. `GIRI` cambia il numero di prove per disco.
#[test]
fn random_damage() {
    let rounds = std::env::var("GIRI").map_or(12, |rounds| rounds.parse().unwrap());
    let disks = disks();
    std::thread::scope(|scope| {
        for (name, data) in &disks {
            scope.spawn(move || {
                let mut places = structures(data);
                if *name == "senza somme" {
                    // Nella descrizione ci sono valori che solo una somma può dire sbagliati.
                    places.remove(0);
                }
                for seed in 1..=rounds {
                    damage_at_random(name, data, &places, seed);
                }
            });
        }
    });
}

fn damage_at_random(name: &str, data: &[u8], places: &[Vec<usize>], seed: u64) {
    let size = 1024 << field(data, 1024 + 0x18);
    let mut random = Random(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(seed));
    let mut damaged = data.to_vec();
    let mut what = format!("{name}, {seed}:");
    for _ in 0..=random.below(3) {
        let list = &places[random.below(places.len())];
        let start = list[random.below(list.len())];
        // Di solito un byte in uso.
        let mut offsets = (0..200).map(|_| start + random.below(size));
        let at = offsets.find(|at| damaged[*at] != 0).unwrap_or(start);
        damaged[at] = random.below(256) as u8;
        what += &format!(" {at:#x}={:#x}", damaged[at]);
    }

    let Ok(found) = report(&damaged) else {
        return;
    };
    // Al contrario, `e2fsck` perdona qualche somma sbagliata.
    let (is_clean, text) = e2fsck(&damaged);
    assert!(
        is_clean || !found.is_clean(),
        "danno non visto, {what}\n{text}"
    );

    let list = lost(&damaged);
    assert_eq!(
        list.list.is_empty(),
        found.is_repairable(),
        "{what}: {found:?}"
    );
    rescue::check(&what, data, &damaged);
    let disk = Memory::new(damaged);
    let outcome = repair(&mut disk.clone(), now).unwrap();
    assert_eq!(outcome.found, found, "{what}");
    if !found.is_repairable() {
        assert_eq!(disk.writes.get(), 0, "{what}");
        eliminate::check(&what, data, &disk.copy());
        return;
    }
    assert!(outcome.left.is_clean(), "{what}: {outcome:?}");
    let after = disk.copy();
    let (is_clean, text) = e2fsck(&after);
    assert!(
        is_clean,
        "riparazione sbagliata, {what}: {outcome:?}\n{text}"
    );
    assert_eq!(contents(&after).len(), contents(data).len(), "{what}");
}
