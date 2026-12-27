//! Modifiche, confrontate con un modello e controllate dagli strumenti di Linux, anche dopo un'interruzione.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::*;

type Files = FatFileSystem<Memory>;

enum Event {
    Write(usize, Vec<u8>),
    Flush,
}

#[derive(Default)]
struct State {
    data: RefCell<Vec<u8>>,
    events: RefCell<Vec<Event>>,
    is_broken: Cell<bool>,
}

/// Disco che ricorda l'ordine delle scritture.
#[derive(Clone, Default)]
struct Memory(Rc<State>);

impl Memory {
    fn new(data: Vec<u8>) -> Self {
        let disk = Self::default();
        disk.0.data.replace(data);
        disk
    }
}

impl Disk for Memory {
    fn sectors(&self) -> u64 {
        (self.0.data.borrow().len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let start = sector as usize * SECTOR;
        target.copy_from_slice(&self.0.data.borrow()[start..start + target.len()]);
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        if self.0.is_broken.get() {
            return Err(DiskError);
        }
        let start = sector as usize * SECTOR;
        self.0.data.borrow_mut()[start..start + source.len()].copy_from_slice(source);
        let event = Event::Write(start, source.to_vec());
        self.0.events.borrow_mut().push(event);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.0.events.borrow_mut().push(Event::Flush);
        Ok(())
    }
}

const NOW: u64 = 1_798_000_000;

fn mount(disk: &Memory) -> Files {
    let files = Files::mount_to_change(disk.clone(), || NOW).unwrap();
    assert!(!files.is_read_only());
    files
}

fn name(text: &str) -> Name<'_> {
    Name::new(text.as_bytes()).unwrap()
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

/// Volumi vuoti: FAT12, FAT16 e FAT32, anche con settori grandi, ed exFAT.
fn volumes(test: &str) -> Vec<(&'static str, Vec<u8>)> {
    let fat = [
        ("fat12", 2048, &["-c", "2", "-r", "4"][..]),
        ("fat16", 16384, &["-c", "2"]),
        ("fat32", 70000, &["-F", "-c", "1"]),
        ("settori", 32768, &["-M", "2048", "-c", "1"]),
    ];
    let mut volumes: Vec<_> = fat
        .into_iter()
        .map(|(kind, sectors, options)| {
            let directory = Directory::new(&format!("{test}-{kind}"));
            directory.write("disco", &vec![0; sectors * SECTOR]);
            let scale = if options.contains(&"-M") { 4 } else { 1 };
            let sectors = (sectors / scale).to_string();
            let mut arguments = vec!["-T", &sectors, "-h", "64", "-s", "32", "-v", "PROVA"];
            arguments.extend(options);
            arguments.push("::");
            directory.run("mformat", &arguments);
            (kind, std::fs::read(directory.path().join("disco")).unwrap())
        })
        .collect();
    for (kind, cluster) in [("exfat", 512), ("exfat-grande", 4096)] {
        let options = nova_exfat_image::Options {
            length: 4 << 20,
            sector: SECTOR,
            cluster,
            serial: 7,
        };
        volumes.push((kind, nova_exfat_image::build(options, &[]).unwrap()));
    }
    volumes
}

/// Controlla un volume chiuso con lo strumento di Linux, se è installato: nessuna differenza è ammessa.
fn check(test: &str, kind: &str, data: &[u8]) {
    let directory = Directory::new(&format!("{test}-{kind}-controllo"));
    directory.write("disco", data);
    let program = if kind.starts_with("exfat") {
        "fsck.exfat"
    } else {
        "fsck.fat"
    };
    let mut command = Command::new(program);
    let command = command.args(["-n", "disco"]).current_dir(directory.path());
    match command.output() {
        Ok(output) => {
            let text = String::from_utf8_lossy(&output.stdout);
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{kind}: {text}{errors}");
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("{program}: {error}"),
    }
}

/// Contenuto atteso: percorsi con `/`, nulla per le cartelle.
type Model = BTreeMap<String, Option<Vec<u8>>>;

fn read_tree(files: &mut Files) -> Model {
    let mut model = Model::new();
    let mut waiting = vec![(ROOT, String::new())];
    while let Some((directory, path)) = waiting.pop() {
        let mut found = Vec::new();
        let mut add = |name: Name<'_>, node, kind| {
            found.push((String::from_utf8(name.bytes().into()).unwrap(), node, kind));
            true
        };
        files.list(directory, Position::Start, &mut add).unwrap();
        for (name, node, kind) in found {
            let path = format!("{path}/{name}");
            let content = if kind == Kind::Directory {
                waiting.push((node, path.clone()));
                None
            } else {
                Some(read_all(files, node, 40_000))
            };
            assert!(
                model.insert(path, content).is_none(),
                "due volte lo stesso nome"
            );
        }
    }
    model
}

fn node(files: &mut Files, path: &str) -> Node {
    let mut node = ROOT;
    for part in path.split('/').filter(|part| !part.is_empty()) {
        node = files.find(node, name(part)).unwrap().node;
    }
    node
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap()
}

/// File aperto da qualcuno: il numero resta valido anche se viene spostato o rimosso.
struct Held {
    node: Node,
    /// Assente dopo la rimozione, con il contenuto che aveva.
    path: Result<String, Vec<u8>>,
}

struct Session {
    files: Files,
    model: Model,
    held: Vec<Held>,
    /// Percorsi cambiati dopo l'ultimo `sync`.
    touched: BTreeSet<String>,
    random: Random,
}

impl Session {
    fn new(disk: &Memory, seed: u64) -> Self {
        let mut files = mount(disk);
        let model = read_tree(&mut files);
        Self {
            files,
            model,
            held: Vec::new(),
            touched: BTreeSet::new(),
            random: Random(seed),
        }
    }

    fn pick(&mut self, wanted: impl Fn(&Option<Vec<u8>>) -> bool) -> Option<String> {
        let paths: Vec<_> = self
            .model
            .iter()
            .filter(|(_, content)| wanted(content))
            .collect();
        let count = paths.len();
        (count > 0).then(|| paths[self.random.below(count)].0.clone())
    }

    /// Percorso nuovo, o a volte già esistente.
    fn new_path(&mut self) -> String {
        let directory = match self.random.below(3) {
            0 => String::new(),
            _ => self.pick(Option::is_none).unwrap_or_default(),
        };
        let number = self.random.below(40);
        let name = match number % 4 {
            0 => format!("BREVE{number}.TXT"),
            1 => format!("nome {number} più lungo degli altri, perché serve.testo"),
            2 => format!("n{number}"),
            _ => format!("{}{number}", "molto ".repeat(12)),
        };
        format!("{directory}/{name}")
    }

    fn release_removed(&mut self, path: &str, node: Node) {
        let old = self.model.remove(path).flatten().unwrap_or_default();
        let mut is_held = false;
        for held in &mut self.held {
            if held.node == node {
                held.path = Err(old.clone());
                is_held = true;
            }
        }
        if !is_held {
            self.files.release(node).unwrap();
        }
    }

    fn step(&mut self) {
        match self.random.below(16) {
            0..4 => {
                let path = self.new_path();
                let kind = if self.random.below(4) == 0 {
                    Kind::Directory
                } else {
                    Kind::File
                };
                let (parent, last) = split(&path);
                let parent = node(&mut self.files, parent);
                match self.files.create(parent, name(last), kind) {
                    Ok(info) => {
                        assert_eq!((info.kind, info.length), (kind, 0));
                        let content = (kind == Kind::File).then(Vec::new);
                        assert!(self.model.insert(path.clone(), content).is_none());
                    }
                    Err(Error::Exists) => {
                        let same = |other: &String| other.to_lowercase() == path.to_lowercase();
                        assert!(self.model.keys().any(same), "{path}");
                    }
                    Err(Error::Full) => {}
                    Err(error) => panic!("creazione: {error:?}"),
                }
                self.touched.insert(path);
            }
            4..10 => self.change_content(),
            10 | 11 => {
                let Some(path) = self.pick(|_| true) else {
                    return;
                };
                let (parent, last) = split(&path);
                let parent = node(&mut self.files, parent);
                let is_empty = !self
                    .model
                    .keys()
                    .any(|other| other.starts_with(&format!("{path}/")));
                match self.files.remove(parent, name(last)) {
                    Ok(Some(node)) => {
                        assert!(is_empty);
                        self.release_removed(&path, node);
                    }
                    Err(Error::NotEmpty) => assert!(!is_empty),
                    other => panic!("rimozione: {other:?}"),
                }
                self.touched.insert(path);
            }
            12 | 13 => self.rename(),
            14 => {
                let Some(path) = self.pick(Option::is_some) else {
                    return;
                };
                if self.held.len() < 4 {
                    let node = node(&mut self.files, &path);
                    if self.held.iter().all(|held| held.node != node) {
                        self.held.push(Held {
                            node,
                            path: Ok(path),
                        });
                    }
                } else {
                    let index = self.random.below(4);
                    let held = self.held.swap_remove(index);
                    if held.path.is_err() {
                        self.files.release(held.node).unwrap();
                    }
                }
            }
            _ => {
                self.files.sync().unwrap();
                self.touched.clear();
            }
        }
    }

    fn change_content(&mut self) {
        // Un file aperto, anche se rimosso, oppure uno cercato adesso.
        let index = self.random.below(8);
        let (node, mut content, place) = if let Some(held) = self.held.get(index) {
            let content = match &held.path {
                Ok(path) => self.model[path].clone().unwrap(),
                Err(content) => content.clone(),
            };
            (held.node, content, held.path.clone().map_err(|_| index))
        } else {
            let Some(path) = self.pick(Option::is_some) else {
                return;
            };
            let content = self.model[&path].clone().unwrap();
            (node(&mut self.files, &path), content, Ok(path))
        };
        let old = content.len();
        let result = if self.random.below(3) == 0 {
            let length = [
                0,
                self.random.below(old + 1),
                old + self.random.below(20_000),
            ];
            let length = length[self.random.below(3)];
            content.resize(length, 0);
            self.files.set_length(node, length as u64)
        } else {
            let start = [
                old,
                self.random.below(old + 1),
                old + self.random.below(9000),
            ];
            let start = start[self.random.below(3)];
            let most = [600, 30_000][self.random.below(2)];
            let length = 1 + self.random.below(most);
            let value = self.random.below(255) as u8 + 1;
            let data: Vec<u8> = (0..length)
                .map(|index| value ^ (index / 512) as u8)
                .collect();
            content.resize(old.max(start + length), 0);
            content[start..start + length].copy_from_slice(&data);
            self.files.write(node, start as u64, &data)
        };
        if let Ok(path) = &place {
            self.touched.insert(path.clone());
        }
        match result {
            Ok(()) => match place {
                Ok(path) => drop(self.model.insert(path, Some(content))),
                Err(index) => self.held[index].path = Err(content),
            },
            Err(Error::Full) => {}
            Err(error) => panic!("scrittura: {error:?}"),
        }
    }

    fn rename(&mut self) {
        let Some(from) = self.pick(|_| true) else {
            return;
        };
        let to = match self.random.below(4) {
            0 => self.pick(|_| true).unwrap(),
            1 => from
                .to_uppercase()
                .replace("PIÙ", "più")
                .replace("PERCHÉ", "perché"),
            _ => self.new_path(),
        };
        let ((from_parent, from_name), (to_parent, to_name)) = (split(&from), split(&to));
        // Le maiuscole della cartella possono essere cambiate insieme al nome.
        let to_parent = if to_parent.to_lowercase() == from_parent.to_lowercase() {
            from_parent
        } else {
            to_parent
        };
        let to = format!("{to_parent}/{to_name}");
        let nodes = [from_parent, to_parent].map(|path| node(&mut self.files, path));
        let result = self
            .files
            .rename((nodes[0], name(from_name)), (nodes[1], name(to_name)));
        let is_directory = self.model[&from].is_none();
        let same = |path: &&String| path.to_lowercase() == to.to_lowercase();
        let target = self.model.keys().find(same).cloned();
        self.touched.extend([from.clone(), to.clone()]);
        self.touched.extend(target.clone());
        let replaced = match result {
            Ok(replaced) => replaced,
            Err(Error::Invalid) => {
                assert!(
                    is_directory && to.starts_with(&format!("{from}/")),
                    "{from} {to}"
                );
                return;
            }
            Err(Error::Full) => return,
            Err(Error::NotEmpty | Error::IsDirectory | Error::NotDirectory) => {
                assert!(target.is_some_and(|target| self.model[&target].is_none() || is_directory));
                return;
            }
            Err(error) => panic!("spostamento: {error:?}"),
        };
        let target = target.filter(|target| *target != from);
        assert_eq!(replaced.is_some(), target.is_some(), "{from} {to}");
        // Chi viene sostituito lascia il proprio nome, con le sue maiuscole.
        let to = target.unwrap_or(to);
        if let Some(node) = replaced {
            self.release_removed(&to, node);
        }
        let inside = format!("{from}/");
        let moved: Vec<_> = self
            .model
            .keys()
            .filter(|path| **path == from || path.starts_with(&inside))
            .cloned()
            .collect();
        for path in moved {
            let content = self.model.remove(&path).unwrap();
            let new = format!("{to}{}", &path[from.len()..]);
            for held in &mut self.held {
                if held.path.as_ref() == Ok(&path) {
                    held.path = Ok(new.clone());
                }
            }
            self.model.insert(new, content);
        }
    }

    fn check(&mut self) {
        let tree = read_tree(&mut self.files);
        let names = |model: &Model| model.keys().cloned().collect::<Vec<_>>();
        assert_eq!(names(&tree), names(&self.model));
        for (path, content) in &tree {
            assert!(self.model[path] == *content, "contenuto di {path}");
        }
        for held in &self.held {
            let expected = match &held.path {
                Ok(path) => {
                    assert_eq!(node(&mut self.files, path), held.node, "{path}");
                    self.model[path].clone().unwrap()
                }
                Err(content) => content.clone(),
            };
            assert_eq!(
                self.files.info(held.node).unwrap().length,
                expected.len() as u64
            );
            assert!(read_all(&mut self.files, held.node, 5000) == expected);
        }
        check_clusters(&mut self.files);
    }
}

/// Nessun blocco appartiene a due elementi o risulta libero mentre è in uso.
fn check_clusters(files: &mut Files) {
    let mut owners = BTreeMap::new();
    let mut waiting = vec![files.place(ROOT).unwrap()];
    while let Some(place) = waiting.pop() {
        let mut index = 0;
        while let Some(found) = files.find_from(place, index).unwrap() {
            index = found.next;
            let element = files.element(files.changes.node(found.info.node)).unwrap();
            if element.info.kind == Kind::Directory {
                waiting.push(Place::Chain(element.chain));
            } else if element.info.length == 0 {
                continue;
            }
            let count = match element.info.kind {
                Kind::File => {
                    let size = files.blocks.area.cluster_bytes();
                    element.info.length.div_ceil(size) as u32
                }
                _ => files.blocks.count(element.chain).unwrap(),
            };
            for index in 0..count {
                let cluster = files.blocks.cluster(element.chain, index).unwrap().unwrap();
                assert!(
                    !files.blocks.is_free(cluster).unwrap(),
                    "blocco libero in uso"
                );
                // Durante uno spostamento un file può avere due nomi.
                let owner = *owners.entry(cluster).or_insert(element.chain.first);
                assert_eq!(owner, element.chain.first, "blocco di due elementi");
            }
        }
    }
}

#[test]
fn random_changes_match_the_model() {
    for (kind, data) in volumes("casuali") {
        for seed in 1..=6 {
            let disk = Memory::new(data.clone());
            let mut session = Session::new(&disk, seed * 0x9e37_79b9);
            for step in 0..600 {
                session.step();
                if step % 40 == 0 {
                    session.check();
                }
            }
            session.check();
            let free = session.files.space().free;
            for held in session.held.drain(..) {
                if held.path.is_err() {
                    session.files.release(held.node).unwrap();
                }
            }
            assert!(session.files.space().free >= free);
            let free = session.files.space().free;
            session.files.unmount().unwrap();
            let data = disk.0.data.take();
            check("casuali", kind, &data);

            let mut files = mount(&Memory::new(data));
            assert!(!files.changes.was_open);
            assert!(read_tree(&mut files) == session.model, "{kind} {seed}");
            assert_eq!(files.space().free, free);
            let exact = exact_free(&mut files);
            assert_eq!(files.free, exact, "{kind}");
        }
    }
}

fn exact_free(files: &mut Files) -> u64 {
    let end = blocks::FIRST + files.blocks.area.clusters;
    let free = (blocks::FIRST..end).filter(|cluster| files.blocks.is_free(*cluster).unwrap());
    free.count() as u64
}

/// Il disco viene tolto in un momento qualsiasi. Le scritture non ancora svuotate si perdono in parte e in qualsiasi
/// ordine, un settore alla volta.
#[test]
fn an_interruption_never_damages_other_files() {
    for (kind, data) in volumes("interrotti") {
        for seed in 1..=12 {
            let disk = Memory::new(data.clone());
            let mut session = Session::new(&disk, seed * 0x0051_7cc1);
            // Prima un contenuto qualsiasi, poi le modifiche che si interrompono.
            for _ in 0..150 {
                session.step();
            }
            for held in core::mem::take(&mut session.held) {
                if held.path.is_err() {
                    session.files.release(held.node).unwrap();
                }
            }
            session.files.sync().unwrap();
            session.touched.clear();
            let mut start = disk.0.data.borrow().clone();
            let mut saved = session.model.clone();
            disk.0.events.borrow_mut().clear();
            let mut events = 0;
            for _ in 0..40 {
                session.step();
                if session.touched.is_empty() {
                    // Dopo un `sync` si riparte da qui.
                    start = disk.0.data.borrow().clone();
                    saved = session.model.clone();
                    disk.0.events.borrow_mut().clear();
                }
                events = disk.0.events.borrow().len();
            }
            for _ in 0..15 {
                let cut = session.random.below(events + 1);
                let mut data = start.clone();
                let events = disk.0.events.borrow();
                let flushed = events[..cut]
                    .iter()
                    .rposition(|event| matches!(event, Event::Flush));
                for (index, event) in events[..cut].iter().enumerate() {
                    let Event::Write(position, source) = event else {
                        continue;
                    };
                    for (part, source) in (0..).zip(source.chunks(SECTOR)) {
                        let position = position + part * SECTOR;
                        if flushed.is_some_and(|flushed| index < flushed)
                            || session.random.below(2) == 0
                        {
                            data[position..position + source.len()].copy_from_slice(source);
                        }
                    }
                }
                drop(events);
                let mut files = mount(&Memory::new(data));
                check_clusters(&mut files);
                let tree = read_tree(&mut files);
                for (path, content) in &saved {
                    let is_touched = session.touched.iter().any(|touched| {
                        let (path, touched) = (path.to_lowercase(), touched.to_lowercase());
                        path == touched || path.starts_with(&format!("{touched}/"))
                    });
                    if !is_touched {
                        assert!(tree.get(path) == Some(content), "{kind} {seed}: {path}");
                    }
                }
            }
        }
    }
}

#[test]
fn full_and_broken_disks_give_errors() {
    for (kind, data) in volumes("pieni") {
        let disk = Memory::new(data);
        let mut files = mount(&disk);
        let first = files.create(ROOT, name("primo"), Kind::File).unwrap().node;
        files.write(first, 0, b"intatto").unwrap();
        let file = files.create(ROOT, name("grande"), Kind::File).unwrap().node;
        let part = vec![7; 1 << 20];
        let mut length = 0;
        while files.write(file, length, &part).is_ok() {
            length += part.len() as u64;
        }
        let space = files.space();
        assert_eq!(files.write(file, length, &part), Err(Error::Full), "{kind}");
        assert_eq!(files.info(file).unwrap().length, length);
        // Lo spazio rimasto si può usare tutto.
        assert!(space.free < part.len() as u64);
        files
            .write(file, length, &part[..space.free as usize / 2])
            .unwrap();
        files.set_length(file, length + space.free).unwrap();
        assert_eq!(files.write(first, 1 << 20, &[1]), Err(Error::Full));
        assert_eq!(files.set_length(first, u64::MAX), Err(Error::TooLarge));
        assert_eq!(read_all(&mut files, first, 100), b"intatto");
        assert_eq!(files.set_length(file, 10), Ok(()));
        files.sync().unwrap();
        assert!(files.space().free > 1 << 19);

        files.write(first, 0, b"intatto").unwrap();
        disk.0.is_broken.set(true);
        assert_eq!(files.write(first, 0, &[1; 600]), Err(Error::Device));
        disk.0.is_broken.set(false);
        // Non si sa che cosa contenga: serve ricominciare.
        assert_eq!(files.write(first, 0, &[1]), Err(Error::Device));
        assert_eq!(files.sync(), Err(Error::Device));
        drop(files);
        let mut files = mount(&disk);
        assert!(files.changes.was_open);
        let first = files.find(ROOT, name("primo")).unwrap().node;
        assert_eq!(files.info(first).unwrap().length, 7);
    }
}

#[test]
fn many_files_fit_in_a_directory() {
    for (kind, data) in volumes("molti") {
        let disk = Memory::new(data);
        let mut files = mount(&disk);
        let directory = files
            .create(ROOT, name("Foto"), Kind::Directory)
            .unwrap()
            .node;
        // Una cartella dentro l'altra fa crescere la prima in blocchi lontani.
        let other = files
            .create(directory, name("Altre"), Kind::Directory)
            .unwrap()
            .node;
        for index in 0..300 {
            for (directory, label) in [(directory, "IMG simile"), (other, "x")] {
                let text = format!("{label} {index}.jpeg");
                let info = files.create(directory, name(&text), Kind::File).unwrap();
                assert_eq!(files.find(directory, name(&text)), Ok(info));
            }
        }
        let listed = names(&mut files, directory, 1000);
        assert_eq!(listed.len(), 301);
        for index in (0..300).step_by(2) {
            let text = format!("IMG simile {index}.jpeg");
            let node = files.remove(directory, name(&text)).unwrap().unwrap();
            files.release(node).unwrap();
        }
        let free = files.space().free;
        // I posti lasciati liberi si usano di nuovo.
        for index in 0..100 {
            let text = format!("NEW simile {index}.jpeg");
            files.create(directory, name(&text), Kind::File).unwrap();
        }
        assert_eq!(files.space().free, free);
        files.unmount().unwrap();
        check("molti", kind, &disk.0.data.take());
    }
}

#[test]
fn unsuitable_requests_are_refused() {
    for (_, data) in volumes("rifiuti") {
        let mut files = mount(&Memory::new(data));
        let directory = files
            .create(ROOT, name("cartella"), Kind::Directory)
            .unwrap()
            .node;
        let inner = files
            .create(directory, name("dentro"), Kind::Directory)
            .unwrap()
            .node;
        let file = files.create(ROOT, name("file"), Kind::File).unwrap().node;
        for (text, error) in [
            ("a:b", Error::Invalid),
            ("fine.", Error::Invalid),
            ("FILE", Error::Exists),
        ] {
            assert_eq!(files.create(ROOT, name(text), Kind::File), Err(error));
        }
        let moved = files.rename((ROOT, name("cartella")), (inner, name("ciclo")));
        assert_eq!(moved, Err(Error::Invalid));
        assert_eq!(files.write(directory, 0, &[1]), Err(Error::IsDirectory));
        assert_eq!(files.set_length(ROOT, 0), Err(Error::IsDirectory));
        assert_eq!(
            files.create(file, name("a"), Kind::File),
            Err(Error::NotDirectory)
        );
        assert_eq!(files.remove(ROOT, name("assente")), Err(Error::NotFound));
        assert_eq!(files.remove(ROOT, name("cartella")), Err(Error::NotEmpty));
        assert_eq!(files.release(file), Err(Error::Invalid));

        // Una cartella rimossa ma ancora in uso è vuota e non si può riempire.
        let removed = files.remove(directory, name("dentro")).unwrap().unwrap();
        assert_eq!(removed, inner);
        assert_eq!(
            files.list(inner, Position::Start, &mut |_, _, _| true),
            Ok(Position::End)
        );
        assert_eq!(
            files.create(inner, name("a"), Kind::File),
            Err(Error::NotFound)
        );
        files.release(inner).unwrap();
    }
}
