//! Filesystem ingranditi, giudicati da `e2fsck`.

use nova_ext4_check::{Error, examine, plan_growth, repair};
use nova_filesystem::Ext4FileSystem;
use nova_vfs::{FileSystem, Kind, Name};

use crate::MIB;
use crate::disk::{Image, Memory, contents, e2fsck, linux, nova, now};

/// Lo stesso disco, più lungo. In fondo resta ciò che c'era prima.
fn longer(data: &[u8], length: usize) -> Memory {
    let mut data = data.to_vec();
    data.resize(length, 0xa5);
    Memory::new(data)
}

/// Ingrandisce il filesystem, controlla che contenga gli stessi file e che si possa riempire. Restituisce i byte
/// aggiunti.
fn grown(name: &str, data: &[u8], length: usize) -> (u64, Vec<u8>) {
    let disk = longer(data, length);
    let growth = plan_growth(&mut disk.clone()).unwrap().unwrap();
    assert_eq!(disk.writes.get(), 0, "{name}: l'esame ha scritto");
    let added = growth.added();
    growth.apply(&mut disk.clone()).unwrap();
    let after = disk.copy();
    let (is_clean, text) = e2fsck(&after);
    assert!(is_clean, "{name}: {text}");
    let report = examine(&mut disk.clone()).unwrap();
    assert!(report.is_clean(), "{name}: {report:?}");
    assert!(contents(&after) == contents(data), "{name}: file diversi");
    assert!(plan_growth(&mut disk.clone()).unwrap().is_none(), "{name}");
    (added, after)
}

/// Scrive file finché c'è posto, e controlla di nuovo.
fn fill(name: &str, data: &[u8], added: u64) {
    let before = contents(data);
    let disk = Memory::new(data.to_vec());
    let mut volume = Ext4FileSystem::mount(disk.clone(), now).unwrap();
    let root = volume.root();
    let folder = volume
        .create(root, Name::new(b"nuovi").unwrap(), Kind::Directory)
        .unwrap()
        .node;
    let content = vec![7; MIB];
    let mut written = 0_u64;
    for index in 0.. {
        let file = format!("{index}");
        let Ok(file) = volume.create(folder, Name::new(file.as_bytes()).unwrap(), Kind::File)
        else {
            break;
        };
        if volume.write(file.node, 0, &content).is_err() {
            break;
        }
        written += content.len() as u64;
    }
    volume.unmount().unwrap();
    // Il 5% resta all'amministratore, e una parte serve per i gruppi.
    assert!(written > added * 8 / 10, "{name}: scritti {written} byte");
    let after = disk.copy();
    let (is_clean, text) = e2fsck(&after);
    assert!(is_clean, "{name}: {text}");
    let after = contents(&after);
    assert!(before.iter().all(|file| after.contains(file)), "{name}");
}

#[test]
fn every_kind_of_filesystem_grows() {
    for (name, data) in super::disks() {
        let length = data.len();
        // Fino a metà di un gruppo, poi molti gruppi nuovi.
        let (added, middle) = grown(name, &data, length + 20 * MIB);
        assert!(added > 12 * MIB as u64, "{name}: {added}");
        let (added, after) = grown(name, &middle, length * 3 + MIB / 2);
        assert!(added > length as u64, "{name}: {added}");
        fill(name, &after, added);
    }
}

/// Un gruppo ogni 8 MiB, e 16 descrizioni in ogni blocco: ci si ferma a quelle che entrano.
#[test]
fn growth_stops_where_descriptions_do_not_fit() {
    let full = Memory::new(linux(100 * MIB, &["-b", "1024", "-O", "^resize_inode"]));
    let mut volume = Ext4FileSystem::mount(full.clone(), now).unwrap();
    let root = volume.root();
    let file = volume.create(root, Name::new(b"grande").unwrap(), Kind::File);
    let file = file.unwrap().node;
    for index in 0.. {
        if volume
            .write(file, index * MIB as u64, &vec![9; MIB])
            .is_err()
        {
            break;
        }
    }
    volume.unmount().unwrap();
    for (name, data, groups) in [
        // Dopo le descrizioni c'è un file, che non si sposta.
        ("pieno", full.copy(), 16),
        (
            "riservati",
            linux(100 * MIB, &["-b", "1024", "-E", "resize=200000"]),
            32,
        ),
    ] {
        let disk = longer(&data, 400 * MIB);
        let growth = plan_growth(&mut disk.clone()).unwrap().unwrap();
        assert_eq!(
            growth.added(),
            ((groups * 8 - 100) * MIB + 1024) as u64,
            "{name}"
        );
        growth.apply(&mut disk.clone()).unwrap();
        let after = disk.copy();
        let (is_clean, text) = e2fsck(&after);
        assert!(is_clean, "{name}: {text}");
        assert!(contents(&after) == contents(&data), "{name}");
        assert!(
            matches!(plan_growth(&mut disk.clone()), Err(Error::Full)),
            "{name}"
        );
    }
}

/// Le descrizioni dei gruppi non entrano più nel loro blocco: prima si spostano le strutture che le seguono.
#[test]
fn structures_make_room_for_more_groups() {
    const GIB: u64 = 1 << 30;
    for (name, options) in [
        ("NOVA", None),
        ("vicine", Some("^resize_inode")),
        ("nel proprio gruppo", Some("^resize_inode,^flex_bg")),
    ] {
        let image = Image::new(5 * GIB);
        if let Some(options) = options {
            image.make(options);
        } else {
            nova_filesystem::format(image.disk(), now).unwrap();
        }
        let mut volume = Ext4FileSystem::mount(image.disk(), now).unwrap();
        let root = volume.root();
        for index in 0..20_usize {
            let file = format!("file {index}");
            let file = Name::new(file.as_bytes()).unwrap();
            let file = volume.create(root, file, Kind::File).unwrap().node;
            volume
                .write(file, 0, &vec![index as u8; index * 9000])
                .unwrap();
        }
        volume.unmount().unwrap();
        let before = image.contents();

        image.resize(40 * GIB);
        let copy = image.copy();
        let report = examine(&mut image.disk()).unwrap();
        assert!(report.is_clean(), "{name}: {report:?}");
        let growth = plan_growth(&mut image.disk()).unwrap().unwrap();
        assert_eq!(growth.added(), 35 * GIB, "{name}");
        let mut disk = image.disk();
        growth.apply(&mut disk).unwrap();
        image.check(name);
        assert!(image.contents() == before, "{name}");
        assert!(plan_growth(&mut image.disk()).unwrap().is_none(), "{name}");

        // Interruzioni durante gli spostamenti, poi più rade.
        let writes = disk.writes.get();
        for limit in [
            1,
            2,
            3,
            200,
            516,
            517,
            1100,
            writes / 2,
            writes - 20,
            writes - 9,
            writes - 1,
        ]
        .into_iter()
        .filter(|limit| *limit < writes)
        {
            let image = copy.copy();
            let mut disk = image.disk();
            disk.limit = limit;
            let growth = plan_growth(&mut image.disk()).unwrap().unwrap();
            assert_eq!(growth.apply(&mut disk), Err(Error::Disk), "{name}, {limit}");
            let outcome = repair(&mut image.disk(), now).unwrap();
            assert!(outcome.left.is_clean(), "{name}, {limit}: {outcome:?}");
            assert!(image.contents() == before, "{name}, {limit}");
            if let Some(growth) = plan_growth(&mut image.disk()).unwrap() {
                growth.apply(&mut image.disk()).unwrap();
            }
            image.check(name);
            assert!(image.contents() == before, "{name}, {limit}");
        }
    }
}

#[test]
fn an_interrupted_growth_can_be_repeated() {
    for (name, data, length) in [
        ("Linux", linux(40 * MIB, &["-b", "1024"]), 70 * MIB),
        ("NOVA", nova(140 * MIB), 300 * MIB),
    ] {
        let before = contents(&data);
        let disk = longer(&data, length);
        let plan = |disk: &Memory| plan_growth(&mut disk.clone()).unwrap();
        plan(&disk).unwrap().apply(&mut disk.clone()).unwrap();
        let writes = disk.writes.get();
        // Le prime e le ultime una per una, le altre a passi.
        let limits = (0..writes).filter(|at| *at < 30 || *at + 60 > writes || at % 97 == 0);
        for limit in limits {
            let mut disk = longer(&data, length);
            disk.limit = limit;
            let result = plan(&disk).unwrap().apply(&mut disk.clone());
            assert_eq!(result, Err(Error::Disk), "{name}, {limit}");
            let disk = Memory::new(disk.copy());
            let outcome = repair(&mut disk.clone(), now).unwrap();
            assert!(outcome.left.is_clean(), "{name}, {limit}: {outcome:?}");
            assert!(contents(&disk.copy()) == before, "{name}, {limit}");
            if let Some(growth) = plan(&disk) {
                growth.apply(&mut disk.clone()).unwrap();
            }
            let (is_clean, text) = e2fsck(&disk.copy());
            assert!(is_clean, "{name}, {limit}: {text}");
            assert!(contents(&disk.copy()) == before, "{name}, {limit}");
        }
    }
}

#[test]
fn only_intact_filesystems_grow() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let mut damaged = longer(&data, 80 * MIB);
    // Il conteggio dei blocchi liberi di un gruppo.
    damaged.data.borrow_mut()[2048 + 0xc] ^= 1;
    assert!(matches!(plan_growth(&mut damaged), Err(Error::Unrepaired)));
    // Pochi blocchi in più non bastano per un altro gruppo, né per meno di un blocco.
    assert!(
        plan_growth(&mut longer(&data, 40 * MIB + 512))
            .unwrap()
            .is_none()
    );
    // Manca un blocco alla fine dell'ultimo gruppo, che si aggiunge.
    let growth = plan_growth(&mut longer(&data, 40 * MIB + 40 * 1024)).unwrap();
    assert_eq!(growth.unwrap().added(), 1024);
}
