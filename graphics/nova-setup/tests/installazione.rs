//! Installazione e riparazione come le farebbe una persona, con dischi finti che contano le richieste di scrittura.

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
use nova_setup::{
    Computer, Documents, Drive, End, Existing, Failure, Fix, News, Place, Saved, Secrets, Setup,
    Trouble,
};
use nova_ui::core::{Action, EditCommand, SemanticNode};
use nova_ui::{Application as _, View};
use zeroize::Zeroizing;

const GIB: u64 = (1 << 30) / SECTOR as u64;

#[derive(Default)]
struct World {
    news: VecDeque<News>,
    installed: Vec<(usize, Plan)>,
    secrets: Option<Secrets>,
    looks: usize,
    checks: Vec<usize>,
    unlocks: Vec<(usize, String)>,
    fixes: Vec<(usize, Fix)>,
    searches: usize,
    saves: Vec<(usize, usize)>,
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

    fn recovery_key(&mut self) -> Option<Zeroizing<String>> {
        Some(Zeroizing::new(KEY.into()))
    }

    fn install(&mut self, number: usize, plan: &Plan, secrets: Option<Secrets>) {
        let mut world = self.0.borrow_mut();
        world.installed.push((number, plan.clone()));
        world.secrets = secrets;
    }

    fn unlock_documents(&mut self, number: usize, secret: Zeroizing<String>) {
        let secret = secret.to_string();
        self.0.borrow_mut().unlocks.push((number, secret));
    }

    fn check_documents(&mut self, number: usize) {
        self.0.borrow_mut().checks.push(number);
    }

    fn fix(&mut self, number: usize, fix: Fix) {
        self.0.borrow_mut().fixes.push((number, fix));
    }

    fn find_places(&mut self) {
        self.0.borrow_mut().searches += 1;
    }

    fn save_documents(&mut self, number: usize, place: usize) {
        self.0.borrow_mut().saves.push((number, place));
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
        existing: None,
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

    /// Anche negli errori dei campi e in ciò che contengono.
    fn describes(&mut self, text: &str) -> bool {
        format!("{:?}", self.nodes()).contains(text)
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

    fn write(&mut self, field: &str, text: &str) {
        let id = self.find(field).id.unwrap();
        self.setup.act(Action::Edit(id, EditCommand::SelectAll));
        for letter in text.chars() {
            let command = EditCommand::Insert(letter);
            self.setup.act(Action::Edit(id, command));
        }
        self.view.invalidate();
    }

    fn installed(&self) -> usize {
        self.world.borrow().installed.len()
    }
}

const KEY: &str = "0123-4567-89AB-CDEF-GHJK-MNPQ-RSTV";
const ENCRYPT: &str = "Cifra documenti e applicazioni (sperimentale)";
const AGREE: &str = "Ho capito: ciò che è elencato andrà perso";

#[test]
fn a_blank_disk_needs_one_confirmation() {
    let mut user = User::new([News::Drives(vec![drive(3, 64 * GIB, &[])])]);
    user.click("Installa");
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
    user.click("Installa");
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

/// Il disco cambia solo quando la frase è buona e la chiave di recupero è stata davvero copiata.
#[test]
fn encryption_needs_a_phrase_and_a_copied_key() {
    let mut user = User::new([News::Drives(vec![drive(3, 64 * GIB, &[])])]);
    user.click("Installa");
    user.click("Continua");
    user.click(ENCRYPT);
    user.click("Continua");
    for (phrase, again, problem) in [
        ("corta", "corta", "almeno 12"),
        ("abababababababab", "abababababababab", "più vari"),
        ("quattro gatti neri", "quattro gatti ner", "diverse"),
    ] {
        user.write("Frase", phrase);
        user.write("Ripeti la frase", again);
        user.click("Continua");
        assert!(user.describes(problem), "{problem}");
        assert!(!user.has("0123"));
    }
    user.write("Ripeti la frase", "quattro gatti neri");
    assert!(!user.describes("quattro"));
    user.click("Continua");
    assert!(user.has("0123 4567 89AB CDEF") && user.has("GHJK MNPQ RSTV"));
    user.click("L'ho copiata");
    user.write("Chiave di recupero", "0123 4567 89AB CDEF GHJK MNPQ RSTW");
    user.click("Installa");
    assert!(user.describes("Non è la chiave"));
    assert_eq!(user.installed(), 0);
    // Tornando a guardarla resta la stessa.
    user.click("Indietro");
    assert!(user.has("0123 4567 89AB CDEF"));
    user.click("L'ho copiata");
    user.write("Chiave di recupero", "0123 4567 89ab cdef ghjk mnpq rstv");
    user.click("Installa");
    let world = user.world.borrow();
    assert_eq!(world.installed.len(), 1);
    let secrets = world.secrets.as_ref().unwrap();
    assert_eq!(
        (&**secrets.phrase, &**secrets.recovery),
        ("quattro gatti neri", KEY)
    );
}

#[test]
fn encryption_can_be_given_up() {
    let windows = Guid::new(0xebd0_a0a2_b9e5_4433_87c0_68b6_b726_99c7);
    let disk = drive(0, 64 * GIB, &[(windows, 2048, 60 * GIB)]);
    let mut user = User::new([News::Drives(vec![disk])]);
    user.click("Installa");
    user.click("Continua");
    user.click(ENCRYPT);
    user.click(AGREE);
    user.click("Continua");
    user.write("Frase", "quattro gatti neri");
    user.click("Indietro");
    // Anche la conferma va data di nuovo.
    assert!(user.is_disabled("Continua"));
    user.click(ENCRYPT);
    user.click(AGREE);
    user.click("Cancella e installa");
    assert_eq!(user.installed(), 1);
    assert!(user.world.borrow().secrets.is_none());
}

#[test]
fn free_space_is_the_first_choice() {
    let disk = drive(0, 128 * GIB, &[(LINUX_DATA, 2048, 20 * GIB)]);
    let small = drive(1, GIB, &[]);
    let mut user = User::new([News::Drives(vec![small, disk])]);
    user.click("Installa");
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
    user.click("Installa");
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

/// Invio basta anche se l'esame finisce dopo l'apertura dell'elenco.
#[test]
fn a_disk_found_later_gets_the_focus() {
    let mut user = User::new([]);
    user.click("Installa");
    user.tell(News::Drives(vec![drive(0, 64 * GIB, &[])]));
    let nodes = user.nodes();
    let focused = nodes.iter().find(|node| node.focused).unwrap();
    assert_eq!(focused.name, "Continua");
}

/// Vale anche per l'elenco dei dischi da riparare.
#[test]
fn an_installation_found_later_gets_the_focus() {
    let mut user = User::new([]);
    user.click("Ripara");
    user.tell(News::Drives(vec![blank(), intact()]));
    let nodes = user.nodes();
    let focused = nodes.iter().find(|node| node.focused).unwrap();
    assert_eq!(focused.name, "Continua");
}

#[test]
fn a_changed_disk_is_examined_again() {
    let disk = drive(0, 64 * GIB, &[]);
    let mut user = User::new([News::Drives(vec![disk.clone()])]);
    user.click("Installa");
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
    user.click("Installa");
    user.click("Disco 1, 68,7 GB");
    user.click("Su tutto il disco, cancellando ciò che contiene");
    check(&mut user);
    user.click("Continua");
    check(&mut user);
    user.click(AGREE);
    user.click("Cancella e installa");
    check(&mut user);
}

/// Un disco con NOVA OS che non si avvia.
fn broken() -> Drive {
    Drive {
        existing: Some(Existing {
            is_table_damaged: true,
            active: None,
            previous: None,
            has_documents: true,
            is_encrypted: false,
            is_locked: false,
            available: [1, 2, 3],
        }),
        ..drive(
            2,
            64 * GIB,
            &[(nova_boot_slots::STATE_PARTITION, 2048, 2048)],
        )
    }
}

fn intact() -> Drive {
    let mut drive = broken();
    drive.existing = Some(Existing {
        is_table_damaged: false,
        active: Some([1, 2, 0]),
        previous: Some([1, 1, 0]),
        has_documents: true,
        is_encrypted: false,
        is_locked: false,
        available: [1, 2, 3],
    });
    drive
}

fn repair(drive: Drive) -> User {
    let mut user = User::new([News::Drives(vec![blank(), drive])]);
    user.click("Ripara");
    user.click("Continua");
    user
}

fn blank() -> Drive {
    drive(0, 64 * GIB, &[])
}

#[test]
fn the_table_comes_first() {
    let mut user = repair(broken());
    assert!(user.has("non dice più quale versione"));
    assert!(user.is_disabled("Controlla i documenti"));
    assert!(user.is_disabled("Reinstalla NOVA OS 1.2.3"));
    user.click("Correggi la tabella delle partizioni");
    assert!(user.world.borrow().fixes.is_empty());
    user.click("Correggi");
    assert_eq!(user.world.borrow().fixes, [(2, Fix::Table)]);
    user.tell(News::Fixed(Ok(Fix::Table), Box::new(intact())));
    assert!(user.has("è a posto") && user.has("Si avvia la versione 1.2.0"));
    assert!(!user.has("Correggi la tabella delle partizioni"));
}

#[test]
fn every_repair_is_confirmed() {
    let mut user = repair(intact());
    user.click("Torna alla versione 1.1.0");
    user.click("Indietro");
    user.click("Reinstalla NOVA OS 1.2.3");
    assert!(user.has("La versione 1.2.0, che si avvia adesso, resta"));
    assert!(user.world.borrow().fixes.is_empty());
    user.click("Reinstalla");
    assert_eq!(user.world.borrow().fixes, [(2, Fix::System)]);
    user.tell(News::Progress { done: 1, total: 2 });
    assert!(user.has("50%") && !user.has("Riavvia"));
    user.tell(News::Fixed(Err(Trouble::Disk), Box::new(intact())));
    assert!(user.has("Puoi riprovare"));
    user.click("Reinstalla NOVA OS 1.2.3");
    user.click("Reinstalla");
    user.tell(News::Fixed(Ok(Fix::System), Box::new(intact())));
    user.click("Riavvia");
    assert_eq!(user.world.borrow().end, Some(End::Restart));
}

#[test]
fn documents_are_never_erased() {
    let mut user = repair(intact());
    user.click("Controlla i documenti");
    assert_eq!(user.world.borrow().checks, [2]);
    let lost = Documents {
        problems: 5,
        losses: vec!["/lettera.txt: si leggono 0 B su 700 kB".into()],
    };
    user.tell(News::Checked(Ok(lost)));
    assert!(user.has("/lettera.txt") && user.has("non elimino nulla"));
    // Neppure chi aggira il pulsante può scrivere.
    user.setup
        .act(Action::Activate(nova_ui::core::WidgetId::new("conferma")));
    assert!(user.world.borrow().fixes.is_empty());
    user.click("Indietro");
    user.click("Controlla i documenti");
    user.tell(News::Checked(Ok(Documents {
        problems: 5,
        losses: Vec::new(),
    })));
    user.click("Correggi");
    assert_eq!(user.world.borrow().fixes, [(2, Fix::Documents)]);
}

#[test]
fn a_check_does_not_outlive_a_repair() {
    let mut user = repair(intact());
    user.click("Controlla i documenti");
    user.tell(News::Checked(Ok(Documents {
        problems: 1,
        losses: Vec::new(),
    })));
    user.click("Correggi");
    user.tell(News::Fixed(
        Err(Trouble::Changed),
        Box::new(drive(2, 1, &[])),
    ));
    // NOVA OS non si riconosce più: resta solo la scelta del disco.
    assert!(user.has("non ho scritto nulla") && user.is_disabled("Continua"));
}

#[test]
fn only_known_installations_can_be_repaired() {
    let part = Drive {
        existing: None,
        ..broken()
    };
    let mut user = User::new([News::Drives(vec![part])]);
    user.click("Ripara");
    assert!(user.is_disabled("Continua"));
    assert!(user.is_disabled("Disco 1, 68,7 GB"));
    user.click("Indietro");
    user.click("Installa");
    assert!(!user.is_disabled("Continua"));
}

fn place(name: &str, free: Option<u64>) -> Place {
    Place {
        name: name.into(),
        bytes: 8_000_000_000,
        free,
    }
}

/// Si può fare anche con la tabella danneggiata, prima di correggere qualcosa.
#[test]
fn documents_can_be_saved_first() {
    let mut user = repair(broken());
    user.click("Copia i documenti");
    assert_eq!(user.world.borrow().searches, 1);
    assert!(user.is_disabled("Copia") && user.is_disabled("Cerca di nuovo"));
    user.tell(News::Places(Vec::new()));
    assert!(user.has("Nessun disco USB adatto") && user.is_disabled("Copia"));
    user.click("Cerca di nuovo");
    assert_eq!(user.world.borrow().searches, 2);
    let places = vec![place("Windows", None), place("", Some(5_000_000_000))];
    user.tell(News::Places(places));
    assert!(user.is_disabled("Windows"));
    assert!(user.has("Disco USB senza nome"));
    user.click("Copia");
    assert_eq!(user.world.borrow().saves, [(2, 1)]);
    user.tell(News::Copied(1_500_000));
    user.tell(News::Copied(500_000));
    assert!(user.has("2,0 MB") && !user.has("Indietro"));
    user.tell(News::Saved(Ok(Saved {
        folder: "Documenti di NOVA OS".into(),
        files: 12,
        bytes: 2_000_000,
        to_check: 0,
        too_large: 0,
    })));
    assert!(user.has("al sicuro") && user.has("12 file copiati, 2,0 MB"));
    user.click("Continua");
    user.click("Correggi la tabella delle partizioni");
    assert!(user.world.borrow().fixes.is_empty());
}

#[test]
fn a_failed_copy_can_be_repeated() {
    let mut user = repair(intact());
    user.click("Controlla i documenti");
    let losses = vec!["/lettera.txt: si leggono 0 B su 700 kB".into()];
    let documents = Documents {
        problems: 1,
        losses,
    };
    user.tell(News::Checked(Ok(documents)));
    user.click("Copia i documenti");
    let places = vec![place("Uno", Some(1)), place("Due", Some(2))];
    user.tell(News::Places(places.clone()));
    // Tra due la scelta è dell'utente.
    assert!(user.is_disabled("Copia"));
    user.click("Due");
    user.click("Copia");
    user.tell(News::Saved(Err(Trouble::Place)));
    assert!(user.has("La copia non è finita"));
    assert_eq!(user.world.borrow().searches, 2);
    user.tell(News::Places(places));
    assert!(user.has("La copia non è finita"));
    user.click("Uno");
    user.click("Copia");
    assert_eq!(user.world.borrow().saves, [(2, 1), (2, 0)]);
    user.tell(News::Saved(Ok(Saved {
        folder: "Documenti di NOVA OS 2".into(),
        files: 3,
        bytes: 1,
        to_check: 2,
        too_large: 1,
    })));
    assert!(user.has("2 elementi") && user.has("è finito il posto"));
}

/// Finché i documenti sono cifrati si può reinstallare il sistema, ma non toccarli.
#[test]
fn encrypted_documents_are_opened_before_anything_else() {
    let mut locked = intact();
    if let Some(existing) = &mut locked.existing {
        existing.is_encrypted = true;
        existing.is_locked = true;
        existing.has_documents = false;
    }
    let mut opened = intact();
    if let Some(existing) = &mut opened.existing {
        existing.is_encrypted = true;
    }
    let mut user = repair(locked.clone());
    assert!(user.has("I documenti sono cifrati"));
    assert!(user.is_disabled("Copia i documenti") && user.is_disabled("Controlla i documenti"));

    user.click("Apri i documenti cifrati");
    user.click("Apri");
    assert!(user.describes("Scrivi la frase") && user.world.borrow().unlocks.is_empty());
    user.write("Frase o chiave di recupero", "sbagliata");
    assert!(!user.describes("sbagliata"));
    user.click("Apri");
    assert!(user.has("Controllo della frase"));
    user.tell(News::Unlocked(Err(Trouble::Secret), Box::new(locked)));
    assert!(user.describes("Frase errata"));
    user.write("Frase o chiave di recupero", "giusta");
    user.click("Apri");
    user.tell(News::Unlocked(Ok(()), Box::new(opened)));
    assert_eq!(
        user.world.borrow().unlocks,
        [(2, "sbagliata".into()), (2, "giusta".into())]
    );
    assert!(user.has("I documenti si aprono") && user.describes("dove non saranno cifrati"));
    assert!(!user.has("Apri i documenti cifrati"));
    user.click("Controlla i documenti");
    assert_eq!(user.world.borrow().checks, [2]);
}
