//! Copie, ripristini, alterazioni e interruzioni su cartelle vere.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use nova_backup::{
    Archive, BLOCKS, COPIES, Check, CopyId, Error, Existing, HEADER, KEEP_FOR, Kind, RecoveryKey,
    Report, Restored, Source,
};

const TIME: u64 = 1_800_000_000;
const MIB: usize = 1 << 20;

/// Numeri prevedibili, solo per le prove.
struct Numbers(u64);

impl Numbers {
    fn fill(&mut self) -> impl FnMut(&mut [u8]) -> std::io::Result<()> {
        |bytes| {
            for byte in bytes {
                self.0 = self
                    .0
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                *byte = (self.0 >> 33) as u8;
            }
            Ok(())
        }
    }
}

struct Test {
    directory: PathBuf,
    numbers: Numbers,
    recovery: RecoveryKey,
}

impl Test {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("nova-backup-{}-{number}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        fs::create_dir(&directory).unwrap();
        let mut numbers = Numbers(u64::from(number) + 1);
        let recovery = RecoveryKey::generate(&mut numbers.fill()).unwrap();
        let test = Self {
            directory,
            numbers,
            recovery,
        };
        test.write("dati/nota.txt", b"Latte e pane");
        test.write("dati/foto/grande", &pattern(5 * MIB / 2));
        test.write("dati/foto/uguale", &pattern(5 * MIB / 2));
        test.write("dati/esatto", &pattern(MIB));
        test.write("dati/vuoto", b"");
        fs::create_dir(test.path("dati/cartella vuota")).unwrap();
        test
    }

    fn path(&self, path: &str) -> PathBuf {
        self.directory.join(path)
    }

    fn write(&self, path: &str, content: &[u8]) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn create(&mut self) -> Archive {
        let root = self.path("disco/copie");
        Archive::create(&root, &self.recovery, &mut self.numbers.fill()).unwrap()
    }

    fn back_up(&mut self, archive: &mut Archive, time: u64) -> Report {
        let path = self.path("dati");
        let source = Source {
            name: "documenti",
            path: &path,
        };
        archive
            .back_up(&[source], time, &mut self.numbers.fill())
            .unwrap()
    }

    /// Ripristina tutto in una cartella nuova e ne restituisce il contenuto.
    fn restore(&self, archive: &Archive, copy: CopyId, name: &str) -> BTreeMap<PathBuf, Vec<u8>> {
        let target = self.path(name);
        let restored = archive
            .restore(copy, None, &target, Existing::Keep)
            .unwrap();
        assert_eq!((restored.kept, restored.damaged), (vec![], vec![]));
        content(&target.join("documenti"))
    }

    fn blocks(&self) -> Vec<PathBuf> {
        let blocks = content(&self.path("disco/copie").join(BLOCKS));
        let root = self.path("disco/copie").join(BLOCKS);
        let files = blocks.keys().map(|path| root.join(path));
        files.filter(|path| path.is_file()).collect()
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn pattern(length: usize) -> Vec<u8> {
    (0..length)
        .map(|index| (index.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect()
}

/// File con il loro contenuto, e cartelle con un contenuto vuoto.
fn content(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, all: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(root).unwrap().to_path_buf();
            if path.is_dir() {
                all.insert(name, Vec::new());
                visit(root, &path, all);
            } else {
                all.insert(name, fs::read(path).unwrap());
            }
        }
    }
    let mut all = BTreeMap::new();
    visit(root, root, &mut all);
    all
}

#[test]
fn every_copy_can_be_restored() {
    let mut test = Test::new();
    let mut archive = test.create();
    let old = content(&test.path("dati"));
    let first = test.back_up(&mut archive, TIME);
    assert_eq!(first.totals.files, 5);
    assert_eq!(first.totals.bytes, (6 * MIB + 12) as u64);
    assert_eq!((first.totals.skipped, first.skipped.len()), (0, 0));
    // Le parti uguali si conservano una volta sola.
    assert!(first.added < (4 * MIB) as u64);

    test.write("dati/nota.txt", b"Latte, pane e uova");
    test.write("dati/nuovo", b"Nuovo");
    fs::remove_file(test.path("dati/esatto")).unwrap();
    let new = content(&test.path("dati"));
    let second = test.back_up(&mut archive, TIME + 60);
    assert!(second.added < 4096, "{}", second.added);
    drop(archive);

    // Da un altro computer, con la sola chiave scritta su carta.
    let recovery = RecoveryKey::parse(&test.recovery.text()).unwrap();
    let archive = Archive::open(&test.path("disco/copie"), &recovery).unwrap();
    let copies = archive.copies().unwrap();
    let found: Vec<_> = copies.iter().map(|copy| (copy.id, copy.content)).collect();
    assert_eq!(
        found,
        [
            (first.id, Some(first.totals)),
            (second.id, Some(second.totals))
        ]
    );
    assert_eq!(test.restore(&archive, first.id, "prima"), old);
    assert_eq!(test.restore(&archive, second.id, "seconda"), new);
}

#[test]
fn only_what_is_asked_is_restored() {
    let mut test = Test::new();
    let mut archive = test.create();
    let copy = test.back_up(&mut archive, TIME).id;
    let entries = archive.entries(copy).unwrap();
    assert_eq!(entries.len(), 8);
    let photo = entries
        .iter()
        .find(|entry| entry.path == "documenti/foto/grande");
    assert_eq!(
        photo.unwrap().kind,
        Kind::File {
            length: (5 * MIB / 2) as u64
        }
    );

    let target = test.path("scelti");
    let restore = |path, existing| archive.restore(copy, Some(path), &target, existing);
    let one = restore("documenti/nota.txt", Existing::Keep).unwrap();
    assert_eq!((one.files, one.bytes), (1, 12));
    assert_eq!(content(&target).len(), 2);
    let folder = restore("documenti/foto", Existing::Keep).unwrap();
    assert_eq!(folder.files, 2);
    for missing in ["", "documenti/fot", "documenti/foto/", "altro"] {
        let result = restore(missing, Existing::Keep);
        assert!(matches!(result, Err(Error::NotFound)), "{missing:?}");
    }

    // Ciò che esiste già resta, se l'utente non chiede altro.
    let note = target.join("documenti/nota.txt");
    fs::write(&note, "Modificata").unwrap();
    let kept = restore("documenti/nota.txt", Existing::Keep).unwrap();
    assert_eq!(
        (kept.files, kept.kept),
        (0, vec!["documenti/nota.txt".into()])
    );
    assert_eq!(fs::read(&note).unwrap(), b"Modificata");
    let replaced = restore("documenti/nota.txt", Existing::Replace).unwrap();
    assert_eq!(replaced.files, 1);
    assert_eq!(fs::read(&note).unwrap(), b"Latte e pane");
}

#[test]
fn only_the_right_keys_open() {
    let mut test = Test::new();
    let archive = test.create();
    let root = test.path("disco/copie");
    let other = RecoveryKey::generate(&mut test.numbers.fill()).unwrap();
    assert!(matches!(Archive::open(&root, &other), Err(Error::Key)));
    let mut wrong = archive.key().clone();
    wrong[0] ^= 1;
    assert!(matches!(Archive::open_with(&root, &wrong), Err(Error::Key)));
    Archive::open_with(&root, archive.key()).unwrap();

    // Una nuova chiave di recupero toglie valore alla precedente, non a quella di accesso.
    archive
        .replace_recovery(&other, &mut test.numbers.fill())
        .unwrap();
    Archive::open(&root, &other).unwrap();
    Archive::open_with(&root, archive.key()).unwrap();
    assert!(matches!(
        Archive::open(&root, &test.recovery),
        Err(Error::Key)
    ));

    let empty = test.path("dati");
    assert!(matches!(Archive::open(&empty, &other), Err(Error::Format)));
    // Non si usa una cartella con altri file, né si sostituisce un archivio.
    for path in [&empty, &root] {
        let created = Archive::create(path, &other, &mut test.numbers.fill());
        assert!(matches!(created, Err(Error::NotEmpty)));
    }
}

#[test]
fn names_and_content_are_hidden() {
    let mut test = Test::new();
    let secret = b"parola da non trovare";
    test.write("dati/diario privato", secret);
    let mut archive = test.create();
    test.back_up(&mut archive, TIME);
    for (path, data) in content(&test.path("disco")) {
        let has = |text: &[u8]| data.windows(text.len()).any(|part| part == text);
        assert!(!has(secret) && !has(b"diario"), "{}", path.display());
        assert!(!path.to_string_lossy().contains("diario"));
    }
}

#[test]
fn damage_is_found_and_repaired() {
    let mut test = Test::new();
    let mut archive = test.create();
    let copy = test.back_up(&mut archive, TIME).id;
    let blocks = test.blocks();
    let intact = archive.check().unwrap();
    assert_eq!(
        intact,
        Check {
            blocks: blocks.len() as u64,
            ..Check::default()
        }
    );

    for path in &blocks {
        let data = fs::read(path).unwrap();
        for index in [0, data.len() / 2, data.len() - 1] {
            let mut changed = data.clone();
            changed[index] ^= 0x10;
            fs::write(path, changed).unwrap();
            let found = archive.check().unwrap();
            if found.copies.is_empty() {
                assert_eq!(found.blocks + 1, blocks.len() as u64);
                assert_ne!(found.files, []);
            } else {
                // Senza l'elenco non si sa quali file ci siano.
                // Le copie successive possono usare lo stesso.
                assert!(found.copies.contains(&copy));
                assert_eq!(found.files, []);
            }
        }
        let found = archive.check().unwrap();
        for (_, file) in &found.files {
            // Un file alterato non compare, nemmeno in parte.
            let target = test.path("alterati");
            let restored = archive
                .restore(copy, Some(file), &target, Existing::Keep)
                .unwrap();
            assert_eq!(
                restored,
                Restored {
                    damaged: vec![file.clone()],
                    ..Restored::default()
                }
            );
            assert!(!target.join(file).exists());
        }
        // La copia successiva riscrive ciò che era alterato.
        test.back_up(&mut archive, TIME + 1);
        let repaired = archive.check().unwrap();
        assert_eq!((repaired.files, repaired.copies), (vec![], vec![]));
    }

    // Una parte scambiata con un'altra non vale.
    let same_length = |path: &&PathBuf| fs::metadata(path).unwrap().len() > MIB as u64;
    let mut large = blocks.iter().filter(same_length);
    let (one, two) = (large.next().unwrap(), large.next().unwrap());
    fs::copy(one, two).unwrap();
    assert_ne!(archive.check().unwrap().files, []);
}

#[test]
fn damaged_lists_stop_the_cleaning() {
    let mut test = Test::new();
    let mut archive = test.create();
    let first = test.back_up(&mut archive, TIME).id;
    test.write("dati/altro", &pattern(3 * MIB / 2)[MIB / 4..]);
    let second = test.back_up(&mut archive, TIME + 1).id;
    let root = test.path("disco/copie").join(COPIES);
    let path = root.join(second.to_string());
    let data = fs::read(&path).unwrap();
    fs::write(&path, &data[..data.len() - 1]).unwrap();
    assert_eq!(archive.copies().unwrap()[1].content, None);
    assert_eq!(archive.check().unwrap().copies, [second]);
    let before = test.blocks();
    assert!(matches!(archive.clean(), Err(Error::Damaged)));
    assert_eq!(test.blocks(), before);
    // Una copia non può prendere il posto di un'altra.
    fs::copy(root.join(first.to_string()), &path).unwrap();
    assert_eq!(archive.copies().unwrap()[1].content, None);

    archive.remove(second).unwrap();
    assert!(matches!(archive.remove(second), Err(Error::NotFound)));
    assert!(archive.clean().unwrap() > MIB as u64);
    assert_eq!(archive.clean().unwrap(), 0);
    assert_eq!(archive.check().unwrap().files, []);
    archive.remove(first).unwrap();
    archive.clean().unwrap();
    assert_eq!(test.blocks(), [] as [PathBuf; 0]);
}

#[test]
fn interrupted_copies_are_ignored() {
    let mut test = Test::new();
    let mut archive = test.create();
    let first = test.back_up(&mut archive, TIME).id;
    test.write("dati/nuovo", &pattern(4 * MIB)[7..]);
    let path = test.path("dati");
    // I numeri casuali servono a ogni scrittura: farli mancare interrompe la copia in ogni punto.
    let mut allowed = 0;
    loop {
        let mut left = allowed;
        let source = Source {
            name: "documenti",
            path: &path,
        };
        let mut fill = test.numbers.fill();
        let result = archive.back_up(&[source], TIME + 1, &mut |bytes| {
            if left == 0 {
                return Err(std::io::Error::other("interrotta"));
            }
            left -= 1;
            fill(bytes)
        });
        if result.is_ok() {
            break;
        }
        allowed += 1;
        assert_eq!(archive.copies().unwrap().len(), 1);
        assert_eq!(archive.check().unwrap().files, []);
    }
    assert!(allowed >= 4, "{allowed}");
    assert_eq!(archive.copies().unwrap().len(), 2);
    let copies = archive.copies().unwrap();
    assert_eq!(copies[0].id, first);
    assert_eq!(
        test.restore(&archive, copies[1].id, "seconda"),
        content(&path)
    );
    // Un tentativo interrotto di creare l'archivio non impedisce il successivo.
    let root = test.path("altro");
    let created = Archive::create(&root, &test.recovery, &mut |_| {
        Err(std::io::Error::other("interrotta"))
    });
    assert!(matches!(created, Err(Error::Io(_))));
    Archive::create(&root, &test.recovery, &mut test.numbers.fill()).unwrap();
}

#[test]
fn unreadable_files_are_reported() {
    let mut test = Test::new();
    std::os::unix::fs::symlink("nota.txt", test.path("dati/collegamento")).unwrap();
    let missing = test.path("assente");
    let data = test.path("dati");
    let mut archive = test.create();
    let sources = [("documenti", &data), ("assente", &missing)];
    let sources = sources.map(|(name, path)| Source { name, path });
    let report = archive
        .back_up(&sources, TIME, &mut test.numbers.fill())
        .unwrap();
    let skipped: Vec<_> = report.skipped.iter().map(|(path, _)| path).collect();
    assert_eq!(skipped, ["documenti/collegamento", "assente"]);
    assert_eq!(report.totals.skipped, 2);
    assert_eq!(archive.copies().unwrap()[0].content, Some(report.totals));

    for name in ["", "..", "a/b", "documenti"] {
        let sources = ["documenti", name].map(|name| Source { name, path: &data });
        let result = archive.back_up(&sources, TIME, &mut test.numbers.fill());
        assert!(matches!(result, Err(Error::Name)));
    }
}

#[test]
fn archive_does_not_copy_itself() {
    let mut test = Test::new();
    let root = test.path("dati/copie");
    let mut archive = Archive::create(&root, &test.recovery, &mut test.numbers.fill()).unwrap();
    let copy = test.back_up(&mut archive, TIME);
    assert_eq!(copy.totals.files, 5);
    assert!(root.join(HEADER).exists());
}

#[test]
fn long_lists_are_split() {
    let mut test = Test::new();
    for index in 0..9000 {
        test.write(&format!("dati/molti/{index:0>120}"), b"");
    }
    let mut archive = test.create();
    let copy = test.back_up(&mut archive, TIME).id;
    assert_eq!(archive.entries(copy).unwrap().len(), 9009);
    let target = test.path("uno");
    let last = format!("documenti/molti/{:0>120}", 8999);
    let restored = archive
        .restore(copy, Some(&last), &target, Existing::Keep)
        .unwrap();
    assert_eq!(restored.files, 1);
}

#[test]
fn copies_expire_after_90_days_except_the_latest_complete_one() {
    let mut test = Test::new();
    let mut archive = test.create();
    assert_eq!(archive.expired(u64::MAX).unwrap(), []);
    let limit = KEEP_FOR.as_secs();
    assert_eq!(limit, 90 * 86_400);
    let [first, second, last] =
        [0, 86_400, 2 * 86_400].map(|delay| test.back_up(&mut archive, TIME + delay).id);
    assert_eq!(archive.expired(TIME + limit).unwrap(), []);
    assert_eq!(archive.expired(TIME + limit + 1).unwrap(), [first]);
    // L'orologio è tornato indietro: nessuna copia è vecchia.
    assert_eq!(archive.expired(0).unwrap(), []);
    // Dopo anni resta comunque l'ultima.
    assert_eq!(archive.expired(u64::MAX).unwrap(), [first, second]);

    // Se l'ultima è illeggibile si tiene la più recente tra le altre.
    let damaged = test.path("disco/copie").join(COPIES).join(last.to_string());
    fs::write(damaged, b"alterata").unwrap();
    assert_eq!(archive.expired(u64::MAX).unwrap(), [first]);
}
