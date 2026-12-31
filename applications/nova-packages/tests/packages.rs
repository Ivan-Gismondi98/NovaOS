//! Installazione su una cartella in memoria, anche con interruzioni in ogni punto.

#![allow(
    clippy::unwrap_used,
    reason = "le funzioni di appoggio sono parte delle prove"
)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use nova_app_manifest::{Processor, Version};
use nova_package::{Author, File, Fingerprint, PublicKey, SecretKey, build, hand_over};
use nova_packages::{
    Error, INCOMING, MAX_INCOMING, NEW, OLD, Packages, Proposal, Refusal, SWAP, Storage,
};

/// `None` indica una cartella.
type Tree = BTreeMap<String, Option<Vec<u8>>>;

#[derive(Default)]
struct State {
    tree: Tree,
    /// Stati dopo ogni modifica, che un'interruzione può lasciare. Comprendono quelli che `sync` esclude.
    history: Option<Vec<Tree>>,
}

#[derive(Clone, Default)]
struct Memory(Rc<RefCell<State>>);

#[derive(Debug, PartialEq, Eq)]
struct Broken;

impl Memory {
    fn with(tree: Tree) -> Self {
        let memory = Self::default();
        memory.0.borrow_mut().tree = tree;
        memory
    }

    fn tree(&self) -> Tree {
        self.0.borrow().tree.clone()
    }

    fn change(&self, change: impl FnOnce(&mut Tree)) {
        let mut state = self.0.borrow_mut();
        change(&mut state.tree);
        let tree = state.tree.clone();
        if let Some(history) = &mut state.history {
            history.push(tree);
        }
    }

    fn check_parent(&self, path: &str) -> Result<(), Broken> {
        match path.rsplit_once('/') {
            Some((parent, _)) if self.0.borrow().tree.get(parent) != Some(&None) => Err(Broken),
            _ => Ok(()),
        }
    }
}

fn is_inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl Storage for Memory {
    type Error = Broken;

    fn exists(&mut self, path: &str) -> Result<bool, Broken> {
        Ok(self.0.borrow().tree.contains_key(path))
    }

    fn read(&mut self, path: &str, limit: usize) -> Result<Option<Vec<u8>>, Broken> {
        let content = self.0.borrow().tree.get(path).cloned().flatten();
        Ok(content.filter(|content| content.len() <= limit))
    }

    fn read_parts(&mut self, path: &str, take: &mut dyn FnMut(&[u8])) -> Result<(), Broken> {
        let content = self.0.borrow().tree.get(path).cloned().flatten();
        content.iter().flatten().for_each(|byte| take(&[*byte]));
        Ok(())
    }

    fn list(&mut self, path: &str) -> Result<Vec<String>, Broken> {
        assert_eq!(path, "");
        let state = self.0.borrow();
        let names = state.tree.keys().filter(|name| !name.contains('/'));
        Ok(names.cloned().collect())
    }

    fn create_directory(&mut self, path: &str) -> Result<(), Broken> {
        self.check_parent(path)?;
        self.change(|tree| {
            tree.insert(path.into(), None);
        });
        Ok(())
    }

    fn append(&mut self, path: &str, data: &[u8]) -> Result<(), Broken> {
        self.check_parent(path)?;
        self.change(|tree| {
            let content = tree.entry(path.into()).or_insert_with(|| Some(Vec::new()));
            content.as_mut().unwrap().extend(data);
        });
        Ok(())
    }

    fn write(&mut self, path: &str, data: &[u8]) -> Result<(), Broken> {
        self.check_parent(path)?;
        self.change(|tree| {
            tree.insert(path.into(), Some(data.into()));
        });
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), Broken> {
        let state = self.0.borrow().tree.clone();
        if !state.contains_key(from) || state.contains_key(to) {
            return Err(Broken);
        }
        self.change(|tree| {
            *tree = state
                .into_iter()
                .map(|(path, content)| match path.strip_prefix(from) {
                    Some(rest) if is_inside(&path, from) => (format!("{to}{rest}"), content),
                    _ => (path, content),
                })
                .collect();
        });
        Ok(())
    }

    /// Un elemento alla volta, come su un vero filesystem.
    fn remove(&mut self, path: &str) -> Result<(), Broken> {
        let tree = self.tree();
        for path in tree.keys().rev().filter(|other| is_inside(other, path)) {
            self.change(|tree| {
                tree.remove(path);
            });
        }
        Ok(())
    }

    fn sync(&mut self) -> Result<(), Broken> {
        Ok(())
    }
}

/// Al posto di un vero file di caratteri, che qui nessuno interpreta.
const FONT: &[u8] = b"caratteri coreani";

const SYSTEM: Version = Version {
    major: 0,
    minor: 5,
    patch: 0,
};

fn key(number: u8) -> SecretKey {
    SecretKey::new(&[number; 32])
}

/// La chiave 9 è quella del progetto.
fn project() -> Option<PublicKey> {
    Some(key(9).public())
}

/// Intestazione e contenuto di un pacchetto.
struct Sample {
    head: Vec<u8>,
    content: Vec<u8>,
    key: PublicKey,
}

fn sample(name: &str, version: &str, more: &str, signer: u8) -> Sample {
    let manifest =
        format!("identificativo = {name}\nnome = X\nversione = {version}\neditore = Y\n{more}");
    let program = format!("programma {name} {version}").into_bytes();
    let contents: [(&str, &[u8]); 4] = [
        ("a/vuoto", b""),
        ("a/b/testo", b"testo"),
        ("programma", &program),
        ("vuoto", b""),
    ];
    pack(&manifest, &contents, signer).unwrap()
}

fn font(version: &str, signer: u8) -> Sample {
    let manifest = format!(
        "identificativo = coreano\nnome = X\nversione = {version}\neditore = Y\ntipo = caratteri\n"
    );
    let contents: [(&str, &[u8]); 2] = [("caratteri.ttf", FONT), ("licenza.txt", b"libera")];
    pack(&manifest, &contents, signer).unwrap()
}

fn pack(
    manifest: &str,
    contents: &[(&str, &[u8])],
    signer: u8,
) -> Result<Sample, nova_package::Error> {
    let files = contents.iter().map(|(path, content)| {
        let mut fingerprint = Fingerprint::default();
        fingerprint.update(content);
        File {
            path: (*path).into(),
            length: content.len() as u64,
            fingerprint: fingerprint.finish(),
        }
    });
    let mut files: Vec<_> = files.collect();
    let head = build(manifest, &mut files, &key(signer))?;
    // `build` ordina i file.
    let content = |file: &File| {
        contents
            .iter()
            .find(|(path, _)| *path == file.path)
            .unwrap()
            .1
    };
    Ok(Sample {
        head,
        content: files.iter().flat_map(content).copied().collect(),
        key: key(signer).public(),
    })
}

type Outcome = Result<(), Error<Broken>>;

fn install(packages: &mut Packages<Memory>, sample: &Sample) -> Outcome {
    packages.begin(0, &sample.head)?;
    for part in sample.content.chunks(3) {
        packages.receive(0, part)?;
    }
    packages.commit(0, sample.key).map(|_| ())
}

fn refused<T>(refusal: Refusal) -> Result<T, Error<Broken>> {
    Err(Error::Refused(refusal))
}

fn versions(packages: &Packages<Memory>) -> Vec<(String, String)> {
    let installed = packages.installed().iter();
    installed
        .map(|application| {
            let manifest = &application.manifest;
            (manifest.name.clone(), manifest.version.to_string())
        })
        .collect()
}

#[test]
fn an_application_is_installed_updated_and_removed() {
    let memory = Memory::default();
    let mut packages =
        Packages::open(memory.clone(), SYSTEM, Processor::X86_64, project()).unwrap();
    let first = sample("editor", "1.0.0", "", 1);
    let proposal = packages.begin(0, &first.head).unwrap();
    assert_eq!(proposal.author, Author::New);
    assert_eq!(proposal.previous, None);
    assert_eq!(proposal.content_length, first.content.len() as u64);
    assert_eq!(packages.commit(0, first.key), refused(Refusal::Content));
    packages.receive(0, &first.content).unwrap();
    assert_eq!(
        packages.commit(0, key(2).public()),
        refused(Refusal::Publisher)
    );
    packages.commit(0, first.key).unwrap();

    let second = sample("editor", "1.1.0", "", 1);
    let proposal = packages.begin(0, &second.head).unwrap();
    assert_eq!(proposal.author, Author::Known);
    assert_eq!(proposal.previous, Version::parse("1.0.0"));
    assert_eq!(
        packages.begin(0, &second.head).err(),
        refused::<Proposal>(Refusal::Order).err()
    );
    packages.cancel(0).unwrap();
    install(&mut packages, &second).unwrap();
    assert_eq!(packages.installed()[0].key, Some(second.key));

    let tree = memory.tree();
    let paths: Vec<_> = tree.keys().map(String::as_str).collect();
    let expected = [
        ".editori",
        "editor",
        "editor/a",
        "editor/a/b",
        "editor/a/b/testo",
        "editor/a/vuoto",
        "editor/applicazione.firma",
        "editor/applicazione.txt",
        "editor/programma",
        "editor/vuoto",
    ];
    assert_eq!(paths, expected);
    assert_eq!(
        tree["editor/programma"],
        Some(b"programma editor 1.1.0".into())
    );

    packages.uninstall("editor").unwrap();
    assert_eq!(packages.uninstall("editor"), refused(Refusal::NotFound));
    assert_eq!(memory.tree().len(), 1);
}

#[test]
fn rules_protect_what_is_installed() {
    let memory = Memory::default();
    let mut packages =
        Packages::open(memory.clone(), SYSTEM, Processor::X86_64, project()).unwrap();
    let library = sample("dizionari", "1.2.0", "", 1);
    let editor = sample("editor", "1.0.0", "richiede = dizionari 1.1.0\n", 1);
    let missing = refused(Refusal::Missing("dizionari".into()));
    assert_eq!(install(&mut packages, &editor), missing);
    install(&mut packages, &library).unwrap();
    install(&mut packages, &editor).unwrap();

    for (name, version, more, signer, refusal) in [
        (
            "editor",
            "0.9.0",
            "",
            1,
            Refusal::Older(Version::parse("1.0.0").unwrap()),
        ),
        ("editor", "2.0.0", "", 2, Refusal::Publisher),
        (
            "editor",
            "2.0.0",
            "sistema = 0.5.1\n",
            1,
            Refusal::System(Version::parse("0.5.1").unwrap()),
        ),
        (
            "editor",
            "2.0.0",
            "processore = arm64\n",
            1,
            Refusal::Processor(Processor::Arm64),
        ),
        (
            "editor",
            "2.0.0",
            "richiede = dizionari 1.3.0\n",
            1,
            Refusal::Missing("dizionari".into()),
        ),
        (
            "dizionari",
            "2.0.0",
            "",
            1,
            Refusal::Needed("editor".into()),
        ),
    ] {
        let sample = sample(name, version, more, signer);
        assert_eq!(install(&mut packages, &sample), refused(refusal));
    }
    let needed = refused(Refusal::Needed("editor".into()));
    assert_eq!(packages.uninstall("dizionari"), needed);

    // Un altro editore non prende il posto di un'applicazione rimossa, nemmeno dopo un riavvio.
    packages.uninstall("editor").unwrap();
    packages.uninstall("dizionari").unwrap();
    let mut packages = Packages::open(memory, SYSTEM, Processor::X86_64, project()).unwrap();
    let other = sample("editor", "1.0.0", "", 2);
    assert_eq!(install(&mut packages, &other), refused(Refusal::Publisher));
}

/// La chiave 1 cede l'applicazione alla 2, che la cede alla 3.
#[test]
fn a_key_can_be_replaced() {
    let line = |old, new| hand_over("editor", &key(old), &key(new).public()) + "\n";
    let first = sample("editor", "1.0.0", "", 1);
    let second = sample("editor", "1.1.0", &line(1, 2), 2);
    let third = sample("editor", "1.2.0", &(line(1, 2) + &line(2, 3)), 3);
    let publisher = refused(Refusal::Publisher);
    for skips in [false, true] {
        let memory = Memory::default();
        let mut packages =
            Packages::open(memory.clone(), SYSTEM, Processor::X86_64, project()).unwrap();
        install(&mut packages, &first).unwrap();
        // Una chiave non si autorizza da sola, e l'autorizzazione vale per una sola applicazione.
        let stranger = sample("editor", "1.1.0", "", 2);
        assert_eq!(install(&mut packages, &stranger), publisher);
        if !skips {
            assert_eq!(
                packages.begin(0, &second.head).unwrap().author,
                Author::Successor
            );
            packages.receive(0, &second.content).unwrap();
            assert_eq!(packages.commit(0, second.key), Ok(Author::Successor));
            // La vecchia chiave non vale più, nemmeno dopo un riavvio.
            let update = sample("editor", "1.1.1", "", 1);
            assert_eq!(install(&mut packages, &update), publisher);
            packages = Packages::open(memory, SYSTEM, Processor::X86_64, project()).unwrap();
            assert_eq!(install(&mut packages, &update), publisher);
            assert_eq!(
                packages.begin(0, &second.head).unwrap().author,
                Author::Known
            );
            packages.cancel(0).unwrap();
        }
        assert_eq!(
            packages.begin(0, &third.head).unwrap().author,
            Author::Successor
        );
        packages.cancel(0).unwrap();
        install(&mut packages, &third).unwrap();
        assert_eq!(packages.installed()[0].key, Some(third.key));
        assert_eq!(
            install(&mut packages, &sample("editor", "1.3.0", "", 2)),
            publisher
        );
    }
}

#[test]
fn altered_content_is_abandoned() {
    let memory = Memory::default();
    let mut packages =
        Packages::open(memory.clone(), SYSTEM, Processor::X86_64, project()).unwrap();
    let mut altered = sample("editor", "1.0.0", "", 1);
    *altered.content.last_mut().unwrap() ^= 1;
    assert_eq!(install(&mut packages, &altered), refused(Refusal::Content));
    let mut long = sample("editor", "1.0.0", "", 1);
    long.content.push(0);
    assert_eq!(install(&mut packages, &long), refused(Refusal::Content));
    assert_eq!(packages.commit(0, long.key), refused(Refusal::Order));
    assert!(memory.tree().is_empty());
    let mut head = sample("editor", "1.0.0", "", 1).head;
    head[60] ^= 1;
    assert!(matches!(
        packages.begin(0, &head),
        Err(Error::Refused(Refusal::Package(_)))
    ));
}

fn read_font(packages: &mut Packages<Memory>, limit: u64) -> Result<Vec<u8>, Error<Broken>> {
    let mut content = Vec::new();
    let length = packages.read_font("coreano", limit, |position, part| {
        assert_eq!(position, content.len() as u64);
        content.extend(part);
        assert!(content.len() as u64 <= limit);
    })?;
    assert_eq!(length, content.len() as u64);
    Ok(content)
}

#[test]
fn only_the_project_publishes_fonts() {
    let memory = Memory::default();
    let mut packages =
        Packages::open(memory.clone(), SYSTEM, Processor::X86_64, project()).unwrap();
    let font = |version| font(version, 9);
    let publisher = refused(Refusal::Publisher);
    assert_eq!(install(&mut packages, &self::font("1.0.0", 1)), publisher);
    assert!(memory.tree().is_empty());
    install(&mut packages, &font("1.0.0")).unwrap();
    install(&mut packages, &font("1.1.0")).unwrap();
    assert_eq!(versions(&packages), [("coreano".into(), "1.1.0".into())]);
    assert_eq!(read_font(&mut packages, 64), Ok(FONT.into()));
    let limit = FONT.len() as u64 - 1;
    assert_eq!(read_font(&mut packages, limit), refused(Refusal::Limit));

    // Senza la chiave del progetto, o con un'altra, non se ne installano e non se ne prestano.
    for other in [None, Some(key(1).public())] {
        let mut packages = Packages::open(memory.clone(), SYSTEM, Processor::Arm64, other).unwrap();
        assert_eq!(install(&mut packages, &font("1.2.0")), publisher);
        assert_eq!(read_font(&mut packages, 64), refused(Refusal::NotFound));
    }
    packages.uninstall("coreano").unwrap();
    assert_eq!(read_font(&mut packages, 64), refused(Refusal::NotFound));
}

#[test]
fn a_font_package_contains_nothing_else() {
    let manifest = "identificativo = coreano\nnome = X\nversione = 1.0.0\neditore = Y\n";
    let fonts = format!("{manifest}tipo = caratteri\n");
    let font: (&str, &[u8]) = ("caratteri.ttf", FONT);
    let license: (&str, &[u8]) = ("licenza.txt", b"libera");
    for contents in [
        vec![font],
        vec![license],
        vec![("caratteri.ttf", &[]), license],
        vec![font, license, ("programma", b"codice")],
        vec![font, license, ("altri.ttf", FONT)],
    ] {
        let result = pack(&fonts, &contents, 9).err();
        assert_eq!(result, Some(nova_package::Error::Files), "{contents:?}");
    }

    // Con un manifesto qualsiasi non sono caratteri per le altre applicazioni.
    let mut packages =
        Packages::open(Memory::default(), SYSTEM, Processor::X86_64, project()).unwrap();
    let sample = pack(manifest, &[font, license], 9).unwrap();
    install(&mut packages, &sample).unwrap();
    assert_eq!(read_font(&mut packages, 64), refused(Refusal::NotFound));
}

#[test]
fn only_the_project_publishes_models() {
    let manifest =
        "identificativo = qwen\nnome = X\nversione = 1.0.0\neditore = Y\ntipo = modello\n";
    let contents: [(&str, &[u8]); 3] = [
        ("licenza.txt", b"libera"),
        ("modello.gguf", b"pesi"),
        ("vocabolario.json", b"{}"),
    ];
    let mut packages =
        Packages::open(Memory::default(), SYSTEM, Processor::X86_64, project()).unwrap();
    let stranger = pack(manifest, &contents, 8).unwrap();
    assert_eq!(
        install(&mut packages, &stranger),
        refused(Refusal::Publisher)
    );
    install(&mut packages, &pack(manifest, &contents, 9).unwrap()).unwrap();
}

#[test]
fn a_damaged_font_is_not_lent() {
    let memory = Memory::default();
    let mut packages =
        Packages::open(memory.clone(), SYSTEM, Processor::X86_64, project()).unwrap();
    install(&mut packages, &font("1.0.0", 9)).unwrap();
    let file = "coreano/caratteri.ttf";
    let mut altered = FONT.to_vec();
    altered[3] ^= 1;
    for content in [altered, FONT[1..].into(), [FONT, b"altro"].concat(), vec![]] {
        memory.change(|tree| drop(tree.insert(file.into(), Some(content))));
        assert_eq!(read_font(&mut packages, 64), refused(Refusal::Content));
    }
    memory.change(|tree| drop(tree.insert(file.into(), Some(FONT.into()))));
    assert_eq!(read_font(&mut packages, 64), Ok(FONT.into()));
    // La firma di un altro pacchetto dello stesso autore.
    let other = sample("coreano", "1.0.0", "", 9);
    let seal = "coreano/applicazione.firma";
    memory.change(|tree| drop(tree.insert(seal.into(), Some(other.head))));
    assert_eq!(read_font(&mut packages, 64), refused(Refusal::Content));
}

/// Applicazioni senza un pacchetto: funzionano, ma non hanno un editore.
#[test]
fn folders_are_read_even_without_a_seal() {
    let manifest = |name: &str| {
        let text = format!("identificativo = {name}\nnome = X\nversione = 1.0.0\neditore = Y\n");
        Some(text.into_bytes())
    };
    let tree = [
        ("a", None),
        ("a/applicazione.txt", manifest("a")),
        ("b", None),
        ("b/applicazione.txt", manifest("altra")),
        ("c", None),
        ("d.txt", Some(vec![0])),
    ];
    let tree = tree.map(|(path, content)| (path.to_owned(), content));
    let mut packages = Packages::open(
        Memory::with(tree.into()),
        SYSTEM,
        Processor::X86_64,
        project(),
    )
    .unwrap();
    assert_eq!(versions(&packages), [("a".into(), "1.0.0".into())]);
    assert_eq!(packages.installed()[0].key, None);
    let sample = sample("a", "1.0.0", "", 1);
    install(&mut packages, &sample).unwrap();
    assert_eq!(packages.installed()[0].key, Some(sample.key));
}

/// Esegue `action` su `tree` e restituisce tutti gli stati che un'interruzione può lasciare.
fn interruptions(tree: &Tree, action: impl FnOnce(Memory)) -> Vec<Tree> {
    let memory = Memory::with(tree.clone());
    memory.0.borrow_mut().history = Some(vec![tree.clone()]);
    action(memory.clone());
    let mut state = memory.0.borrow_mut();
    state.history.take().unwrap()
}

#[test]
fn an_interruption_never_leaves_half_an_application() {
    let memory = Memory::default();
    let mut packages =
        Packages::open(memory.clone(), SYSTEM, Processor::X86_64, project()).unwrap();
    install(&mut packages, &sample("editor", "1.0.0", "", 1)).unwrap();
    let old = memory.tree();
    let update = sample("editor", "2.0.0", "", 1);
    install(&mut packages, &update).unwrap();
    let new = memory.tree();
    packages.uninstall("editor").unwrap();
    let removed = memory.tree();

    let check = |before: &Tree, after: &Tree, action: &dyn Fn(&mut Packages<Memory>)| {
        let states = interruptions(before, |memory| {
            action(&mut Packages::open(memory, SYSTEM, Processor::X86_64, project()).unwrap());
        });
        assert_eq!(states.last(), Some(after));
        let mut results = [0, 0];
        for state in states {
            // Anche il completamento può essere interrotto, in ogni punto.
            let recoveries = interruptions(&state, |memory| {
                Packages::open(memory, SYSTEM, Processor::X86_64, project()).unwrap();
            });
            for state in recoveries {
                let memory = Memory::with(state);
                Packages::open(memory.clone(), SYSTEM, Processor::X86_64, project()).unwrap();
                let tree = memory.tree();
                assert!(&tree == before || &tree == after, "{:?}", tree.keys());
                results[usize::from(&tree == after)] += 1;
            }
        }
        assert!(results.iter().all(|count| *count > 0), "{results:?}");
    };
    check(&old, &new, &|packages| install(packages, &update).unwrap());
    check(&new, &removed, &|packages| {
        packages.uninstall("editor").unwrap()
    });
    check(&removed, &new, &|packages| {
        install(packages, &update).unwrap()
    });
    for name in [NEW, OLD, SWAP] {
        assert!(!new.contains_key(name));
    }
}

#[test]
fn packages_can_arrive_together() {
    let memory = Memory::default();
    let mut packages =
        Packages::open(memory.clone(), SYSTEM, Processor::X86_64, project()).unwrap();
    let samples: Vec<_> = (0..MAX_INCOMING)
        .map(|place| sample(&format!("app-{place}"), "1.0.0", "", 1))
        .collect();
    for (place, sample) in samples.iter().enumerate() {
        packages.begin(place, &sample.head).unwrap();
    }
    assert_eq!(
        packages.begin(MAX_INCOMING, &samples[0].head).err(),
        Some(Error::Refused(Refusal::Order))
    );
    // Un byte per volta a ognuno.
    for index in 0..samples[0].content.len() {
        for (place, sample) in samples.iter().enumerate() {
            packages
                .receive(place, &sample.content[index..=index])
                .unwrap();
        }
    }
    // Uno si annulla, un altro è alterato: i rimanenti non se ne accorgono.
    packages.cancel(0).unwrap();
    assert_eq!(packages.receive(1, b"altro"), refused(Refusal::Content));
    for (place, sample) in samples.iter().enumerate().skip(2).rev() {
        packages.commit(place, sample.key).unwrap();
    }
    let names: Vec<_> = versions(&packages)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let expected: Vec<_> = (2..MAX_INCOMING)
        .map(|place| format!("app-{place}"))
        .collect();
    assert_eq!(names, expected);
    let is_left = |tree: &Tree| tree.keys().any(|path| path.starts_with(INCOMING));
    assert!(!is_left(&memory.tree()));

    // Il posto si riusa. Ciò che resta dopo un'interruzione si elimina.
    packages.begin(0, &samples[0].head).unwrap();
    packages.begin(1, &samples[1].head).unwrap();
    assert!(is_left(&memory.tree()));
    let packages = Packages::open(memory.clone(), SYSTEM, Processor::X86_64, project()).unwrap();
    assert_eq!(versions(&packages).len(), MAX_INCOMING - 2);
    assert!(!is_left(&memory.tree()));
}

#[test]
fn the_same_application_can_arrive_twice() {
    let mut packages =
        Packages::open(Memory::default(), SYSTEM, Processor::X86_64, project()).unwrap();
    let (old, new) = (
        sample("editor", "1.0.0", "", 1),
        sample("editor", "2.0.0", "", 1),
    );
    for (place, sample) in [&old, &new].into_iter().enumerate() {
        packages.begin(place, &sample.head).unwrap();
        packages.receive(place, &sample.content).unwrap();
    }
    packages.commit(1, new.key).unwrap();
    let version = packages.installed()[0].manifest.version;
    assert_eq!(
        packages.commit(0, old.key),
        refused(Refusal::Older(version))
    );
}
