//! L'installazione come la farebbe una persona, con dischi finti che contano le richieste di scrittura.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use nova_display_protocol::{Configuration, EventKind, Scale, Size};
use nova_install_plan::{Mode, Plan, Sizes, inspect};
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR};
use nova_setup::{Computer, Drive, End, Failure, News, Setup};
use nova_ui::core::{Action, SemanticNode};
use nova_ui::{Application as _, View};

const GIB: u64 = (1 << 30) / SECTOR as u64;

#[derive(Default)]
struct World {
    news: VecDeque<News>,
    installed: Vec<(usize, Plan)>,
    looks: usize,
    end: Option<End>,
}

struct Fake(Rc<RefCell<World>>);

impl Computer for Fake {
    fn look(&mut self) {
        self.0.borrow_mut().looks += 1;
    }

    fn take_news(&mut self) -> Option<News> {
        self.0.borrow_mut().news.pop_front()
    }

    fn install(&mut self, number: usize, plan: &Plan) {
        self.0.borrow_mut().installed.push((number, plan.clone()));
    }

    fn end(&mut self, end: End) {
        self.0.borrow_mut().end = Some(end);
    }
}

/// Primo settore di ogni partizione, e quanti ne occupa.
fn drive(number: usize, sectors: u64, partitions: &[(Guid, u64, u64)]) -> Drive {
    let mut disk = std::collections::BTreeMap::new();
    if !partitions.is_empty() {
        let partitions: Vec<_> = (1..)
            .zip(partitions)
            .map(|(id, &(kind, first, sectors))| Partition {
                kind,
                id: Guid::new(id),
                first,
                sectors,
            })
            .collect();
        nova_partition::create(sectors, Guid::new(99), &partitions, |sector, data| {
            disk.insert(sector, *data);
            Ok::<_, ()>(())
        })
        .unwrap();
    }
    let found = inspect(sectors, |sector, target: &mut [u8; SECTOR]| {
        *target = disk.get(&sector).copied().unwrap_or([0; SECTOR]);
        Ok::<_, ()>(())
    });
    let found = found.unwrap();
    let mut next = 1000;
    let mut plan = |mode| {
        Plan::new(found.clone(), mode, &Sizes::for_system(1, 1), || {
            next += 1;
            Guid::new(next)
        })
    };
    Drive {
        number,
        bytes: sectors * SECTOR as u64,
        has_nova: partitions
            .iter()
            .any(|(kind, ..)| *kind == nova_boot_slots::STATE_PARTITION),
        whole: plan(Mode::WholeDisk),
        beside: plan(Mode::FreeSpace),
    }
}

struct User {
    setup: Setup,
    view: View,
    world: Rc<RefCell<World>>,
}

impl User {
    fn new(news: impl IntoIterator<Item = News>) -> Self {
        let world = Rc::new(RefCell::new(World {
            news: news.into_iter().collect(),
            ..World::default()
        }));
        let mut view = View::clear(true).unwrap();
        let mut setup = Setup::new(Box::new(Fake(Rc::clone(&world))));
        let window = Configuration {
            number: 1,
            size: Size::new(700, 700).unwrap(),
            scale: Scale::NORMAL,
        };
        view.handle(&mut setup, EventKind::Configured(window));
        let mut user = Self { setup, view, world };
        user.wait();
        user
    }

    fn wait(&mut self) {
        self.setup.work();
        self.view.invalidate();
    }

    fn tell(&mut self, news: News) {
        self.world.borrow_mut().news.push_back(news);
        self.wait();
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.setup)
    }

    fn has(&mut self, text: &str) -> bool {
        self.nodes().iter().any(|node| node.name.contains(text))
    }

    fn find(&mut self, name: &str) -> SemanticNode {
        let nodes = self.nodes();
        let mut found = nodes
            .into_iter()
            .filter(|node| node.name == name && node.id.is_some());
        found.next().unwrap_or_else(|| panic!("{name} assente"))
    }

    fn is_disabled(&mut self, name: &str) -> bool {
        self.find(name).disabled
    }

    /// Come un clic: un componente disattivato non lo riceve.
    fn click(&mut self, name: &str) {
        let node = self.find(name);
        assert!(!node.disabled, "{name} non si può usare");
        self.setup.act(Action::Activate(node.id.unwrap()));
        self.view.invalidate();
    }

    fn installed(&self) -> usize {
        self.world.borrow().installed.len()
    }
}

const AGREE: &str = "Ho capito: ciò che è elencato andrà perso";

#[test]
fn a_blank_disk_needs_one_confirmation() {
    let mut user = User::new([News::Drives(vec![drive(3, 64 * GIB, &[])])]);
    user.click("Continua");
    assert!(!user.has("Accanto a ciò che c'è"));
    user.click("Continua");
    assert!(user.has("Verrà creato") && !user.has("Verrà cancellato"));
    assert_eq!(user.installed(), 0);
    user.click("Installa");
    assert_eq!(user.world.borrow().installed[0].0, 3);
    user.tell(News::Progress { done: 1, total: 4 });
    assert!(user.has("25%"));
    user.tell(News::Installed([1, 2, 3]));
    assert!(user.has("Versione 1.2.3"));
    user.click("Riavvia");
    assert_eq!(user.world.borrow().end, Some(End::Restart));
}

#[test]
fn data_is_erased_only_after_a_second_confirmation() {
    let windows = Guid::new(0xebd0_a0a2_b9e5_4433_87c0_68b6_b726_99c7);
    let disk = drive(0, 64 * GIB, &[(windows, 2048, 60 * GIB)]);
    let mut user = User::new([News::Drives(vec![disk])]);
    user.click("Continua");
    assert!(user.is_disabled("Accanto a ciò che c'è, nello spazio libero"));
    user.click("Continua");
    assert!(user.has("Partizione 1: dati di Windows"));
    assert!(user.is_disabled("Cancella e installa"));
    // Neppure chi aggira il pulsante può partire.
    user.setup
        .act(Action::Activate(nova_ui::core::WidgetId::new("installa")));
    assert_eq!(user.installed(), 0);
    user.click(AGREE);
    // La conferma non vale più per un riepilogo aperto dopo.
    user.click("Indietro");
    user.click("Continua");
    assert!(user.is_disabled("Cancella e installa"));
    user.click(AGREE);
    user.click("Cancella e installa");
    assert_eq!(user.installed(), 1);
}

#[test]
fn free_space_is_the_first_choice() {
    let disk = drive(0, 128 * GIB, &[(LINUX_DATA, 2048, 20 * GIB)]);
    let small = drive(1, GIB, &[]);
    let mut user = User::new([News::Drives(vec![small, disk])]);
    user.click("Continua");
    assert!(user.is_disabled("Disco 1, 1,0 GB"));
    user.click("Continua");
    assert!(user.has("Resta com'è") && !user.has("Verrà cancellato"));
    user.click("Installa");
    let world = user.world.borrow();
    let (number, plan) = &world.installed[0];
    assert_eq!(*number, 0);
    assert!(plan.steps().iter().all(|step| !step.is_destructive()));
}

#[test]
fn the_user_chooses_among_disks() {
    let mut user = User::new([]);
    user.click("Continua");
    assert!(user.has("Esame dei dischi in corso") && user.is_disabled("Continua"));
    let old = drive(
        1,
        64 * GIB,
        &[(nova_boot_slots::STATE_PARTITION, 2048, 2048)],
    );
    user.tell(News::Drives(vec![drive(0, 64 * GIB, &[]), old]));
    assert!(user.is_disabled("Continua"));
    user.click("Disco 2, 68,7 GB");
    user.click("Su tutto il disco, cancellando ciò che contiene");
    user.click("Continua");
    assert!(user.has("si perdono anche i suoi utenti"));
}

#[test]
fn a_changed_disk_is_examined_again() {
    let disk = drive(0, 64 * GIB, &[]);
    let mut user = User::new([News::Drives(vec![disk.clone()])]);
    user.click("Continua");
    user.click("Continua");
    user.click("Installa");
    user.tell(News::Failed(Failure::Changed));
    assert!(user.has("non ho scritto nulla"));
    user.click("Scegli un disco");
    assert_eq!(user.world.borrow().looks, 1);
    assert!(user.has("Esame dei dischi in corso"));
    user.tell(News::Drives(vec![disk]));
    assert!(!user.is_disabled("Continua"));
}

#[test]
fn nothing_can_be_done_without_the_medium() {
    let mut user = User::new([News::Failed(Failure::Medium)]);
    assert!(user.has("Nessun disco è cambiato") && !user.has("Scegli un disco"));
    user.click("Spegni");
    assert_eq!(user.world.borrow().end, Some(End::ShutDown));
}

/// Il pannello deve stare in uno schermo alto 600 punti anche con molte partizioni.
#[test]
fn every_step_fits_a_small_screen() {
    let many: Vec<_> = (0..30)
        .map(|index| (LINUX_DATA, 2048 * (1 + index), 2048))
        .collect();
    let drives = (0..6)
        .map(|number| drive(number, 64 * GIB, &many))
        .collect();
    let mut user = User::new([News::Drives(drives)]);
    let check = |user: &mut User| {
        let (width, height) = user.view.natural_size(&user.setup);
        let border = 2.0 * f32::from(nova_setup::BORDER);
        assert!(
            width + border <= 800.0 && height + border <= 600.0,
            "{width}x{height}"
        );
    };
    check(&mut user);
    user.click("Continua");
    user.click("Disco 1, 68,7 GB");
    user.click("Su tutto il disco, cancellando ciò che contiene");
    check(&mut user);
    user.click("Continua");
    check(&mut user);
    user.click(AGREE);
    user.click("Cancella e installa");
    check(&mut user);
}
