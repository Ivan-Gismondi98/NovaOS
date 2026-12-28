//! La finestra usata come farebbe una persona, con un servizio finto che conta ciò che gli si chiede di eliminare.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::{RefCell, RefMut};
use std::rc::Rc;
use std::time::Duration;

use nova_display_protocol::{Button, Configuration, EventKind, Modifiers, Point, Scale, Size};
use nova_preferences::Preferences;
use nova_ui::core::{Role, SemanticNode};
use nova_ui::{Application as _, View};
use rusty_disks::protocol::{
    Backups, Destination, Effect, Entry, Failure, Kept, Kind, PathList, Phase, Preview, Reply,
    Request, Rescue, State, Target,
};
use rusty_disks::{Area, Contents, Disk, DiskState, Disks, Drive, Format, Label, Repair, Volume};

const ENTER: u16 = 0x28;
const ESCAPE: u16 = 0x29;
const BACKSPACE: u16 = 0x2a;
const TAB: u16 = 0x2b;
const HOME: u16 = 0x4a;
const RIGHT: u16 = 0x4f;

#[derive(Clone)]
struct Fake(Rc<RefCell<World>>);

/// Servizio con un disco danneggiato. Ogni lavoro finisce alla prima domanda sullo stato dopo quella che lo avvia.
struct World {
    volumes: Vec<Volume>,
    state: State,
    /// Percorsi delle perdite che restano.
    losses: Vec<Vec<u8>>,
    damage: Kept,
    effect: Effect,
    working: Option<Request>,
    /// Esito del prossimo lavoro.
    failure: Option<Failure>,
    rescue: Rescue,
    count: u32,
    /// Problemi che si correggono.
    fixable: u32,
    /// Percorsi eliminati.
    eliminated: Vec<Vec<u8>>,
    asked: Vec<Request>,
    is_stuck: bool,
    is_gone: bool,
    /// Il lavoro che non riesce fa lasciare il volume.
    is_idle: bool,
    /// Byte a cui si può portare il primo volume.
    room: Option<u64>,
    drives: Vec<Drive>,
    /// Volume che si sta preparando, e se riuscirà.
    creating: Option<Volume>,
    is_creation_good: bool,
    created: Vec<(Area, Format, String)>,
    deleted: Vec<Target>,
    contents: Contents,
}

impl World {
    fn next(&mut self) -> u32 {
        self.count += 1;
        self.count
    }

    fn examine(&mut self) {
        self.state.examination = self.next();
        self.state.losses = self.losses.len() as u32;
        self.state.problems = self.state.losses + self.fixable;
    }

    fn finish(&mut self) {
        let Some(request) = self.working.take() else {
            return;
        };
        self.state.phase = Phase::Ready;
        self.state.failure = self.failure.take();
        if self.state.failure.is_some() {
            if matches!(request, Request::Examine(_)) || self.is_idle {
                self.state.phase = Phase::Idle;
            }
            if self.state.failure == Some(Failure::Changed) {
                self.examine();
            }
            return;
        }
        match request {
            Request::Examine(_) => self.examine(),
            Request::Rescue(_) => self.state.rescue = Some(self.rescue),
            Request::Repair => {
                self.fixable = 0;
                self.state.is_pending = false;
                self.examine();
            }
            Request::Preview { index, .. } => {
                self.state.preview = Some(Preview {
                    index,
                    ticket: self.next(),
                    effect: self.effect,
                });
            }
            Request::Eliminate { ticket } => {
                let preview = self.state.preview.take().unwrap();
                assert_eq!(preview.ticket, ticket, "biglietto sbagliato");
                let path = self.losses.remove(preview.index as usize);
                self.eliminated.push(path);
                self.state.eliminated += 1;
                self.examine();
            }
            Request::Extend { sectors } => {
                let volume = &mut self.volumes[0];
                volume.size = sectors * 512;
                volume.target.connection += 10;
                self.state.is_short = false;
                self.examine();
            }
            _ => unreachable!(),
        }
    }
}

impl World {
    fn drive(&mut self, number: u32) -> Option<&mut Drive> {
        let mut drives = self.drives.iter_mut();
        drives.find(|drive| drive.disk.number == number)
    }
}

impl Disks for Fake {
    fn drives(&mut self) -> Vec<Drive> {
        let world = &mut *self.0.borrow_mut();
        let drives = world.drives.clone();
        // Il volume nuovo è pronto dopo che la finestra ha visto prepararlo.
        if let Some(volume) = world.creating.take() {
            let drive = world.drive(volume.disk).unwrap();
            drive.disk.state = DiskState::Readable;
            if world.is_creation_good {
                world.volumes.push(volume);
            }
        }
        drives
    }

    fn create(
        &mut self,
        disk: &Disk,
        area: &Area,
        format: Format,
        label: &Label,
    ) -> Result<(), Failure> {
        let world = &mut *self.0.borrow_mut();
        if let Some(failure) = world.failure.take() {
            return Err(failure);
        }
        world.created.push((*area, format, label.as_str().into()));
        let drive = world.drive(disk.number).unwrap();
        assert_eq!(drive.disk, *disk);
        drive.disk.state = DiskState::Preparing;
        drive.disk.connection += 1;
        let mut new = volume("NUOVO", disk.number, format == Format::Ext4);
        new.target.id = [77; 16];
        new.size = area.sectors * 512;
        world.creating = Some(new);
        Ok(())
    }

    fn delete(&mut self, target: &Target) -> Result<(), Failure> {
        let world = &mut *self.0.borrow_mut();
        if let Some(failure) = world.failure.take() {
            return Err(failure);
        }
        world.deleted.push(*target);
        world.volumes.retain(|volume| volume.target != *target);
        Ok(())
    }

    fn contents(&mut self, _: &Target) -> Contents {
        self.0.borrow().contents.clone()
    }

    fn volumes(&mut self) -> Vec<Volume> {
        self.0.borrow().volumes.clone()
    }

    fn room(&mut self, target: &Target) -> Option<u64> {
        let world = self.0.borrow();
        assert_eq!(*target, world.volumes[0].target);
        world.room
    }

    fn ask(&mut self, request: &Request) -> Option<Reply> {
        let world = &mut *self.0.borrow_mut();
        if world.is_gone {
            return None;
        }
        world.asked.push(*request);
        Some(match *request {
            Request::State => {
                let state = world.state;
                if !world.is_stuck {
                    world.finish();
                }
                Reply::State(state)
            }
            Request::Loss { examination, index } => {
                assert_eq!(examination, world.state.examination, "esame vecchio");
                assert!((index as usize) < world.losses.len());
                Reply::Loss(Entry {
                    number: 100 + index,
                    kind: Some(Kind::File),
                    damage: world.damage,
                    paths: [1, 0],
                })
            }
            Request::Path { index, list, .. } => {
                assert_eq!(list, PathList::Own);
                Reply::Path {
                    is_whole: true,
                    bytes: world.losses[index as usize].clone(),
                }
            }
            Request::Report => Reply::Text("Riparazione 1.txt".into()),
            Request::Folder => Reply::Text("Recupero 1".into()),
            Request::Stop => {
                world.failure = Some(Failure::Stopped);
                world.is_stuck = false;
                Reply::Done
            }
            Request::Close => {
                world.state = State::default();
                Reply::Done
            }
            _ => {
                world.state.phase = match request {
                    Request::Examine(_) => Phase::Examining,
                    Request::Rescue(_) => Phase::Rescuing,
                    Request::Repair => Phase::Repairing,
                    Request::Preview { .. } => Phase::Previewing,
                    Request::Extend { .. } => Phase::Extending,
                    _ => Phase::Eliminating,
                };
                if !matches!(request, Request::Eliminate { .. }) {
                    world.state.preview = None;
                }
                world.working = Some(*request);
                Reply::Done
            }
        })
    }
}

fn volume(name: &str, disk: u32, is_supported: bool) -> Volume {
    Volume {
        name: name.into(),
        target: Target {
            id: [disk as u8; 16],
            connection: disk,
        },
        disk,
        size: 64_000_000_000,
        is_supported,
    }
}

struct Window {
    fake: Fake,
    repair: Repair,
    view: View,
}

impl Window {
    fn new(change: impl FnOnce(&mut World)) -> Self {
        let mut world = World {
            volumes: vec![volume("FOTO", 1, true), volume("CHIAVETTA", 2, false)],
            state: State::default(),
            losses: vec![b"/uno.txt".into(), b"/due.txt".into(), b"/tre.txt".into()],
            damage: Kept::Content {
                size: Some(6),
                readable: 0,
            },
            effect: Effect::Kept {
                size: 6,
                readable: 0,
            },
            working: None,
            failure: None,
            rescue: Rescue {
                files: 12,
                folders: 1,
                bytes: 18_000_000,
                to_check: 3,
                too_large: 0,
                is_whole: false,
            },
            count: 0,
            fixable: 1,
            eliminated: Vec::new(),
            asked: Vec::new(),
            is_stuck: false,
            is_gone: false,
            is_idle: false,
            room: None,
            drives: Vec::new(),
            creating: None,
            is_creation_good: true,
            created: Vec::new(),
            deleted: Vec::new(),
            contents: Contents::Files {
                names: vec!["mare.jpg".into(), "nota.txt".into()],
                count: 7,
                has_backups: false,
            },
        };
        world.state.backups = Backups::Absent;
        change(&mut world);
        let fake = Fake(Rc::new(RefCell::new(world)));
        let mut window = Self {
            repair: Repair::new(Box::new(fake.clone())),
            fake,
            view: View::new(true).unwrap(),
        };
        window.resize(760, 600);
        window
    }

    fn world(&self) -> RefMut<'_, World> {
        self.fake.0.borrow_mut()
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(width, height).unwrap(),
            scale: Scale::new(100).unwrap(),
        }));
    }

    fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.repair, event);
        self.check();
    }

    fn check(&mut self) {
        self.view.invalidate();
        let problems = self.view.state(&self.repair).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Il lavoro in corso finisce, e così quelli che ne seguono.
    fn wait(&mut self) {
        while self.repair.pause() == Some(Duration::from_millis(100)) {
            assert!(self.repair.work());
            self.check();
        }
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.repair)
    }

    fn has_text(&mut self, text: &str) -> bool {
        self.nodes().iter().any(|node| node.name.contains(text))
    }

    fn has_problem(&mut self) -> bool {
        self.nodes().iter().any(|node| node.invalid)
    }

    fn click(&mut self, name: &str) {
        let node = self
            .nodes()
            .into_iter()
            .rfind(|node| {
                let is_usable = matches!(
                    node.role,
                    Role::Button | Role::Radio | Role::ListItem | Role::TextField
                );
                is_usable && node.name.starts_with(name)
            })
            .unwrap_or_else(|| panic!("{name} assente"));
        assert!(!node.disabled, "{name} non disponibile");
        let center = node.bounds.center();
        let unit = Point::UNIT as f32;
        let position = Point {
            x: (center.x * unit) as i32,
            y: (center.y * unit) as i32,
        };
        let time = Duration::ZERO;
        self.send(EventKind::PointerMoved { time, position });
        for is_pressed in [true, false] {
            self.send(EventKind::PointerButton {
                time,
                button: Button::Primary,
                is_pressed,
            });
        }
    }

    fn key(&mut self, code: u16) {
        for is_pressed in [true, false] {
            self.send(EventKind::Key {
                time: Duration::ZERO,
                code,
                is_pressed,
                is_repeated: false,
                modifiers: Modifiers::default(),
            });
        }
    }

    fn examine(&mut self) {
        self.reach("Controlla");
        self.wait();
        assert!(self.has_text("Esito del controllo di «FOTO»"));
    }

    /// Fino alla prima parte irrecuperabile, dopo aver copiato i file.
    fn review(&mut self) {
        self.examine();
        self.click("Copia i file…");
        self.click("Copia");
        self.wait();
        assert!(
            self.has_text("Copiati 12 file, 18,0 MB, nella cartella «Recupero 1» nei Documenti.")
        );
        self.click("Rivedi le parti…");
        self.wait();
    }

    fn eliminated(&self) -> Vec<String> {
        let world = self.world();
        let paths = world.eliminated.iter();
        paths
            .map(|path| String::from_utf8_lossy(path).into())
            .collect()
    }
}

#[test]
fn a_whole_repair_asks_about_every_loss() {
    let mut window = Window::new(|_| {});
    window.review();
    assert!(window.has_text("«uno.txt», 1 di 3"));
    assert!(window.has_text("Posizione: /uno.txt"));
    assert!(window.has_text("Una parte del file è persa: si leggono 0 byte su 6 byte."));
    assert!(window.has_text("con zeri nelle parti perse."));
    window.click("Elimina la parte persa");
    assert!(window.eliminated().is_empty());
    window.click("Continua");
    window.wait();
    assert_eq!(window.eliminated(), ["/uno.txt"]);

    // La scelta non vale per quella dopo: chi preme due volte non elimina altro.
    assert!(window.has_text("«due.txt», 1 di 2"));
    window.click("Continua");
    window.wait();
    assert!(window.has_text("«tre.txt», 2 di 2"));
    window.click("Elimina la parte persa");
    window.click("Continua");
    window.wait();
    assert_eq!(window.eliminated(), ["/uno.txt", "/tre.txt"]);
    assert!(window.has_text("Esito del controllo"));
    assert!(window.has_text(
        "Hai confermato 2 eliminazioni. Il rapporto è nei Documenti: «Riparazione 1.txt»."
    ));

    window.click("Correggi");
    window.wait();
    assert!(window.has_text("Correzione finita."));
    assert!(window.has_text("1 parte non si può recuperare."));
    window.click("Lascia il disco");
    assert_eq!(window.world().asked.last(), Some(&Request::Close));
}

#[test]
fn enter_never_eliminates() {
    let mut window = Window::new(|_| {});
    // Da ogni schermata, qualunque componente abbia il focus all'inizio.
    window.click("Controlla");
    window.wait();
    window.key(ENTER);
    window.wait();
    window.click("Controlla");
    window.wait();
    window.click("Rivedi le parti…");
    assert!(window.has_text("Prima copia i file"));
    window.click("Continua senza copia");
    window.wait();
    for name in ["uno", "due", "tre"] {
        assert!(window.has_text(&format!("«{name}.txt»")), "{name}");
        window.key(ENTER);
        window.click("Continua");
        window.wait();
    }
    assert!(window.has_text("Esito del controllo"));
    assert!(window.eliminated().is_empty());
    let world = window.world();
    let mut asked = world.asked.iter();
    assert!(!asked.any(|request| matches!(request, Request::Eliminate { .. } | Request::Repair)));
}

#[test]
fn the_keyboard_is_enough() {
    let mut window = Window::new(|_| {});
    let focus = |window: &mut Window, name: &str| {
        for _ in 0..12 {
            let mut nodes = window.nodes().into_iter();
            let is_right = |node: &SemanticNode| match name {
                // Non la sezione «Controlla e ripara».
                "Controlla" => node.name == name,
                name => node.name.starts_with(name),
            };
            if nodes.any(|node| node.focused && is_right(&node)) {
                return;
            }
            window.key(TAB);
        }
        panic!("{name} non si raggiunge");
    };
    for name in ["Controlla", "Rivedi le parti…", "Continua senza copia"] {
        focus(&mut window, name);
        window.key(ENTER);
        window.wait();
    }
    focus(&mut window, "Elimina la parte persa");
    window.key(ENTER);
    assert!(window.eliminated().is_empty());
    focus(&mut window, "Continua");
    window.key(ENTER);
    window.wait();
    assert_eq!(window.eliminated(), ["/uno.txt"]);
    window.key(ESCAPE);
    assert!(window.has_text("Esito del controllo"));
    window.key(ESCAPE);
    assert!(window.has_text("Nessun") || window.has_text("Controlla e ripara"));
    assert_eq!(window.eliminated().len(), 1);
}

#[test]
fn what_can_be_eliminated_is_only_what_was_shown() {
    let mut window = Window::new(|_| {});
    window.review();
    window.click("Elimina la parte persa");
    // Il disco cambia dopo che l'utente ha visto.
    window.world().failure = Some(Failure::Changed);
    window.world().losses.remove(0);
    window.click("Continua");
    window.wait();
    assert!(window.eliminated().is_empty());
    assert!(window.has_text("Il disco è cambiato dopo il controllo."));
    window.click("Rivedi le parti…");
    window.wait();
    assert!(window.has_text("«due.txt», 1 di 2"));

    // Se la prova non riesce non si può confermare.
    window.world().failure = Some(Failure::Unsupported);
    window.click("Continua");
    window.wait();
    assert!(window.has_text("«tre.txt», 2 di 2"));
    assert!(!window.has_text("Elimina"));
}

#[test]
fn pending_changes_come_first() {
    let mut window = Window::new(|world| {
        world.state.is_pending = true;
        world.fixable = 0;
    });
    window.examine();
    assert!(window.has_text("prima di decidere sulle parti irrecuperabili va corretto."));
    window.click("Rivedi le parti…");
    window.click("Continua senza copia");
    window.wait();
    assert!(window.has_text("Esito del controllo"));
    window.click("Correggi");
    window.wait();
    window.click("Rivedi le parti…");
    window.wait();
    assert!(window.has_text("«uno.txt», 1 di 3"));
}

#[test]
fn a_missing_disk_or_service_is_told() {
    let mut window = Window::new(|_| {});
    window.review();
    window.click("Elimina la parte persa");
    window.world().volumes.remove(0);
    window.world().failure = Some(Failure::Disk);
    window.click("Continua");
    window.wait();
    assert!(window.has_text("Il disco è stato tolto."));
    assert!(window.has_text("L'ultima eliminazione può non essere finita"));

    let mut window = Window::new(|_| {});
    window.review();
    window.world().is_gone = true;
    window.click("Continua");
    assert!(window.has_text("Il servizio che ripara i dischi si è interrotto."));

    // Mentre qualcun altro usa il disco non si comincia.
    let mut window = Window::new(|world| world.failure = Some(Failure::Busy));
    window.click("Controlla");
    window.wait();
    assert!(window.has_text("Un altro programma sta usando il disco."));
    window.examine();
}

#[test]
fn files_are_saved_even_from_a_disk_that_cannot_be_read_well() {
    let mut window = Window::new(|world| {
        world.volumes.push(volume("ESTERNO", 3, true));
        world.failure = Some(Failure::Disk);
    });
    window.click("FOTO");
    window.click("Controlla");
    // Il servizio tiene il disco anche se non riesce a esaminarlo.
    window.wait();
    assert!(window.has_text("Conviene fermarsi e copiare altrove i file"));
    window.click("Copia i file…");
    window.click("ESTERNO, 64,0 GB");
    window.world().is_stuck = true;
    window.click("Copia");
    assert!(window.has_text("Copiati finora: 0 byte."));
    window.click("Interrompi");
    window.wait();
    assert!(window.has_text("Copia interrotta."));
    window.click("Copia i file…");
    window.world().rescue.too_large = 2;
    window.click("Copia");
    window.wait();
    let target = volume("ESTERNO", 3, true).target;
    let request = Request::Rescue(Destination::Volume(target));
    assert!(window.world().asked.contains(&request));
    assert!(window.has_text("su «ESTERNO»."));
    assert!(window.has_text("Per mancanza di posto 2 file non sono stati copiati"));
}

#[test]
fn a_healthy_disk_and_no_disk() {
    let mut window = Window::new(|world| {
        world.losses.clear();
        world.fixable = 0;
    });
    window.examine();
    assert!(window.has_text("Il disco è a posto: nessun problema."));
    assert!(!window.has_text("Correggi") && !window.has_text("Rivedi"));

    let mut window = Window::new(|world| world.volumes.clear());
    assert!(window.has_text("Nessun disco esterno."));
    window.world().volumes.push(volume("FOTO", 1, true));
    assert!(window.repair.work());
    window.check();
    window.examine();
}

#[test]
fn thousands_of_losses_and_hostile_names() {
    let mut window = Window::new(|world| {
        world.losses = (0..5000)
            .map(|index| format!("/molti/\u{202e}file {index}\n").into_bytes())
            .collect();
        world.state.backups = Backups::Present;
        world.state.is_partial = true;
    });
    window.examine();
    assert!(window.has_text("5000 parti non si possono recuperare"));
    assert!(window.has_text("ci sono copie di sicurezza di NOVA OS"));
    window.click("Rivedi le parti…");
    window.click("Continua senza copia");
    window.wait();
    assert!(window.has_text("«\u{fffd}file 0\u{fffd}», 1 di 5000"));
}

#[test]
fn everything_fits_in_a_small_window_with_large_text() {
    for (width, height) in [(480, 400), (760, 600), (1280, 800)] {
        let mut window = Window::new(|world| {
            world.losses = vec![vec![b'x'; 1000]];
            world.state.backups = Backups::Present;
            world.state.is_partial = true;
        });
        let preferences = Preferences::default().changed("testo = 200%").unwrap();
        let noon = nova_ui::theme::MinuteOfDay::new(12, 0).unwrap();
        window.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
        window.resize(width, height);
        for name in ["Controlla", "Rivedi le parti…", "Continua senza copia"] {
            window.reach(name);
            window.wait();
        }
        window.reach("Non eliminare");

        let mut window = healthy(Some(4_000_000 * MIB), |world| world.state.is_short = true);
        window.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
        window.resize(width, height);
        window.reach("Allunga…");
        window.reach("Allunga");
        window.wait();
        assert_eq!(extensions(&window), [4_000_000 * MIB]);

        let mut window = dividing(150);
        window.world().contents = Contents::Files {
            names: vec!["x".repeat(150); 5],
            count: 1000,
            has_backups: true,
        };
        window.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
        window.resize(width, height);
        for name in ["Spazio libero", "Crea un volume…", "Crea"] {
            window.reach(name);
        }
        window.wait();
        for name in ["FOTO", "Elimina…", "Elimina il volume", "Continua"] {
            window.reach(name);
        }
        assert_eq!(window.world().deleted.len(), 1);
    }
}

impl Window {
    /// Con la tastiera, che porta in vista ciò che non lo è.
    fn reach(&mut self, name: &str) {
        for _ in 0..12 {
            let mut nodes = self.nodes().into_iter();
            let is_right = |node: &SemanticNode| match name {
                // Non la sezione «Controlla e ripara».
                "Controlla" => node.name == name,
                name => node.name.starts_with(name),
            };
            if nodes.any(|node| node.focused && is_right(&node)) {
                self.key(ENTER);
                return;
            }
            self.key(TAB);
        }
        panic!("{name} non si raggiunge");
    }
}

const MIB: u64 = 1 << 20;

/// Volume integro da 48 MiB, che si può allungare fino a `room`.
fn healthy(room: Option<u64>, change: impl FnOnce(&mut World)) -> Window {
    let mut window = Window::new(|world| {
        world.losses.clear();
        world.fixable = 0;
        world.volumes[0].size = 48 * MIB;
        world.room = room;
        change(world);
    });
    window.examine();
    window
}

fn extensions(window: &Window) -> Vec<u64> {
    let world = window.world();
    let requests = world.asked.iter();
    let lengths = requests.filter_map(|request| match request {
        Request::Extend { sectors } => Some(sectors * 512),
        _ => None,
    });
    lengths.collect()
}

#[test]
fn an_intact_volume_can_be_extended() {
    let mut window = healthy(Some(126 * MIB + 512), |_| {});
    window.click("Allunga…");
    assert!(window.has_text("Adesso è di 50,3 MB."));
    assert!(window.has_text("fino a 132,1 MB."));
    assert!(window.has_text("non si può più accorciare"));
    // Uscire non cambia nulla.
    window.key(ESCAPE);
    assert!(window.has_text("Esito del controllo"));
    window.click("Allunga…");
    // All'inizio usa tutto lo spazio. Con la tastiera se ne sceglie meno.
    window.key(TAB);
    while !window
        .nodes()
        .iter()
        .any(|node| node.focused && node.role == Role::Slider)
    {
        window.key(TAB);
    }
    window.key(HOME);
    let slider = window
        .nodes()
        .into_iter()
        .find(|node| node.role == Role::Slider);
    assert_eq!(slider.unwrap().value.as_deref(), Some("58,7 MB"));
    window.key(RIGHT);
    assert!(extensions(&window).is_empty());
    window.click("Allunga");
    window.wait();
    // Un ventesimo dei 70 MiB tra 56 e 126, arrotondato a un MiB intero.
    let [length] = extensions(&window)[..] else {
        panic!("richieste inattese");
    };
    assert!(length == 59 * MIB || length == 60 * MIB, "{length}");
    assert!(window.has_text("Fatto: il volume adesso è di"));
    // Il collegamento nuovo è quello che si può allungare ancora.
    window.click("Allunga…");
    window.click("Allunga");
    window.wait();
    assert_eq!(extensions(&window)[1], 126 * MIB);
    let nodes = window.nodes();
    assert!(!nodes.iter().any(|node| node.name.starts_with("Allunga")));
    // Lasciandolo resta scelto.
    window.click("Lascia il disco");
    window.examine();
}

#[test]
fn only_an_intact_volume_with_room_is_extended() {
    // Troppo poco spazio, oppure un disco che non lo permette.
    for room in [None, Some(48 * MIB), Some(55 * MIB)] {
        let mut window = healthy(room, |_| {});
        assert!(!window.has_text("Allunga"), "{room:?}");
    }
    let mut window = healthy(Some(126 * MIB), |world| world.fixable = 1);
    assert!(!window.has_text("Allunga"));
    window.click("Correggi");
    window.wait();
    assert!(window.has_text("Allunga…"));
}

#[test]
fn an_interrupted_extension_is_completed() {
    let mut window = healthy(None, |world| world.state.is_short = true);
    assert!(window.has_text("Una parte dello spazio del volume non si usa ancora"));
    window.click("Completa…");
    window.click("Completa");
    window.wait();
    assert_eq!(extensions(&window), [48 * MIB]);
    assert!(!window.has_text("Completa"));
}

#[test]
fn a_failed_extension_says_what_changed() {
    let fail = |failure| {
        let mut window = healthy(Some(126 * MIB), |_| {});
        window.click("Allunga…");
        window.world().failure = Some(failure);
        window.click("Allunga");
        window
    };
    let mut window = fail(Failure::Full);
    window.wait();
    assert!(window.has_text("ci sono dei file. Nulla è cambiato."));
    assert!(window.has_text("Esito del controllo"));

    // Il servizio non ha più il volume.
    let mut window = fail(Failure::Busy);
    window.world().is_idle = true;
    window.wait();
    assert!(window.has_text("Un altro volume dello stesso disco è in uso."));
    assert!(window.has_text("Il controllo legge soltanto: non cambia nulla"));

    // Il disco è stato tolto.
    let mut window = fail(Failure::Missing);
    window.world().volumes.remove(0);
    window.wait();
    assert!(window.has_text("dopo il controllo potrai completarlo"));
}

const SECTORS: u64 = MIB / 512;

/// Il primo disco con un volume e dello spazio libero, il secondo con una tabella vecchia.
fn dividing(free: u64) -> Window {
    let drive = |number, free| Drive {
        disk: Disk {
            number,
            connection: 1,
            sectors: 200 * SECTORS,
            state: DiskState::Readable,
        },
        free,
    };
    let mut window = Window::new(|world| {
        let area = Area {
            first: 49 * SECTORS,
            sectors: free * SECTORS,
        };
        world.drives = vec![drive(1, Some(vec![area])), drive(2, None)];
    });
    window.click("Dividi in volumi");
    window
}

#[test]
fn a_volume_is_created_in_the_free_space() {
    let mut window = dividing(150);
    assert!(window.has_text("Questo disco non si può dividere"));
    window.click("Spazio libero");
    window.click("Crea un volume…");
    assert!(window.has_text("Usa lo spazio libero di 157,2 MB."));
    window.key(ESCAPE);
    assert!(window.world().created.is_empty());

    window.click("Crea un volume…");
    window.click("Per le copie di sicurezza");
    window.click("Nome");
    // Con un nome che non si può usare nulla comincia.
    for letter in " a/".chars() {
        window.send(EventKind::Text(letter));
    }
    assert!(window.has_problem());
    window.key(ENTER);
    assert!(window.world().created.is_empty());
    window.key(BACKSPACE);
    assert!(!window.has_problem());
    window.click("Crea");
    assert!(window.has_text("Creazione del volume"));
    // Durante il lavoro non si passa ad altro.
    window.key(ESCAPE);
    assert!(window.has_text("Creazione del volume"));
    window.wait();
    assert!(window.has_text("Fatto: il volume nuovo è di 157,2 MB."));
    let whole = Area {
        first: 49 * SECTORS,
        sectors: 150 * SECTORS,
    };
    assert_eq!(window.world().created, [(whole, Format::Ext4, "a".into())]);

    // Se non riesce, il disco torna senza il volume.
    let mut window = dividing(150);
    window.world().is_creation_good = false;
    window.click("Spazio libero");
    window.click("Crea un volume…");
    window.click("Crea");
    window.wait();
    assert!(window.has_text("Il volume non è stato creato."));
}

#[test]
fn small_spaces_are_not_offered() {
    let mut window = dividing(13);
    assert!(!window.has_text("Spazio libero"));
    // Ci stanno dei file, ma non le copie.
    let mut window = dividing(40);
    window.click("Spazio libero");
    window.click("Crea un volume…");
    let nodes = window.nodes();
    let copies = nodes
        .iter()
        .find(|node| node.name.starts_with("Per le copie"));
    assert!(copies.unwrap().disabled);
}

#[test]
fn a_volume_is_deleted_only_after_a_choice() {
    let mut window = dividing(150);
    window.click("FOTO");
    window.click("Elimina…");
    assert!(window.has_text("Eliminare «FOTO»?"));
    assert!(window.has_text("Contiene: mare.jpg, nota.txt e altri 5."));
    // «Non eliminare» è già scelto.
    window.click("Continua");
    assert!(window.world().deleted.is_empty());
    window.click("Elimina…");
    // Uscire non conferma nulla, e la scelta non resta.
    window.click("Elimina il volume e ciò che contiene");
    window.key(ESCAPE);
    window.click("Elimina…");
    window.click("Continua");
    assert!(window.world().deleted.is_empty());

    window.click("Elimina…");
    window.click("Elimina il volume e ciò che contiene");
    window.click("Continua");
    let target = volume("FOTO", 1, true).target;
    assert_eq!(window.world().deleted, [target]);
    assert!(window.has_text("Il volume non c'è più"));
    assert!(!window.has_text("FOTO"));
}

#[test]
fn a_volume_in_use_or_changed_is_not_deleted() {
    let mut window = dividing(150);
    window.click("FOTO");
    window.world().contents = Contents::Busy;
    window.click("Elimina…");
    assert!(window.has_text("Un volume di questo disco è in uso."));

    window.world().contents = Contents::Unreadable;
    window.click("Elimina…");
    assert!(window.has_text("può contenere dei file"));
    window.click("Elimina il volume");
    // Il disco viene tolto e ricollegato prima della conferma.
    window.world().volumes[0].target.connection += 1;
    window.repair.work();
    window.check();
    assert!(!window.has_text("Eliminare «FOTO»?"));
    assert!(window.has_text("Il disco è stato tolto o è cambiato."));
    assert!(window.world().deleted.is_empty());
}
