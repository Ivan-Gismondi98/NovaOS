use alloc::format;
use alloc::string::ToString;
use alloc::vec;

use super::*;

const NOW: u64 = 1_800_000_000;

fn key(byte: u8) -> SecretKey {
    SecretKey::new(&[byte; 32])
}

fn entry(name: &str, version: &str, rest: &str) -> Entry {
    let text = format!(
        "identificativo = {name}\nnome = {name}\nversione = {version}\neditore = Anna\n{rest}"
    );
    Entry {
        manifest: Manifest::parse(&text).unwrap(),
        manifest_text: text,
        key: key(1).public(),
        length: 1000,
        path: format!("{name}-{version}.nova"),
    }
}

fn index(entries: Vec<Entry>) -> Index {
    Index {
        name: "Prova".into(),
        number: 5,
        expires: NOW + 10,
        entries,
    }
}

fn installed(name: &str, version: &str) -> Installed {
    let entry = entry(name, version, "");
    Installed {
        name: name.into(),
        version: entry.manifest.version,
        key: Some(entry.key),
    }
}

#[test]
fn only_a_current_and_signed_index_is_accepted() {
    let mut original = index(vec![
        entry("motore", "1.0.0", ""),
        entry("editor", "1.0.0", ""),
    ]);
    let data = original.build(&key(9)).unwrap();
    let owner = key(9).public();
    // La costruzione li ha messi in ordine.
    assert_eq!(original.entries[0].manifest.name, "editor");
    assert_eq!(Index::parse(&data, &owner, 5, NOW), Ok(original));
    assert_eq!(Index::parse(&data, &owner, 6, NOW), Err(Error::Old));
    assert_eq!(
        Index::parse(&data, &owner, 0, NOW + 10),
        Err(Error::Expired)
    );
    let other = key(1).public();
    assert_eq!(Index::parse(&data, &other, 0, NOW), Err(Error::Signature));
    for at in 0..data.len() {
        let mut altered = data.clone();
        altered[at] ^= 1;
        assert!(Index::parse(&altered, &owner, 0, NOW).is_err(), "{at}");
        assert!(Index::parse(&data[..at], &owner, 0, NOW).is_err(), "{at}");
    }
}

#[test]
fn a_bad_index_is_not_signed() {
    let twice = vec![entry("editor", "1.0.0", ""), entry("editor", "1.1.0", "")];
    assert_eq!(index(twice).build(&key(9)), Err(Error::Content));
    for path in ["../editor.nova", "/editor", "a b", "a?b", "è", ""] {
        let mut wrong = entry("editor", "1.0.0", "");
        wrong.path = path.to_string();
        assert_eq!(index(vec![wrong]).build(&key(9)), Err(Error::Content));
    }
    let mut wrong = index(Vec::new());
    wrong.name = "x".repeat(256);
    assert_eq!(wrong.build(&key(9)), Err(Error::Content));
}

#[test]
fn each_processor_sees_its_own_packages() {
    let mut both = index(vec![
        entry("editor", "2.0.0", "processore = arm64\n"),
        entry("font", "1.0.0", "tipo = caratteri\n"),
        entry("editor", "1.0.0", ""),
        entry("solo", "1.0.0", ""),
    ]);
    let data = both.build(&key(9)).unwrap();
    let read = Index::parse(&data, &key(9).public(), 0, NOW).unwrap();
    assert_eq!(read, both);
    let seen = |processor| {
        let index = read.clone().for_processor(processor);
        let editor = index.find("editor").unwrap();
        (index.entries.len(), editor.manifest.version.major)
    };
    assert_eq!(seen(Processor::X86_64), (3, 1));
    assert_eq!(seen(Processor::Arm64), (2, 2));
    // Gli stessi caratteri valgono per tutti.
    let mixed = vec![
        entry("editor", "1.0.0", "tipo = caratteri\n"),
        entry("editor", "1.0.0", "processore = arm64\n"),
    ];
    assert_eq!(index(mixed).build(&key(9)), Err(Error::Content));
}

fn names(plan: Result<Vec<&Entry>, PlanError>) -> Vec<String> {
    let name = |entry: &Entry| entry.manifest.name.clone();
    plan.unwrap().into_iter().map(name).collect()
}

#[test]
fn requirements_come_first() {
    let index = index(vec![
        entry("base", "1.0.0", ""),
        entry(
            "editor",
            "2.0.0",
            "richiede = motore 1.0.0\nrichiede = base 1.0.0\n",
        ),
        entry("motore", "1.5.0", "richiede = base 1.0.0\n"),
        entry("strano", "1.0.0", "richiede = motore 2.0.0\n"),
        entry("uno", "1.0.0", "richiede = zeta 1.0.0\n"),
        entry("zeta", "1.0.0", "richiede = uno 1.0.0\n"),
    ]);
    assert_eq!(
        names(index.plan(&[], "editor")),
        ["base", "motore", "editor"]
    );
    let known = [installed("base", "1.0.0"), installed("editor", "1.0.0")];
    assert_eq!(names(index.plan(&known, "editor")), ["motore", "editor"]);
    // Una versione vecchia di ciò che serve va aggiornata.
    let known = [installed("base", "1.0.0"), installed("motore", "0.9.0")];
    assert_eq!(names(index.plan(&known, "editor")), ["motore", "editor"]);
    let known = [installed("editor", "2.0.0")];
    assert!(index.plan(&known, "editor").unwrap().is_empty());

    let missing = |name: &str| Err(PlanError::NotFound(name.into()));
    assert_eq!(index.plan(&[], "assente"), missing("assente"));
    assert_eq!(index.plan(&[], "strano"), missing("motore"));
    let cycle = PlanError::Cycle("uno".into());
    assert_eq!(index.plan(&[], "uno"), Err(cycle));
}

#[test]
fn updates_come_from_the_same_publisher() {
    let index = index(vec![
        entry("editor", "2.0.0", ""),
        entry("motore", "1.5.0", ""),
    ]);
    let mut stranger = installed("motore", "1.0.0");
    stranger.key = Some(key(2).public());
    let known = [
        installed("editor", "1.0.0"),
        stranger,
        installed("altro", "1.0.0"),
    ];
    assert_eq!(names(Ok(index.updates(&known))), ["editor"]);
    assert!(index.updates(&[installed("editor", "2.0.0")]).is_empty());
}

#[test]
fn an_authorized_key_can_publish_updates() {
    let line = |name| nova_package::hand_over(name, &key(1), &key(2).public());
    let updates = |line: &str| {
        let mut entry = entry("editor", "2.0.0", line);
        entry.key = key(2).public();
        index(vec![entry])
            .updates(&[installed("editor", "1.0.0")])
            .len()
    };
    assert_eq!(updates(&line("editor")), 1);
    // Per un'altra applicazione non vale.
    assert_eq!((updates(&line("motore")), updates("")), (0, 0));
}
