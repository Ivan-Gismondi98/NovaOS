use std::fs;

use nova_backup::{Existing, KEEP_FOR};
use nova_backup_control::{Outcome, Reply, Request};

use super::*;

const NOW: u64 = 1_800_000_000;
const DAY: u64 = 24 * 60 * 60;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nova-copie-{}-{name}", std::process::id()));
        fs::create_dir_all(path.join("disco")).unwrap();
        fs::create_dir_all(path.join("casa/documenti")).unwrap();
        fs::write(path.join("casa/documenti/lettera.txt"), "prima").unwrap();
        Self(path)
    }

    fn disk(&self) -> PathBuf {
        self.0.join("disco")
    }

    fn home(&self) -> PathBuf {
        self.0.join("casa")
    }

    fn left(&self, key: &Key, now: u64) -> Option<u64> {
        let (content, copies) = look(&self.disk(), Some(key)).unwrap();
        (content == Content::Own).then(|| time_left(&copies, now).as_secs())
    }

    fn back_up(&self, key: &Key, now: u64) -> Done {
        back_up(&self.disk(), &self.home(), key, now, &mut numbers(now)).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Numeri prevedibili, diversi a ogni `seed`.
fn numbers(seed: u64) -> impl FnMut(&mut [u8]) -> std::io::Result<()> {
    let mut next = seed | 1;
    move |bytes| {
        for byte in bytes {
            next = next
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(11);
            *byte = (next >> 33) as u8;
        }
        Ok(())
    }
}

#[test]
fn one_copy_a_day() {
    let folder = Folder::new("giorno");
    let (key, _) = create(&folder.disk(), &mut numbers(1)).unwrap();
    assert_eq!(folder.left(&key, NOW), Some(0));
    let done = folder.back_up(&key, NOW);
    assert_eq!((done.totals.files, done.expired), (1, 0));
    assert_eq!(folder.left(&key, NOW), Some(DAY));
    assert_eq!(folder.left(&key, NOW + DAY - 10), Some(10));
    assert_eq!(folder.left(&key, NOW + 2 * DAY), Some(0));
    // L'orologio era avanti: quella copia non impedisce le prossime.
    assert_eq!(folder.left(&key, NOW - DAY), Some(0));
}

#[test]
fn only_the_own_archive_is_used() {
    let folder = Folder::new("altri");
    let (key, _) = create(&folder.disk(), &mut numbers(1)).unwrap();
    let other = Folder::new("vuoto");
    assert_eq!(other.left(&key, NOW), None);
    assert_eq!(fs::read_dir(other.disk()).unwrap().count(), 0);
    let (stranger, _) = create(&other.disk(), &mut numbers(2)).unwrap();
    assert_eq!(other.left(&key, NOW), None);
    assert_eq!(folder.left(&stranger, NOW), None);
    let result = back_up(&other.disk(), &other.home(), &key, NOW, &mut numbers(3));
    assert!(matches!(result, Err(Error::Key)));
}

#[test]
fn old_copies_expire_after_a_new_one() {
    let folder = Folder::new("scadute");
    let (key, recovery) = create(&folder.disk(), &mut numbers(1)).unwrap();
    folder.back_up(&key, NOW);
    let letter = folder.home().join("documenti/lettera.txt");
    fs::write(&letter, "seconda").unwrap();
    folder.back_up(&key, NOW + DAY);
    let later = NOW + KEEP_FOR.as_secs() + DAY / 2;
    fs::write(&letter, "terza").unwrap();
    // Scade solo la prima. La seconda ha ancora mezza giornata.
    assert_eq!(folder.back_up(&key, later).expired, 1);

    let root = archive_folder(&folder.disk());
    let mut archive = Archive::open(&root, &recovery).unwrap();
    let copies = archive.copies().unwrap();
    assert_eq!(copies.len(), 2);
    assert!(archive.check().unwrap().files.is_empty());
    let target = folder.0.join("ripristino");
    let restored = archive.restore(copies[0].id, None, &target, Existing::Keep);
    assert_eq!(restored.unwrap().files, 1);
    let restored = target.join(HOME).join("documenti/lettera.txt");
    assert_eq!(fs::read_to_string(restored).unwrap(), "seconda");
}

#[test]
fn a_failure_is_reported_once_until_a_copy_succeeds() {
    let mut failures = Failures::default();
    assert!(failures.record(1));
    assert!(!failures.record(1));
    assert!(failures.record(2));
    failures.clear(&1);
    assert!(failures.record(1));
    assert!(!failures.record(2));
}

#[test]
fn the_passwords_come_back_beside_the_documents() {
    let folder = Folder::new("password");
    let (key, _) = create(&folder.disk(), &mut numbers(1)).unwrap();
    folder.back_up(&key, NOW);
    let private = folder.home().join("applicazioni/standard");
    fs::create_dir_all(private.join("rustyvault")).unwrap();
    fs::write(private.join("rustyvault/password.vault"), "cifrate").unwrap();
    fs::write(private.join("altro"), "resta nella copia").unwrap();
    folder.back_up(&key, NOW + DAY);
    let (_, copies) = look(&folder.disk(), Some(&key)).unwrap();

    let target = folder.0.join("ripristinati");
    fs::create_dir(&target).unwrap();
    for (name, time, files) in [("Prima", NOW, 1), ("Dopo", NOW + DAY, 2)] {
        let copy = copies.iter().find(|copy| copy.time == time).unwrap();
        let copy = CopyId::from_bytes(copy.id);
        let restored = restore(&folder.disk(), &key, copy, &target, name).unwrap();
        assert_eq!(restored.files, files);
        let found = fs::read_dir(target.join(name)).unwrap().count();
        assert_eq!(found, files as usize);
    }
    let passwords = target.join("Dopo/Password dalla copia.vault");
    assert_eq!(fs::read_to_string(passwords).unwrap(), "cifrate");
}

#[test]
fn one_file_comes_back_alone() {
    let folder = Folder::new("uno");
    let documents = folder.home().join("documenti");
    for name in ["Viaggi/Fiordi", "vuota", ".cestino"] {
        fs::create_dir_all(documents.join(name)).unwrap();
    }
    for (name, text) in [
        ("Viaggi/Fiordi/mappa.txt", "nord"),
        ("Viaggi/elenco.txt", "tenda"),
        ("Archivio.txt", "a"),
        (".cestino/vecchio.txt", "v"),
    ] {
        fs::write(documents.join(name), text).unwrap();
    }
    fs::write(folder.home().join("altro"), "di un'applicazione").unwrap();
    let (key, _) = create(&folder.disk(), &mut numbers(1)).unwrap();
    folder.back_up(&key, NOW);
    let (_, copies) = look(&folder.disk(), Some(&key)).unwrap();
    let copy = CopyId::from_bytes(copies[0].id);

    let listing = list(&folder.disk(), &key, copy).unwrap();
    let names = |folder: &str| -> Vec<&str> {
        let items = listing[folder].iter();
        items.map(|item| item.name.as_str()).collect()
    };
    assert_eq!(
        names(""),
        ["Viaggi", "vuota", "Archivio.txt", "lettera.txt"]
    );
    assert_eq!(names("Viaggi"), ["Fiordi", "elenco.txt"]);
    assert_eq!(names("vuota"), [""; 0]);
    assert_eq!(listing["Viaggi"][1].kind, ItemKind::File { bytes: 5 });
    assert_eq!(listing.len(), 4);

    let target = folder.0.join("ripristinati");
    fs::create_dir(&target).unwrap();
    let restore = |path| restore_item(&folder.disk(), &key, copy, &target, "Copia", path);
    assert_eq!(restore("Viaggi/elenco.txt").unwrap().files, 1);
    assert_eq!(restore("Viaggi/Fiordi").unwrap().files, 1);
    assert_eq!(restore("vuota").unwrap().files, 0);
    for path in ["Viaggi/elenco", "../altro", "assente.txt"] {
        assert!(matches!(restore(path), Err(Error::NotFound)), "{path}");
    }
    let read = |path| fs::read_to_string(target.join(path)).unwrap();
    assert_eq!(read("Copia/elenco.txt"), "tenda");
    assert_eq!(read("Copia (2)/Fiordi/mappa.txt"), "nord");
    assert!(target.join("Copia (3)/vuota").is_dir());
    assert_eq!(fs::read_dir(&target).unwrap().count(), 3);
}

#[test]
fn only_the_chosen_copy_can_be_browsed() {
    let mut control = control::Control::default();
    let disk = nova_backup_control::Disk {
        id: [1; 16],
        name: String::new(),
        bytes: 1,
        content: Content::Unknown,
    };
    let saved = Saved {
        id: [2; 12],
        time: NOW,
        files: 1,
        bytes: 1,
        skipped: 0,
    };
    control.set_disks(vec![disk], 0);
    control.set_content(&[1; 16], Content::Own, vec![saved]);
    assert_eq!(control.answer(&Request::Browse([3; 12])).0, Reply::Refused);
    assert_eq!(
        control.answer(&Request::Browse(saved.id)).0,
        Reply::Accepted
    );
    assert_eq!(control.answer(&Request::BackUp).0, Reply::Busy);
    let item = Item {
        name: "lettera.txt".into(),
        kind: ItemKind::File { bytes: 5 },
    };
    let listing = Listing::from([(String::new(), vec![item.clone()])]);
    control.set_listing(CopyId::from_bytes(saved.id), listing);
    control.finish(Outcome::Listed);
    let mut ask = |copy, index, folder| control.answer(&Request::GetItem(copy, index, folder)).0;
    assert_eq!(ask(saved.id, 0, ""), Reply::Item(Some(item)));
    assert_eq!(ask(saved.id, 1, ""), Reply::Item(None));
    assert_eq!(ask(saved.id, 0, "assente"), Reply::Refused);
    assert_eq!(ask([3; 12], 0, ""), Reply::Refused);
    // Tolto il disco, l'elenco non serve più.
    control.set_disks(Vec::new(), 0);
    assert_eq!(
        control.answer(&Request::GetItem(saved.id, 0, "")).0,
        Reply::Refused
    );
}
