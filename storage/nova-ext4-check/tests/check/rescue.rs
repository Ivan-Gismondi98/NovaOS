//! Copia su un altro disco di ciò che si legge ancora.

use std::collections::BTreeMap;

use nova_ext4_check::{
    CONTENT, Damage, Error, Fate, Item, NAMELESS, REPORT, Rescued, rescue, rescue_folder,
};
use nova_fat::FatFileSystem;
use nova_filesystem::Ext4FileSystem;
use nova_vfs::{FileSystem, Kind, Name, SECTOR};

use crate::disk::{Memory, block_of, contents, contents_of, debugfs, linux, nova, now};
use crate::{MIB, disks, lost};

type Files = BTreeMap<String, Vec<u8>>;

fn exfat(length: usize) -> FatFileSystem<Memory> {
    let disk = nova_fat::format_exfat(Memory::new(vec![0; length]), 1, "").unwrap();
    FatFileSystem::mount_to_change(disk, now).unwrap()
}

/// Recupera un disco, che non deve cambiare. Restituisce il rapporto e i file copiati.
fn rescued(disk: &Memory, target: &mut dyn FileSystem) -> (Rescued, Files) {
    let folder = target.root();
    let mut shown = 0;
    let mut show = |count| shown += count;
    let result = rescue(&mut disk.clone(), (target, folder), now, &mut show).unwrap();
    assert_eq!(disk.writes.get(), 0, "il recupero ha scritto sul disco");
    assert!(shown >= result.bytes);
    let mut files: Files = contents_of(target).into_iter().collect();
    let report = files.remove(&format!("/{REPORT}")).unwrap();
    assert_eq!(report, result.to_string().as_bytes());
    assert!(result.is_report_saved);
    (result, files)
}

fn rescued_from(data: &[u8]) -> (Rescued, Files) {
    rescued(&Memory::new(data.to_vec()), &mut exfat(64 * MIB))
}

/// File originali, senza i collegamenti, come si trovano dopo la copia.
fn expected(data: &[u8]) -> Files {
    let files = contents(data).into_iter();
    let files = files.filter(|(path, _)| !matches!(&path[..], "/uno/breve" | "/uno/lungo"));
    files
        .map(|(path, data)| (format!("/{CONTENT}{path}"), data))
        .collect()
}

fn is_link(item: &Item) -> bool {
    matches!(item.fate, Fate::Link(_))
}

fn others(result: &Rescued) -> Vec<(String, Fate)> {
    let items = result.items.iter().filter(|item| !is_link(item));
    let path = |item: &Item| String::from_utf8_lossy(&item.path).into_owned();
    items.map(|item| (path(item), item.fate.clone())).collect()
}

/// Il resto non compare nemmeno tra ciò che ha perso il nome.
#[test]
fn one_folder_can_be_copied_alone() {
    let data = linux(140 * MIB, &["-b", "4096"]);
    let mut target = exfat(64 * MIB);
    let folder = target.root();
    let mut disk = Memory::new(data.clone());
    let to = (&mut target as &mut dyn FileSystem, folder);
    let result = rescue_folder(&mut disk, b"molti", to, now, &mut |_| ()).unwrap();
    assert_eq!((result.items, result.nameless), (Vec::new(), 0));
    let mut expected = expected(&data);
    expected.retain(|path, _| path.starts_with(&format!("/{CONTENT}/molti/")));
    assert!(!expected.is_empty());
    let mut files: Files = contents_of(&mut target).into_iter().collect();
    assert!(files.remove(&format!("/{REPORT}")).is_some());
    assert!(files == expected);
}

#[test]
fn an_intact_disk_is_copied_whole() {
    for (name, data) in disks() {
        let expected = expected(&data);
        let bytes = expected.values().map(|data| data.len() as u64).sum::<u64>();
        let disk = Memory::new(vec![0; 100 * MIB]);
        nova_filesystem::format(disk.clone(), now).unwrap();
        let mut ext4 = Ext4FileSystem::mount(disk, now).unwrap();
        for target in [&mut ext4 as &mut dyn FileSystem, &mut exfat(64 * MIB)] {
            let (result, files) = rescued(&Memory::new(data.clone()), target);
            assert!(files == expected, "{name}");
            assert_eq!(others(&result), [], "{name}");
            assert_eq!(result.files, expected.len() as u64, "{name}");
            assert_eq!((result.bytes, result.nameless), (bytes, 0), "{name}");
            assert!(result.is_current, "{name}");
            let links: Vec<_> = (result.items.iter())
                .map(|item| (&item.path[..], item.fate.clone()))
                .collect();
            if name != "NOVA" {
                let long = "lungo/".repeat(30).into_bytes();
                assert_eq!(links.len(), 2);
                assert!(links.contains(&(b"/uno/breve", Fate::Link(b"due/file1".to_vec()))));
                assert!(links.contains(&(b"/uno/lungo", Fate::Link(long))));
            }
        }
    }
}

/// Ciò che si copia è ciò che l'elenco delle perdite dichiara leggibile.
#[test]
fn readable_parts_of_a_file_are_copied() {
    let data = linux(140 * MIB, &["-b", "4096", "-O", "^extent,^64bit"]);
    let damaged = debugfs(&data, "sif /uno/due/file4 block[IND] 0x7fffffff");
    let Damage::Content { size, readable } = lost(&damaged).list[0].damage else {
        panic!("danno diverso");
    };
    let (result, files) = rescued_from(&damaged);
    let path = "/uno/due/file4".to_owned();
    let fate = Fate::Damaged {
        size,
        copied: readable,
    };
    assert_eq!(others(&result), [(path.clone(), fate)]);
    let mut expected = expected(&data);
    let file = expected.get_mut(&format!("/{CONTENT}{path}")).unwrap();
    // I primi dodici blocchi sono indicati uno per uno, gli altri si perdono.
    assert_eq!(readable, 12 * 4096);
    file[12 * 4096..].fill(0);
    assert!(files == expected);
}

#[test]
fn faulty_sectors_do_not_stop_the_copy() {
    let data = linux(140 * MIB, &["-b", "4096"]);
    let mut disk = Memory::new(data.clone());
    let start = block_of(&data, "/uno/due/file4", 100) * 4096 / SECTOR;
    disk.faulty = start as u64 + 3..start as u64 + 5;
    let (result, files) = rescued(&disk, &mut exfat(64 * MIB));
    let path = "/uno/due/file4".to_owned();
    let fate = Fate::Damaged {
        size: Some(900_000),
        copied: 900_000 - 1024,
    };
    assert_eq!(others(&result), [(path.clone(), fate)]);
    let mut expected = expected(&data);
    let file = expected.get_mut(&format!("/{CONTENT}{path}")).unwrap();
    file[100 * 4096 + 3 * SECTOR..][..1024].fill(0);
    assert!(files == expected);

    // Una cartella illeggibile: i suoi file restano, senza nome.
    let start = block_of(&data, "/uno/due", 0) * 4096 / SECTOR;
    disk.faulty = start as u64..start as u64 + 1;
    let (result, files) = rescued(&disk, &mut exfat(64 * MIB));
    assert!(others(&result).contains(&("/uno/due".into(), Fate::Folder)));
    // I quattro file con un solo nome, e la cartella.
    assert_eq!(result.nameless, 5);
    let folder = format!("/{NAMELESS}/#");
    for (path, data) in expected_in(&data, "/uno/due/file") {
        let is_copied = |(found, copy): (&String, &Vec<u8>)| {
            (found.starts_with(&folder) || found.ends_with("altro nome")) && *copy == data
        };
        assert!(files.iter().any(is_copied), "{path}");
    }
}

fn expected_in(data: &[u8], start: &str) -> Files {
    let mut files = expected(data);
    files.retain(|path, _| path.contains(start));
    files
}

#[test]
fn a_lost_folder_keeps_its_content() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let (result, files) = rescued_from(&debugfs(&data, "unlink /uno"));
    assert_eq!((result.nameless, others(&result)), (1, Vec::new()));
    let folder = format!("/{NAMELESS}/#");
    let found = files.iter().filter(|(path, _)| path.starts_with(&folder));
    let found: Files = found
        .map(|(path, data)| {
            let (_, rest) = path[folder.len()..].split_once('/').unwrap();
            (format!("/{CONTENT}/uno/{rest}"), data.clone())
        })
        .collect();
    assert!(found == expected_in(&data, "/uno/"));
    assert_eq!(files.len(), expected(&data).len());
}

#[test]
fn a_name_without_a_file_is_reported() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let (result, files) = rescued_from(&debugfs(&data, "clri /uno/due/file4"));
    assert_eq!(others(&result), [("/uno/due/file4".into(), Fate::Missing)]);
    assert_eq!(files.len(), expected(&data).len() - 1);
}

/// Una cartella che contiene quella in cui si trova non porta in tondo.
#[test]
fn a_circle_of_folders_ends() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let data = debugfs(&data, "ln /uno /uno/due/tre/giro");
    let data = debugfs(&data, "unlink /uno");
    let (result, files) = rescued_from(&data);
    assert_eq!(
        files.len(),
        expected(&linux(40 * MIB, &["-b", "1024"])).len()
    );
    assert_eq!(result.nameless, 1);
    let is_circle = |(_, fate): &(String, Fate)| *fate == Fate::Missing;
    assert_eq!(
        others(&result)
            .iter()
            .filter(|item| is_circle(item))
            .count(),
        1
    );
}

#[test]
fn names_adapt_to_the_target() {
    let disk = Memory::new(vec![0; 40 * MIB]);
    nova_filesystem::format(disk.clone(), now).unwrap();
    let mut volume = Ext4FileSystem::mount(disk.clone(), now).unwrap();
    let root = volume.root();
    let names = [&b"Nota.txt"[..], b"nota.txt", b"ore 10:30", b"caff\xe8"];
    for name in names {
        let name = Name::new(name).unwrap();
        let file = volume.create(root, name, Kind::File).unwrap().node;
        volume.write(file, 0, name.bytes()).unwrap();
    }
    volume.unmount().unwrap();
    let (result, files) = rescued_from(&disk.copy());
    let mut renamed: Vec<_> = (result.items.iter())
        .map(|item| match &item.fate {
            Fate::Renamed(name) => (item.path[1..].to_vec(), name.clone()),
            fate => panic!("{fate:?}"),
        })
        .collect();
    renamed.sort();
    for (original, new) in &renamed {
        assert_eq!(files[&format!("/{CONTENT}/{new}")], *original);
    }
    let renamed: Vec<_> = renamed.into_iter().map(|(_, new)| new).collect();
    assert_eq!(renamed.len(), 3);
    assert!(renamed.contains(&"ore 10_30".to_owned()));
    assert!(renamed.contains(&"caff_".to_owned()));
    assert!(renamed.iter().any(|name| name.ends_with("ota (2).txt")));
}

/// Un file che non entra non impedisce di copiare gli altri, e non resta a metà.
#[test]
fn a_full_target_is_reported() {
    let data = linux(140 * MIB, &["-b", "4096"]);
    let mut target = exfat(64 * MIB);
    let root = target.root();
    let name = Name::new(b"occupato").unwrap();
    let file = target.create(root, name, Kind::File).unwrap().node;
    let free = target.space().free;
    target.set_length(file, free - MIB as u64).unwrap();
    let mut expected = expected(&data);
    let used = expected.len();

    let name = Name::new(b"recupero").unwrap();
    let folder = target.create(root, name, Kind::Directory).unwrap().node;
    let mut disk = Memory::new(data.clone());
    let result = rescue(&mut disk, (&mut target, folder), now, &mut |_| ()).unwrap();
    let refused = others(&result);
    assert!(!refused.is_empty());
    for (path, fate) in &refused {
        assert_eq!(*fate, Fate::Refused(nova_vfs::Error::Full), "{path}");
        assert!(expected.remove(&format!("/{CONTENT}{path}")).is_some());
    }
    assert_eq!(result.files as usize + refused.len(), used);
    for (path, data) in contents_of(&mut target) {
        if let Some(path) = path.strip_prefix("/recupero")
            && path != format!("/{REPORT}")
        {
            assert!(expected.get(path) == Some(&data), "{path}");
        }
    }
}

#[test]
fn a_target_that_stops_is_an_error() {
    let data = nova(140 * MIB);
    let mut disk = nova_fat::format_exfat(Memory::new(vec![0; 16 * MIB]), 1, "").unwrap();
    disk.limit = disk.writes.get() + 200;
    let mut target = FatFileSystem::mount_to_change(disk, now).unwrap();
    let folder = target.root();
    let mut source = Memory::new(data);
    let result = rescue(&mut source, (&mut target, folder), now, &mut |_| ());
    assert_eq!(result, Err(Error::Target(nova_vfs::Error::Device)));
    assert_eq!(source.writes.get(), 0);
}

/// Dopo un danno qualsiasi, ogni file è uguale all'originale oppure compare nel rapporto.
pub(crate) fn check(what: &str, data: &[u8], damaged: &[u8]) {
    let (result, files) = rescued_from(damaged);
    let is_noted = |path: &str| {
        result.items.iter().any(|item| {
            let noted = String::from_utf8_lossy(&item.path);
            let noted = noted.trim_end_matches('/');
            path == noted || path.starts_with(&format!("{noted}/"))
        })
    };
    for (path, content) in expected(data) {
        let original = path.strip_prefix(&format!("/{CONTENT}")).unwrap();
        if files.get(&path) == Some(&content) || is_noted(original) {
            continue;
        }
        // Il contenuto non ha somme: se il danno è caduto lì, nessuno può accorgersene.
        let is_same = |copy: &Vec<u8>| {
            let different = copy.iter().zip(&content).filter(|(a, b)| a != b);
            copy.len() == content.len() && different.count() <= 3
        };
        let is_nameless = (files.iter())
            .any(|(path, copy)| path.starts_with(&format!("/{NAMELESS}/")) && is_same(copy));
        assert!(
            is_nameless || files.get(&path).is_some_and(is_same),
            "{what}: {original} manca, {result}"
        );
    }
}
