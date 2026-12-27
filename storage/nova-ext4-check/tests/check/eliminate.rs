//! Eliminazione di ciò che è irrecuperabile, con una conferma per ogni file.

use nova_ext4_check::{Damage, Effect, Error, Loss, Operation, eliminate, losses, preview, repair};
use nova_filesystem::Ext4FileSystem;
use nova_vfs::{FileSystem, Kind, Name};

use crate::disk::{Memory, block_of, contents, debugfs, e2fsck, linux, nova, now};
use crate::{MIB, disks, lost};

type Files = Vec<(String, Vec<u8>)>;

/// Accetta una perdita alla volta, ripetendo sempre l'esame, poi ripara.
fn accept_all(what: &str, disk: &Memory) -> Result<Vec<Operation>, Error> {
    let mut operations = Vec::new();
    loop {
        let outcome = repair(&mut disk.clone(), now)?;
        if outcome.left.is_clean() {
            return Ok(operations);
        }
        let list = losses(&mut disk.clone(), now)?.list;
        let loss = list.into_iter().next();
        let loss = loss.unwrap_or_else(|| panic!("{what}: {:?}", outcome.left));
        let writes = disk.writes.get();
        let effect = preview(&mut disk.clone(), &loss, now)?;
        assert_eq!(disk.writes.get(), writes, "{what}: l'anteprima ha scritto");
        let operation = eliminate(&mut disk.clone(), loss.clone().confirm(), now)?;
        assert_eq!(
            (&operation.loss, operation.effect),
            (&loss, effect),
            "{what}"
        );
        assert_eq!(operation.date, now());
        operations.push(operation);
        assert!(operations.len() < 100, "{what}: senza fine, {operations:?}");
    }
}

fn accepted(what: &str, damaged: &[u8]) -> (Vec<Operation>, Files) {
    let disk = Memory::new(damaged.to_vec());
    let operations = accept_all(what, &disk).unwrap_or_else(|error| {
        panic!("{what}: {error:?}, {:?}", losses(&mut disk.clone(), now));
    });
    let after = disk.copy();
    let (is_clean, text) = e2fsck(&after);
    assert!(is_clean, "{what}: {operations:?}\n{text}");
    (operations, contents(&after))
}

fn effects(operations: &[Operation]) -> Vec<Effect> {
    operations
        .iter()
        .map(|operation| operation.effect)
        .collect()
}

fn file<'a>(files: &'a Files, path: &str) -> &'a [u8] {
    let found = files.iter().find(|(name, _)| name == path);
    &found.unwrap_or_else(|| panic!("{path} manca")).1
}

/// Tutto è come prima, tranne questi percorsi.
fn assert_same_except(before: &Files, after: &Files, changed: &[&str]) {
    for (path, data) in before {
        if !changed.contains(&&path[..]) {
            assert!(file(after, path) == data, "{path}");
        }
    }
}

#[test]
fn the_readable_part_of_a_file_stays() {
    let extents = linux(140 * MIB, &["-b", "4096"]);
    let blocks = linux(140 * MIB, &["-b", "4096", "-O", "^extent,^64bit"]);
    let path = "/uno/due/file4";
    for (data, command, readable) in [
        (&extents, "block[0] 0", 0),
        (&blocks, "block[IND] 0x7fffffff", 12 * 4096),
        (&blocks, "block[3] 0x7fffffff", 900_000 - 4096),
    ] {
        let damaged = debugfs(data, &format!("sif {path} {command}"));
        let (operations, after) = accepted(command, &damaged);
        let size = 900_000;
        assert_eq!(effects(&operations), [Effect::Kept { size, readable }]);
        let before = contents(data);
        assert_same_except(&before, &after, &[path]);
        let (old, new) = (file(&before, path), file(&after, path));
        assert_eq!(new.len(), old.len());
        for (index, (old, new)) in old.chunks(4096).zip(new.chunks(4096)).enumerate() {
            let is_lost = match command {
                "block[3] 0x7fffffff" => index == 3,
                "block[IND] 0x7fffffff" => index >= 12,
                _ => true,
            };
            assert!(if is_lost {
                new.iter().all(|byte| *byte == 0)
            } else {
                new == old
            });
        }
    }
}

#[test]
fn files_that_share_blocks_are_separated() {
    let data = linux(140 * MIB, &["-b", "4096", "-O", "^extent,^64bit"]);
    let block = block_of(&data, "/uno/due/file4", 100);
    let damaged = debugfs(&data, &format!("sif /uno/due/file3 block[2] {block}"));
    let (operations, after) = accepted("blocchi in comune", &damaged);
    assert_eq!(effects(&operations), [Effect::Separated]);
    let before = contents(&data);
    assert_same_except(&before, &after, &["/uno/due/file3", "/uno/altro nome"]);
    let other = file(&before, "/uno/due/file4");
    let mut expected = file(&before, "/uno/due/file3").to_vec();
    expected[2 * 4096..3 * 4096].copy_from_slice(&other[100 * 4096..101 * 4096]);
    assert!(file(&after, "/uno/due/file3") == expected);
}

#[test]
fn a_damaged_folder_keeps_its_readable_names() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let mut damaged = data.clone();
    let start = block_of(&data, "/uno/due", 0) * 1024;
    let is_name = |at: &usize| damaged[*at..].starts_with(b"file3");
    let name = (start..start + 1024).find(is_name).unwrap();
    damaged[name - 4] = 1;
    let Damage::Folder { names } = lost(&damaged).list[0].damage else {
        panic!("danno diverso");
    };
    let (operations, after) = accepted("cartella", &damaged);
    assert_eq!(effects(&operations), [Effect::Folder { names }]);
    // Ogni contenuto c'è ancora, con il suo nome oppure in `lost+found`.
    for (path, data) in contents(&data) {
        let is_kept = after.iter().any(|(name, content)| {
            *content == data && (*name == path || name.starts_with("/lost+found/#"))
        });
        assert!(is_kept || path == "/uno/due/file3", "{path}");
    }
}

#[test]
fn only_the_name_or_the_attributes_are_removed() {
    let data = linux(40 * MIB, &["-b", "1024"]);
    let path = "/uno/due/file4";
    let (operations, after) = accepted("nome", &debugfs(&data, &format!("clri {path}")));
    assert_eq!(effects(&operations), [Effect::Name]);
    let mut before = contents(&data);
    before.retain(|(name, _)| name != path);
    assert!(before == after);

    let long = [b'x'; 64];
    let value = data.windows(64).position(|part| part == long).unwrap();
    let mut damaged = data.clone();
    damaged[value / 1024 * 1024 + 8] = 9;
    let (operations, after) = accepted("attributi", &damaged);
    // È sbagliata solo l'intestazione: gli attributi si salvano.
    assert_eq!(
        effects(&operations),
        [Effect::Attributes { is_part_kept: true }]
    );
    assert!(contents(&data) == after);
    damaged[value + 100] = b'y';
    let (operations, after) = accepted("attributi", &damaged);
    assert_eq!(
        effects(&operations),
        [Effect::Attributes {
            is_part_kept: false
        }]
    );
    assert!(contents(&data) == after);
}

#[test]
fn a_damaged_journal_is_emptied() {
    for (name, data) in disks() {
        let mut damaged = data.clone();
        let start = data
            .windows(8)
            .step_by(1024)
            .position(|part| part == [0xc0, 0x3b, 0x39, 0x98, 0, 0, 0, 4]);
        damaged[start.unwrap() * 1024..][..64].fill(0xff);
        let (operations, after) = accepted(name, &damaged);
        assert_eq!(effects(&operations), [Effect::Journal], "{name}");
        assert!(contents(&data) == after, "{name}");
        // Il registro funziona di nuovo.
        let disk = Memory::new(damaged);
        accept_all(name, &disk).unwrap();
        let mut volume = Ext4FileSystem::mount(disk.clone(), now).unwrap();
        assert!(!volume.is_read_only());
        let root = volume.root();
        volume
            .create(root, Name::new(b"nuovo").unwrap(), Kind::File)
            .unwrap();
        volume.unmount().unwrap();
        let (is_clean, text) = e2fsck(&disk.copy());
        assert!(is_clean, "{name}: {text}");
    }
}

/// Un danno e la sua perdita.
fn one_loss() -> (Vec<u8>, Loss) {
    let data = nova(140 * MIB);
    let path = "/cartella/un file con un nome piuttosto lungo 3";
    let damaged = debugfs(&data, &format!("sif \"{path}\" block[0] 0"));
    let loss = lost(&damaged).list.remove(0);
    (damaged, loss)
}

#[test]
fn a_confirmation_is_only_for_what_was_shown() {
    let (damaged, loss) = one_loss();
    // Il file cambia dopo l'esame.
    let path = "/cartella/un file con un nome piuttosto lungo 3";
    let changed = Memory::new(debugfs(&damaged, &format!("sif \"{path}\" mtime 0x1234")));
    let result = eliminate(&mut changed.clone(), loss.clone().confirm(), now);
    assert_eq!(result, Err(Error::Changed));
    assert_eq!(changed.writes.get(), 0);

    // Una conferma già usata non vale per lo stesso file danneggiato di nuovo in un altro modo.
    let disk = Memory::new(damaged);
    eliminate(&mut disk.clone(), loss.clone().confirm(), now).unwrap();
    let writes = disk.writes.get();
    let again = eliminate(&mut disk.clone(), loss.confirm(), now);
    assert_eq!(again, Err(Error::Changed));
    assert_eq!(disk.writes.get(), writes);
}

/// Dopo un'interruzione a ogni scrittura si ricomincia, e si perde solo ciò che era stato accettato.
#[test]
fn an_interruption_loses_nothing_else() {
    let (damaged, loss) = one_loss();
    let blocks = linux(140 * MIB, &["-b", "4096", "-O", "^extent,^64bit"]);
    let shared = block_of(&blocks, "/uno/due/file4", 100);
    let mut cases = vec![(damaged, loss)];
    for command in [
        "sif /uno/due/file4 block[IND] 0x7fffffff".to_owned(),
        format!("sif /uno/due/file3 block[2] {shared}"),
        "sif /uno/due block[0] 0x7fffffff".to_owned(),
    ] {
        let damaged = debugfs(&blocks, &command);
        let loss = lost(&damaged).list.remove(0);
        cases.push((damaged, loss));
    }
    for (damaged, loss) in cases {
        let (_, expected) = accepted("senza interruzioni", &damaged);
        for limit in 0.. {
            let mut disk = Memory::new(damaged.clone());
            disk.limit = limit;
            let result = eliminate(&mut disk, loss.clone().confirm(), now);
            let what = format!("{:?}, {limit} scritture", loss.paths);
            let (_, after) = accepted(&what, &disk.copy());
            assert!(after == expected, "{what}");
            if result.is_ok() {
                assert!(limit > 1);
                break;
            }
            assert_eq!(result, Err(Error::Disk), "{what}");
        }
    }
}

/// Un file che sembra una cartella, o un dispositivo, conserva il suo contenuto.
#[test]
fn a_wrong_kind_does_not_lose_the_content() {
    for data in [linux(40 * MIB, &["-b", "1024"]), nova(140 * MIB)] {
        let before = contents(&data);
        let (path, _) = before.iter().rfind(|(_, data)| data.len() > 5000).unwrap();
        for mode in ["040644", "060644", "0120644"] {
            // `debugfs` ricalcola la somma: si cambia di nuovo un campo a mano.
            let damaged = debugfs(&data, &format!("sif \"{path}\" mode {mode}"));
            let damaged = without_sum(&data, &damaged);
            let (_, after) = accepted(mode, &damaged);
            assert!(file(&after, path) == file(&before, path), "{path} {mode}");
        }
    }
}

/// Il disco con la modifica, ma con la somma di prima.
fn without_sum(before: &[u8], after: &[u8]) -> Vec<u8> {
    let mut data = after.to_vec();
    let first = (0..data.len()).find(|at| before[*at] != after[*at] && *at > 2048);
    let inode = first.unwrap() / 256 * 256;
    data[inode + 0x7c..inode + 0x7e].copy_from_slice(&before[inode + 0x7c..inode + 0x7e]);
    data[inode + 0x82..inode + 0x84].copy_from_slice(&before[inode + 0x82..inode + 0x84]);
    data
}

/// Dopo un danno qualsiasi manca solo ciò che è stato accettato.
pub(crate) fn check(what: &str, data: &[u8], damaged: &[u8]) {
    let disk = Memory::new(damaged.to_vec());
    let operations = match accept_all(what, &disk) {
        Ok(operations) => operations,
        // Si rifiuta, ma non deve aver danneggiato altro.
        Err(Error::Unsupported) => {
            println!(
                "{what}: non eliminabile, {:?}",
                losses(&mut disk.clone(), now)
            );
            return;
        }
        Err(error) => panic!("{what}: {error:?}"),
    };
    let after = disk.copy();
    let (is_clean, text) = e2fsck(&after);
    assert!(is_clean, "{what}: {operations:?}\n{text}");
    let after = contents(&after);
    let is_accepted = |path: &str| {
        operations.iter().any(|operation| {
            let paths = operation.loss.paths.iter();
            let mut paths = paths.map(|path| String::from_utf8_lossy(&path.bytes));
            paths.any(|lost| path.starts_with(lost.trim_end_matches('/')))
        })
    };
    for (path, content) in contents(data) {
        // Il danno può essere nel contenuto, che non ha somme.
        let is_same = |copy: &Vec<u8>| {
            let different = copy.iter().zip(&content).filter(|(a, b)| a != b);
            copy.len() == content.len() && different.count() <= 3
        };
        let is_kept = after.iter().any(|(name, copy)| {
            (*name == path || name.starts_with("/lost+found/#")) && is_same(copy)
        });
        assert!(
            is_kept || is_accepted(&path),
            "{what}: {path} manca, {operations:?}"
        );
    }
}
