use std::fs;

use nova_backup::{Existing, KEEP_FOR};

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
