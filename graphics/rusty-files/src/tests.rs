#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::trash::FOLDER;
use crate::{Failure, Kind, Pack, Transfer, Trash, Unpack, clean, is_partial};

/// Cartella provvisoria, eliminata alla fine della prova.
struct Place(PathBuf);

impl Place {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("nova-file-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(path.join("da")).unwrap();
        fs::create_dir(path.join("a")).unwrap();
        Self(path)
    }

    fn write(&self, path: &str, content: &[u8]) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }

    /// File e cartelle con il loro contenuto, vuoto per le cartelle.
    fn tree(&self, path: &str) -> BTreeMap<String, Option<Vec<u8>>> {
        let mut tree = BTreeMap::new();
        read(&self.0.join(path), &self.0.join(path), &mut tree);
        tree
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read(root: &Path, folder: &Path, tree: &mut BTreeMap<String, Option<Vec<u8>>>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        if path.is_dir() {
            tree.insert(name, None);
            read(root, &path, tree);
        } else {
            tree.insert(name, Some(fs::read(&path).unwrap()));
        }
    }
}

/// Più di un passo per file.
fn long() -> Vec<u8> {
    (0..600_000_u32).map(|value| (value % 251) as u8).collect()
}

fn prepare() -> Place {
    let place = Place::new();
    place.write("da/album/estate/mare.jpg", &long());
    place.write("da/album/nota.txt", b"ciao");
    place.write("da/album/vuoto", b"");
    fs::create_dir(place.path("da/album/cartella vuota")).unwrap();
    place.write("da/lettera.txt", b"Gentile");
    place
}

fn transfer(place: &Place, kind: Kind) -> Transfer {
    let sources = vec![place.path("da/album"), place.path("da/lettera.txt")];
    Transfer::new(kind, sources, place.path("a"))
}

fn finish(transfer: &mut Transfer) {
    while transfer.step().unwrap() {}
}

/// Ciò che ha già il nome definitivo è completo.
fn check_complete(place: &Place, whole: &BTreeMap<String, Option<Vec<u8>>>, step: usize) {
    let arrived = place.tree("a");
    for top in ["album", "lettera.txt"] {
        if !arrived.contains_key(top) {
            continue;
        }
        let part = |tree: &BTreeMap<String, Option<Vec<u8>>>| {
            let items = tree.iter().filter(|(name, _)| name.starts_with(top));
            items
                .map(|(name, data)| (name.clone(), data.clone()))
                .collect::<Vec<_>>()
        };
        assert!(
            part(&arrived) == part(whole),
            "passo {step}: {top} incompleto"
        );
    }
}

#[test]
fn a_copy_stopped_at_any_step_never_looks_complete() {
    for step in 0.. {
        let place = prepare();
        let whole = place.tree("da");
        let mut transfer = transfer(&place, Kind::Copy);
        let is_done = (0..step).any(|_| !transfer.step().unwrap());
        // Come uno spegnimento: nessuno completa né annulla.
        drop(transfer);
        assert!(
            place.tree("da") == whole,
            "passo {step}: originale cambiato"
        );
        check_complete(&place, &whole, step);
        clean(&place.path("a")).unwrap();
        assert!(!place.tree("a").keys().any(|name| is_partial(name.as_ref())));
        if is_done {
            assert!(place.tree("a") == whole);
            assert!(step > 12, "{step}");
            return;
        }
    }
}

#[test]
fn a_move_between_disks_stopped_at_any_step_loses_nothing() {
    for step in 0.. {
        let place = prepare();
        let whole = place.tree("da");
        let mut transfer = transfer(&place, Kind::Move);
        transfer.can_rename = false;
        let is_done = (0..step).any(|_| !transfer.step().unwrap());
        drop(transfer);
        check_complete(&place, &whole, step);
        // Ogni elemento è intero in almeno uno dei due posti.
        let (from, to) = (place.tree("da"), place.tree("a"));
        for (name, data) in &whole {
            let is_there = from.get(name) == Some(data) || to.get(name) == Some(data);
            assert!(is_there, "passo {step}: {name} perso");
        }
        if is_done {
            assert!(from.is_empty() && to == whole);
            return;
        }
    }
}

#[test]
fn a_cancelled_transfer_leaves_only_what_was_complete() {
    let place = prepare();
    let whole = place.tree("da");
    let mut transfer = transfer(&place, Kind::Copy);
    while transfer.done().is_empty() {
        transfer.step().unwrap();
    }
    transfer.step().unwrap();
    transfer.step().unwrap();
    transfer.cancel().unwrap();
    assert!(!transfer.step().unwrap());
    assert!(place.tree("da") == whole);
    let arrived = place.tree("a");
    assert!(arrived.contains_key("album/nota.txt") && !arrived.contains_key("lettera.txt"));
    assert_eq!(arrived.len(), whole.len() - 1);
}

#[test]
fn nothing_is_ever_replaced() {
    for (kind, can_rename) in [(Kind::Copy, true), (Kind::Move, true), (Kind::Move, false)] {
        let place = prepare();
        place.write("a/lettera.txt", b"un'altra");
        place.write("a/album", b"un file con quel nome");
        let mut transfer = transfer(&place, kind);
        transfer.can_rename = can_rename;
        finish(&mut transfer);
        let arrived = place.tree("a");
        assert_eq!(arrived["lettera.txt"].as_deref(), Some(&b"un'altra"[..]));
        assert_eq!(arrived["lettera (2).txt"].as_deref(), Some(&b"Gentile"[..]));
        assert_eq!(arrived["album (2)/nota.txt"].as_deref(), Some(&b"ciao"[..]));
        assert_eq!(transfer.done()[1].to, place.path("a/lettera (2).txt"));
    }
}

#[test]
fn a_folder_does_not_enter_itself() {
    let place = prepare();
    let whole = place.tree("da");
    for (kind, target) in [(Kind::Copy, "da/album"), (Kind::Move, "da/album/estate")] {
        let mut transfer = Transfer::new(kind, vec![place.path("da/album")], place.path(target));
        assert!(matches!(transfer.step(), Err(Failure::Inside(_))));
        assert!(place.tree("da") == whole);
    }
    // Spostare dov'è già non fa nulla; copiare crea un secondo elemento.
    for (kind, count) in [(Kind::Move, 0), (Kind::Copy, 1)] {
        let sources = vec![place.path("da/lettera.txt")];
        let mut transfer = Transfer::new(kind, sources, place.path("da"));
        finish(&mut transfer);
        assert_eq!(transfer.done().len(), count);
    }
    assert!(place.path("da/lettera (2).txt").exists());
}

#[test]
fn an_original_changed_during_a_move_stays() {
    let place = prepare();
    let mut transfer = transfer(&place, Kind::Move);
    transfer.can_rename = false;
    while transfer.done().is_empty() {
        transfer.step().unwrap();
    }
    // La copia è arrivata, e l'originale sta per essere eliminato.
    place.write("da/album/nota.txt", b"ciao, un'aggiunta");
    let failure = loop {
        if let Err(failure) = transfer.step() {
            break failure;
        }
    };
    assert!(matches!(failure, Failure::Leftover(_)), "{failure:?}");
    transfer.cancel().unwrap();
    let left = fs::read(place.path("da/album/nota.txt")).unwrap();
    assert_eq!(left, b"ciao, un'aggiunta");
    assert_eq!(fs::read(place.path("a/album/nota.txt")).unwrap(), b"ciao");
}

#[cfg(unix)]
#[test]
fn links_and_devices_are_not_followed() {
    let place = prepare();
    std::os::unix::fs::symlink("/etc", place.path("da/album/altrove")).unwrap();
    let mut transfer = transfer(&place, Kind::Copy);
    let failure = loop {
        if let Err(failure) = transfer.step() {
            break failure;
        }
    };
    assert!(matches!(failure, Failure::Special(_)));
    transfer.cancel().unwrap();
    assert!(place.tree("a").is_empty());
}

#[test]
fn the_trash_gives_back_what_it_received() {
    let place = prepare();
    let whole = place.tree("da");
    let trash = Trash::new(place.path("da"));
    assert_eq!(trash.list().unwrap(), []);
    let album = trash.put(&place.path("da/album")).unwrap();
    let letter = trash.put(&place.path("da/lettera.txt")).unwrap();
    assert_eq!(trash.list().unwrap(), [letter.clone(), album.clone()]);
    assert!(album.is_folder && !letter.is_folder && album.time > 0);
    assert_eq!(album.name(), "album");

    // Il cestino, la cartella dell'utente e ciò che ne sta fuori non si possono eliminare.
    for path in ["da", "da/.cestino", "da/.cestino/1/elemento", "a"] {
        assert!(!trash.accepts(&place.path(path)));
        assert!(trash.put(&place.path(path)).is_err());
    }

    // Il nome nel frattempo è stato riusato.
    place.write("da/lettera.txt", b"nuova");
    let restored = trash.restore(&letter).unwrap();
    assert_eq!(restored, place.path("da/lettera (2).txt"));
    fs::rename(restored, place.path("da/lettera.txt")).unwrap();
    assert_eq!(trash.restore(&album).unwrap(), place.path("da/album"));
    fs::remove_dir(place.path("da").join(FOLDER)).unwrap();
    assert!(place.tree("da") == whole);
}

#[test]
fn restoring_creates_a_missing_folder() {
    let place = prepare();
    let trash = Trash::new(place.path("da"));
    let note = trash.put(&place.path("da/album/nota.txt")).unwrap();
    let album = trash.put(&place.path("da/album")).unwrap();
    trash.destroy(&album).unwrap();
    assert_eq!(trash.list().unwrap(), std::slice::from_ref(&note));
    trash.restore(&note).unwrap();
    assert_eq!(fs::read(place.path("da/album/nota.txt")).unwrap(), b"ciao");
}

#[test]
fn an_interrupted_trash_recovers() {
    let place = prepare();
    let trash = Trash::new(place.path("da"));
    let kept = trash.put(&place.path("da/lettera.txt")).unwrap();
    // Spento prima di spostare l'elemento, e durante un'eliminazione definitiva.
    place.write("da/.cestino/2/origine", b"5\naltro.txt\n");
    place.write("da/.cestino/3-eliminato/elemento/resto.txt", b"meta");
    // Provenienze alterate: non devono far uscire dalla cartella dell'utente.
    for (number, origin) in [(4, "../a/x"), (5, "/etc/x"), (6, "")] {
        place.write(&format!("da/.cestino/{number}/elemento"), b"x");
        let text = format!("5\n{origin}\n");
        place.write(&format!("da/.cestino/{number}/origine"), text.as_bytes());
    }
    assert_eq!(trash.list().unwrap(), std::slice::from_ref(&kept));
    trash.clean().unwrap();
    assert!(!place.path("da/.cestino/2").exists());
    assert!(!place.path("da/.cestino/3-eliminato").exists());
    assert!(place.path("da/.cestino/4/elemento").exists());
    assert_eq!(trash.list().unwrap(), [kept]);
}

/// Esegue un lavoro fino alla fine.
fn complete(mut step: impl FnMut() -> Result<bool, Failure>) -> Result<(), Failure> {
    while step()? {}
    Ok(())
}

fn album(place: &Place) -> Vec<PathBuf> {
    let large: Vec<u8> = (0..700_000_u32).map(|number| (number / 7) as u8).collect();
    place.write("da/foto/estate/mare.jpg", &large);
    place.write("da/foto/vuoto.txt", b"");
    fs::create_dir(place.path("da/foto/nuova")).unwrap();
    vec![
        place.write("da/lettera.txt", "Città".as_bytes()),
        place.path("da/foto"),
    ]
}

#[test]
fn an_archive_gives_back_what_it_received() {
    let place = Place::new();
    let mut pack = Pack::new(album(&place), place.path("a"), 0);
    complete(|| pack.step()).unwrap();
    let archive = place.path("a/Archivio.zip");
    assert_eq!(pack.done(), Some(archive.as_path()));
    assert_eq!(pack.bytes(), 700_000 + 6);
    assert!(fs::metadata(&archive).unwrap().len() < 100_000);

    let mut unpack = Unpack::new(archive, place.path("a"));
    complete(|| unpack.step()).unwrap();
    assert_eq!(unpack.done(), Some(place.path("a/Archivio").as_path()));
    assert_eq!(unpack.progress(), (700_006, 700_006));
    assert_eq!(place.tree("a/Archivio"), place.tree("da"));

    // Un solo elemento tiene il proprio nome, e non sostituisce quello che c'è.
    let mut pack = Pack::new(vec![place.path("da/foto")], place.path("da"), 0);
    complete(|| pack.step()).unwrap();
    let mut unpack = Unpack::new(place.path("da/foto.zip"), place.path("da"));
    complete(|| unpack.step()).unwrap();
    assert_eq!(unpack.done(), Some(place.path("da/foto (2)").as_path()));
    assert_eq!(place.tree("da/foto (2)"), place.tree("da/foto"));
}

#[test]
fn an_interrupted_archive_never_appears() {
    let place = Place::new();
    let sources = album(&place);
    let mut whole = Pack::new(sources.clone(), place.path("a"), 0);
    complete(|| whole.step()).unwrap();
    fs::rename(place.path("a/Archivio.zip"), place.path("prova.zip")).unwrap();
    let before = place.tree("da");
    let is_hidden = |tree: &BTreeMap<String, _>| tree.keys().all(|name| name.starts_with('.'));
    for limit in 0.. {
        let mut pack = Pack::new(sources.clone(), place.path("a"), 0);
        let mut unpack = Unpack::new(place.path("prova.zip"), place.path("a"));
        let mut steps = 0;
        while steps < limit && pack.step().unwrap() {
            steps += 1;
        }
        if pack.done().is_some() {
            break;
        }
        assert!(is_hidden(&place.tree("a")), "{limit}");
        pack.cancel().unwrap();
        let mut steps = 0;
        while steps < limit && unpack.step().unwrap() {
            steps += 1;
        }
        if unpack.done().is_none() {
            assert!(is_hidden(&place.tree("a")), "{limit}");
            unpack.cancel().unwrap();
        } else {
            fs::remove_dir_all(place.path("a/prova")).unwrap();
        }
        assert!(place.tree("a").is_empty());
    }
    assert_eq!(place.tree("da"), before);
}

#[test]
fn elements_with_the_same_name_both_enter() {
    let place = Place::new();
    let sources = vec![
        place.write("da/uno/nota.txt", b"1"),
        place.write("da/due/nota.txt", b"2"),
    ];
    let mut pack = Pack::new(sources, place.path("a"), 0);
    complete(|| pack.step()).unwrap();
    let mut unpack = Unpack::new(place.path("a/Archivio.zip"), place.path("a"));
    complete(|| unpack.step()).unwrap();
    let tree = place.tree("a/Archivio");
    assert_eq!(tree["nota.txt"], Some(b"1".into()));
    assert_eq!(tree["nota (2).txt"], Some(b"2".into()));
}

/// Archivi creati con Python 3.12, `zipfile`, dal programma in `tests/archivi/crea.py`.
#[test]
fn archives_from_elsewhere() {
    let place = Place::new();
    let extract = |name: &str| {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/archivi")
            .join(name);
        let mut unpack = Unpack::new(source, place.path("a"));
        let result = complete(|| unpack.step());
        unpack.cancel().unwrap();
        result.map(|()| unpack.done().unwrap().to_path_buf())
    };
    assert_eq!(extract("normale.zip").unwrap(), place.path("a/normale"));
    let tree = place.tree("a/normale");
    assert_eq!(tree["cartella/testo.txt"], Some(b"testo ".repeat(200)));
    assert_eq!(tree["senza compressione.bin"], Some((0..=255).collect()));
    assert_eq!(tree["città.txt"], Some(b"ciao".into()));
    assert_eq!(extract("grande.zip").unwrap(), place.path("a/numeri.txt"));
    let before = place.tree("a");
    for (name, expected) in [
        ("fuori.zip", "Name"),
        ("assoluto.zip", "Name"),
        ("collegamento.zip", "Link"),
        ("doppio.zip", "Damaged"),
        ("file-e-cartella.zip", "Damaged"),
        ("somma-errata.zip", "Damaged"),
        ("troppo-lungo.zip", "Damaged"),
        ("sovrapposti.zip", "Damaged"),
        ("troncato.zip", "Damaged"),
        ("password.zip", "Protected"),
        ("bzip2.zip", "Method"),
    ] {
        match extract(name) {
            Err(Failure::Archive(_, fault)) => assert_eq!(format!("{fault:?}"), expected, "{name}"),
            other => panic!("{name}: {other:?}"),
        }
        assert_eq!(place.tree("a"), before, "{name}");
    }
    assert!(matches!(extract("vuoto.zip"), Err(Failure::Empty(_))));
}

/// Qualunque byte cambi, l'estrazione finisce: riesce con gli stessi file, o si rifiuta senza lasciare nulla.
#[test]
fn a_damaged_archive_is_refused() {
    let place = Place::new();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/archivi/normale.zip");
    let original = fs::read(source).unwrap();
    let archive = place.path("prova.zip");
    for index in 0..original.len() {
        for change in [1, 0x80, 0xff] {
            let mut data = original.clone();
            data[index] ^= change;
            fs::write(&archive, &data).unwrap();
            let mut unpack = Unpack::new(archive.clone(), place.path("a"));
            let result = complete(|| unpack.step());
            unpack.cancel().unwrap();
            if result.is_ok() {
                fs::remove_dir_all(unpack.done().unwrap()).unwrap();
            }
            assert!(place.tree("a").is_empty(), "{index}");
        }
    }
}
