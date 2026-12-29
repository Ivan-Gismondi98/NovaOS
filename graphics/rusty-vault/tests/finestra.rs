//! La finestra usata come farebbe una persona, con un disco e un orologio finti. La cifratura è quella vera.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::{RefCell, RefMut};
use std::io;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use nova_display_protocol::{Configuration, EventKind, Modifiers, Scale, Size};
use nova_preferences::Preferences;
use nova_ui::core::{Role, SemanticNode};
use nova_ui::{Application as _, ClipboardRequest, View};
use rusty_vault::{Answer, Services, Vault};

const ENTER: u16 = 0x28;
const TAB: u16 = 0x2b;
const PASSWORD: &str = "cavallo batteria graffetta";
const OTHER: &str = "un'altra frase lunga";
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Default)]
struct World {
    file: Option<Vec<u8>>,
    is_broken: bool,
    is_full: bool,
    /// La copia che la finestra di sistema ha salvato.
    copy: Option<(String, Vec<u8>)>,
    is_asked: bool,
    answer: Option<Answer>,
    now: Duration,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<World>>);

impl Services for Fake {
    fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
        let world = self.0.borrow();
        if world.is_broken {
            return Err(io::ErrorKind::Other.into());
        }
        Ok(world.file.clone())
    }

    fn save(&mut self, file: &[u8]) -> io::Result<()> {
        let mut world = self.0.borrow_mut();
        if world.is_full {
            return Err(io::ErrorKind::StorageFull.into());
        }
        world.file = Some(file.to_vec());
        Ok(())
    }

    fn now(&self) -> Duration {
        self.0.borrow().now
    }

    fn date(&self) -> u64 {
        1_800_000_000
    }

    fn ask_place(&mut self, name: &str, file: &[u8]) -> Result<(), String> {
        self.0.borrow_mut().copy = Some((name.into(), file.to_vec()));
        Ok(())
    }

    fn ask_copy(&mut self) -> Result<(), String> {
        self.0.borrow_mut().is_asked = true;
        Ok(())
    }

    fn answer(&mut self) -> Option<Answer> {
        self.0.borrow_mut().answer.take()
    }
}

/// Numeri sempre diversi: alle prove basta.
fn random(target: &mut [u8]) -> io::Result<()> {
    static STATE: AtomicU64 = AtomicU64::new(1);
    for byte in target {
        let mut state = STATE.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed);
        state = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        *byte = (state >> 40) as u8;
    }
    Ok(())
}

struct Window {
    vault: Vault,
    fake: Fake,
    view: View,
}

impl Window {
    fn new(world: World) -> Self {
        Self::open(Fake(Rc::new(RefCell::new(world))))
    }

    fn open(fake: Fake) -> Self {
        let mut window = Self {
            vault: Vault::new(Box::new(fake.clone()), random),
            fake,
            view: View::new(true).unwrap(),
        };
        window.resize(680, 620);
        window
    }

    /// Archivio appena creato, con la sua chiave di recupero.
    fn created() -> (Self, String) {
        let mut window = Self::new(World::default());
        window.write("Nuova password", PASSWORD);
        window.write("Ripetila", PASSWORD);
        window.press("Crea l'archivio");
        window.wait();
        let key = window.recovery();
        window.press("L'ho scritta");
        (window, key)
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
        self.view.handle(&mut self.vault, event);
        self.check();
    }

    fn check(&mut self) {
        self.view.invalidate();
        let problems = self.view.state(&self.vault).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Attende il calcolo di una chiave.
    fn wait(&mut self) {
        while !self.vault.work() {
            thread::sleep(Duration::from_millis(5));
        }
        self.check();
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.vault)
    }

    fn shows(&mut self, text: &str) -> bool {
        self.nodes().iter().any(|node| {
            let problem = node.description.as_deref().unwrap_or_default();
            node.name.contains(text) || problem.contains(text)
        })
    }

    #[track_caller]
    fn see(&mut self, text: &str) {
        let is_shown = self.shows(text);
        let names: Vec<_> = self.nodes().into_iter().map(|node| node.name).collect();
        assert!(is_shown, "{text} assente: {names:?}");
    }

    fn rows(&mut self) -> Vec<String> {
        let nodes = self.nodes().into_iter();
        let nodes = nodes.filter(|node| node.role == Role::ListItem);
        nodes.map(|node| node.name).collect()
    }

    /// Nove gruppi di quattro caratteri.
    fn recovery(&mut self) -> String {
        let mut nodes = self.nodes().into_iter().map(|node| node.name);
        nodes.find(|name| name.split('-').count() == 9).unwrap()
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

    #[track_caller]
    fn reach(&mut self, name: &str) {
        for _ in 0..24 {
            let mut nodes = self.nodes().into_iter();
            if nodes.any(|node| node.focused && node.name.starts_with(name)) {
                return;
            }
            self.key(TAB);
        }
        panic!("{name} non si raggiunge");
    }

    #[track_caller]
    fn press(&mut self, name: &str) {
        self.reach(name);
        self.key(ENTER);
    }

    #[track_caller]
    fn write(&mut self, field: &str, text: &str) {
        self.reach(field);
        for character in text.chars() {
            self.send(EventKind::Text(character));
        }
    }

    #[track_caller]
    fn add(&mut self, title: &str, user: &str, password: &str) {
        self.press("Nuova");
        self.write("Nome", title);
        self.write("Nome utente", user);
        self.write("Password", password);
        self.press("Salva");
        self.press("Indietro");
    }

    #[track_caller]
    fn unlock(&mut self, password: &str) {
        self.write("Password principale", password);
        self.key(ENTER);
        self.wait();
    }

    fn copied(&mut self) -> Option<ClipboardRequest> {
        self.view.take_clipboard_request()
    }
}

#[test]
fn an_archive_is_created_only_after_the_recovery_key_is_written() {
    let mut window = Window::new(World::default());
    window.write("Nuova password", "breve");
    window.press("Crea l'archivio");
    window.see("Servono almeno 12 caratteri");
    window.write("Nuova password", &PASSWORD["breve".len()..]);
    window.press("Crea l'archivio");
    window.see("Le due password sono diverse");
    drop(window);

    let mut window = Window::new(World::default());
    window.write("Nuova password", PASSWORD);
    window.write("Ripetila", PASSWORD);
    window.press("Crea l'archivio");
    window.wait();
    window.recovery();
    assert!(window.world().file.is_none());
    window.world().is_full = true;
    window.press("L'ho scritta");
    window.see("Non si riesce a salvare");
    window.recovery();
    window.world().is_full = false;
    window.press("L'ho scritta");
    window.see("Non c'è ancora nessuna password");
    assert!(window.world().file.is_some());
}

#[test]
fn passwords_are_kept_found_and_copied() {
    let (mut window, _) = Window::created();
    window.add("Posta", "mario", "Zattera-verde-88");
    window.add("Banca", "rossi", "qwerty123");
    window.add("Forum", "mario", "qwerty123");
    assert_eq!(window.rows(), ["Banca", "Forum", "Posta"]);
    window.write("Cerca", "MARIO");
    assert_eq!(window.rows(), ["Forum", "Posta"]);

    window.press("Posta");
    assert!(!window.shows("Zattera-verde-88"));
    window.press("Copia la password");
    let password = ClipboardRequest::CopyBriefly("Zattera-verde-88".into());
    assert_eq!(window.copied(), Some(password));
    window.press("Copia il nome utente");
    assert_eq!(
        window.copied(),
        Some(ClipboardRequest::Copy("mario".into()))
    );
    window.press("Mostra");
    window.see("Zattera-verde-88");
    assert!(!window.shows("Conviene"));
    window.press("Indietro");
    window.press("Forum");
    window.see("La usi anche altrove");
    window.see("tra le più usate");

    // Un'altra finestra trova le stesse cose, ma solo con la password.
    let mut window = Window::open(window.fake.clone());
    window.unlock("sbagliata");
    window.see("Non è quella giusta");
    let mut window = Window::open(window.fake.clone());
    window.unlock(PASSWORD);
    assert_eq!(window.rows(), ["Banca", "Forum", "Posta"]);
}

#[test]
fn an_entry_can_be_changed_and_removed() {
    let (mut window, _) = Window::created();
    window.press("Nuova");
    window.press("Salva");
    window.see("Scrivi un nome");
    window.write("Nome", "Posta");
    window.press("Creane una sicura");
    window.press("Salva");
    window.see("Posta");
    assert!(!window.shows("Conviene"));
    window.press("Modifica");
    window.write("Nome", " di casa");
    window.world().is_full = true;
    window.press("Salva");
    window.see("rimasto come prima");
    window.world().is_full = false;
    window.press("Annulla");
    window.see("Posta");
    assert!(!window.shows("di casa"));
    window.press("Modifica");
    window.write("Nome", " di casa");
    window.press("Salva");
    window.see("Posta di casa");
    window.press("Elimina…");
    window.press("Annulla");
    window.press("Elimina…");
    window.press("Elimina");
    window.see("«Posta di casa» eliminata");
    assert!(window.rows().is_empty());
}

#[test]
fn the_archive_closes_after_five_minutes() {
    let (mut window, _) = Window::created();
    window.add("Posta", "mario", "Zattera-verde-88");
    window.world().now += 4 * MINUTE;
    assert!(!window.vault.work());
    window.press("Posta");
    window.press("Mostra");
    window.world().now += 4 * MINUTE;
    assert!(!window.vault.work());
    window.world().now += MINUTE;
    assert!(window.vault.work());
    window.check();
    window.see("RustyVault è chiuso");
    window.see("cinque minuti");
    assert!(!window.shows("Zattera-verde-88"));
    window.unlock(PASSWORD);
    assert_eq!(window.rows(), ["Posta"]);
    window.press("Chiudi l'archivio");
    window.see("RustyVault è chiuso");

    // Una chiave di recupero mai confermata non vale: si ricomincia.
    let mut window = Window::new(World::default());
    window.write("Nuova password", PASSWORD);
    window.write("Ripetila", PASSWORD);
    window.press("Crea l'archivio");
    window.wait();
    window.world().now += 5 * MINUTE;
    assert!(window.vault.work());
    window.check();
    window.see("in un posto solo");
}

#[test]
fn the_recovery_key_replaces_a_forgotten_password() {
    let (mut window, key) = Window::created();
    window.add("Posta", "mario", "Zattera-verde-88");
    window.press("Chiudi l'archivio");
    window.press("L'ho dimenticata");
    window.write("Chiave di recupero", &key[1..]);
    window.press("Recupera");
    window.see("Non è una chiave di recupero");
    window.press("Indietro");
    window.press("L'ho dimenticata");
    window.write("Chiave di recupero", &key.to_lowercase());
    window.write("Nuova password", OTHER);
    window.write("Ripetila", OTHER);
    window.press("Recupera");
    window.wait();
    let new = window.recovery();
    assert_ne!(new, key);
    window.press("L'ho scritta");
    assert_eq!(window.rows(), ["Posta"]);

    let mut window = Window::open(window.fake.clone());
    window.unlock(PASSWORD);
    window.see("Non è quella giusta");
    let mut window = Window::open(window.fake.clone());
    window.unlock(OTHER);
    assert_eq!(window.rows(), ["Posta"]);

    // Per cambiarla dall'interno serve quella attuale, anche se l'archivio è aperto.
    window.press("Cambia la password principale");
    window.write("Password principale attuale", PASSWORD);
    window.write("Nuova password", PASSWORD);
    window.write("Ripetila", PASSWORD);
    window.press("Cambia");
    window.wait();
    window.see("Non è quella giusta");
}

#[test]
fn a_damaged_or_unreadable_file_is_never_replaced() {
    let mut window = Window::new(World {
        is_broken: true,
        ..World::default()
    });
    window.see("non si riesce a leggere");
    window.key(ENTER);

    let damaged = vec![7; 5000];
    let mut window = Window::new(World {
        file: Some(damaged.clone()),
        ..World::default()
    });
    window.unlock(PASSWORD);
    window.see("alterato o incompleto");
    assert_eq!(window.world().file, Some(damaged));
}

/// Salva una copia e ne restituisce il contenuto.
fn save_copy(window: &mut Window) -> Vec<u8> {
    window.press("Salva una copia…");
    let (name, copy) = window.world().copy.take().unwrap();
    assert!(!window.vault.work());
    window.world().answer = Some(Answer::Saved(name.clone()));
    assert!(window.vault.work());
    window.check();
    window.see(&name);
    copy
}

/// Sceglie una copia nella finestra di sistema.
fn choose(window: &mut Window, button: &str, copy: &[u8]) {
    window.press(button);
    assert!(std::mem::take(&mut window.world().is_asked));
    window.world().answer = Some(Answer::Copy(copy.to_vec()));
    assert!(window.vault.work());
    window.check();
    window.see("Apri la copia");
}

#[test]
fn a_copy_is_used_only_after_it_opens() {
    let (mut window, key) = Window::created();
    window.add("Posta", "mario", "Zattera-verde-88");
    let copy = save_copy(&mut window);
    assert_eq!(window.world().file.as_ref(), Some(&copy));

    // Un computer nuovo.
    let mut window = Window::new(World::default());
    window.press("Ho già una copia…");
    window.world().answer = Some(Answer::Cancelled);
    assert!(window.vault.work());
    window.check();
    window.see("in un posto solo");
    choose(&mut window, "Ho già una copia…", &copy);
    window.unlock(OTHER);
    window.see("Non è quella giusta");
    assert!(window.world().file.is_none());
    window.press("Indietro");
    window.see("in un posto solo");
    choose(&mut window, "Ho già una copia…", &[7; 5000]);
    window.unlock(PASSWORD);
    window.see("Questa copia è alterata o incompleta");
    window.press("Indietro");
    choose(&mut window, "Ho già una copia…", &copy);
    window.world().is_full = true;
    window.unlock(PASSWORD);
    window.see("Non si riesce a salvare");
    window.world().is_full = false;
    window.key(ENTER);
    window.wait();
    assert_eq!(window.rows(), ["Posta"]);
    assert_eq!(window.world().file.as_ref(), Some(&copy));

    // Con la chiave di recupero cambiano le chiavi, e solo dopo la conferma.
    let mut window = Window::new(World::default());
    choose(&mut window, "Ho già una copia…", &copy);
    window.press("L'ho dimenticata");
    window.write("Chiave di recupero", &key);
    window.write("Nuova password", OTHER);
    window.write("Ripetila", OTHER);
    window.press("Recupera");
    window.wait();
    assert!(window.world().file.is_none());
    window.press("L'ho scritta");
    assert_eq!(window.rows(), ["Posta"]);
    window.press("Chiudi l'archivio");
    window.see("RustyVault è chiuso");
    window.unlock(OTHER);
    assert_eq!(window.rows(), ["Posta"]);
}

#[test]
fn a_copy_replaces_only_a_damaged_archive() {
    let (mut window, _) = Window::created();
    let copy = save_copy(&mut window);
    window.press("Chiudi l'archivio");
    assert!(!window.shows("Usa una copia"));
    window.world().file = Some(vec![7; 5000]);
    window.unlock(PASSWORD);
    choose(&mut window, "Usa una copia…", &copy);
    window.press("Indietro");
    window.see("RustyVault è chiuso");
    choose(&mut window, "Usa una copia…", &copy);
    window.unlock(PASSWORD);
    window.see("Non c'è ancora nessuna password");
    assert_eq!(window.world().file.as_ref(), Some(&copy));
}

#[test]
fn everything_fits_in_a_small_window_with_large_text() {
    for (width, height) in [(420, 400), (1280, 800)] {
        let (mut window, _) = Window::created();
        let preferences = Preferences::default().changed("testo = 200%").unwrap();
        let noon = nova_ui::theme::MinuteOfDay::new(12, 0).unwrap();
        window.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
        window.resize(width, height);
        window.add("Posta", "mario", "password");
        window.press("Posta");
        window.press("Elimina…");
        window.press("Annulla");
        window.press("Indietro");
        window.press("Cambia la password principale");
        window.press("Indietro");
        window.press("Chiudi l'archivio");
        window.press("L'ho dimenticata");
        window.press("Indietro");
    }
}
