//! Il vero assistente del supporto, con i dischi delle prove. Per installare: uno troppo piccolo e uno che contiene altro.
//! Per riparare: uno vuoto e uno con NOVA OS che non si avvia.
//!
//! Dimensioni e partizioni sono quelle di `tools/nova-dev`, `installation.rs`: vanno cambiate insieme.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use nova_desktop::Part;
use nova_display_protocol::control::{Program, Rights};
use nova_display_protocol::{Button, EventKind, Modifiers, Panel, Place, Request, Size};
use nova_install_plan::{Mode, Plan, Refusal, Sizes, inspect};
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR};
use nova_preferences::{Applications, Preferences};
use nova_setup::{
    BORDER, Computer, Documents, Drive, End, Existing, Fix, News, Place as Destination, Saved,
    Secrets, Setup, Trouble,
};
use nova_ui::theme::base;
use nova_ui::{Application as _, View};
use nova_window_manager::{ClientId, WindowKey};
use zeroize::Zeroizing;

use crate::comune::{self, Desk, Outcome, SCREEN};
use crate::session::{self, Picture, Session};

const INPUT_READY: &str = "attendi Dispositivi di input pronti: 3";
const ENTER: (u16, &str) = (0x28, "ret");
const NOW: Duration = Duration::ZERO;
const MIB: u64 = (1 << 20) / SECTOR as u64;
const SMALL: u64 = 512 * MIB;
const LARGE: u64 = 20 * 1024 * MIB;
/// Il sistema che si trova già sul disco grande.
const OTHER: Partition = Partition {
    kind: LINUX_DATA,
    id: Guid::new(0xe1),
    first: MIB,
    sectors: 8 * MIB,
};
/// Byte del volume di avvio e di quello dei programmi.
const SYSTEM: [u64; 2] = [64 << 20, 64 << 20];

const VERSION: [u32; 3] = [1, 0, 0];
/// Problemi che `nova-dev` lascia nei documenti.
const PROBLEMS: usize = 1;
/// Chiavetta di `nova-dev`, `installation.rs`, e documento da copiare.
const STICK: u64 = 64 << 20;
const FREE: u64 = STICK - (200 << 10);
const LETTER: u64 = 700_001;
/// Frase dei dati cifrati, e chiave di recupero: la stessa di `nova-setup-test` e di `tools/nova-dev`.
const PHRASE: &str = "otto gatti sul tetto";
const NEW_PHRASE: &str = "nove cani al sole";
const RECOVERY: &str = "7KQ2-M9XV-4TBD-R8HN-C3WF-6JYP-5GSZ";
/// Password del primo utente: `prova-scrivania` si aspetta questa.
const PASSWORD: &str = "cavallo batteria graffetta";

#[derive(Default)]
struct World {
    news: VecDeque<News>,
    fixes: Vec<Fix>,
    unlocks: Vec<String>,
    saves: Vec<(usize, usize)>,
    end: Option<End>,
    secrets: Option<Secrets>,
}

struct Fake(Rc<RefCell<World>>);

impl Computer for Fake {
    fn look(&mut self) {}

    fn take_news(&mut self) -> Option<News> {
        self.0.borrow_mut().news.pop_front()
    }

    fn recovery_key(&mut self) -> Option<Zeroizing<String>> {
        Some(String::from(RECOVERY).into())
    }

    fn install(&mut self, number: usize, _plan: &Plan, secrets: Option<Secrets>) {
        assert_eq!(number, 1, "disco sbagliato");
        self.0.borrow_mut().secrets = secrets;
    }

    fn unlock_documents(&mut self, number: usize, secret: Zeroizing<String>) {
        assert_eq!(number, 1, "disco sbagliato");
        self.0.borrow_mut().unlocks.push(secret.to_string());
    }

    fn check_documents(&mut self, number: usize) {
        assert_eq!(number, 1, "disco sbagliato");
    }

    fn fix(&mut self, number: usize, fix: Fix) {
        assert_eq!(number, 1, "disco sbagliato");
        self.0.borrow_mut().fixes.push(fix);
    }

    fn find_places(&mut self) {}

    fn save_documents(&mut self, number: usize, place: usize) {
        self.0.borrow_mut().saves.push((number, place));
    }

    fn end(&mut self, end: End) {
        self.0.borrow_mut().end = Some(end);
    }
}

fn drive(number: usize, sectors: u64, partitions: &[Partition]) -> Outcome<Drive> {
    let mut disk = std::collections::BTreeMap::new();
    if !partitions.is_empty() {
        nova_partition::create(sectors, Guid::new(0xe0), partitions, |sector, data| {
            disk.insert(sector, *data);
            Ok::<_, ()>(())
        })
        .map_err(|error| format!("{error:?}"))?;
    }
    let found = inspect(sectors, |sector, target: &mut [u8; SECTOR]| {
        *target = disk.get(&sector).copied().unwrap_or([0; SECTOR]);
        Ok::<_, ()>(())
    });
    let found = found.map_err(|()| "disco finto")?;
    let [boot, system] = SYSTEM;
    let mut next = 0x100;
    let mut plan = |mode| {
        Plan::new(
            found.clone(),
            mode,
            &Sizes::for_system(boot, system),
            || {
                next += 1;
                Guid::new(next)
            },
        )
    };
    Ok(Drive {
        number,
        bytes: sectors * SECTOR as u64,
        has_nova: false,
        existing: None,
        whole: plan(Mode::WholeDisk),
        beside: plan(Mode::FreeSpace),
    })
}

struct Room {
    desk: Desk,
    client: ClientId,
    picture: Picture,
    setup: Setup,
    world: Rc<RefCell<World>>,
    size: Size,
    output: PathBuf,
    actions: String,
    /// Ultima frase del lettore, se è acceso.
    phrase: String,
    /// Frasi che la prova lascia finire.
    phrases: String,
}

fn natural_size(view: &View, setup: &Setup) -> Outcome<Size> {
    let (width, height) = view.natural_size(setup);
    let side = |length: f32| length.ceil() as u32 + 2 * u32::from(BORDER);
    Ok(Size::new(side(width), side(height)).ok_or("dimensioni")?)
}

impl Room {
    fn new(output: &Path) -> Outcome<Self> {
        let mut desk = Desk::without_wallpaper()?;
        desk.windows.lock();
        let program = Program {
            rights: Rights {
                is_guard: true,
                ..Rights::default()
            },
            ..Program::new("Installazione")
        };
        let client = desk.windows.connect(program).ok_or("troppi programmi")?;
        let world = Rc::new(RefCell::new(World::default()));
        let setup = Setup::new(Box::new(Fake(Rc::clone(&world))));
        let view = View::clear(true)?;
        let size = natural_size(&view, &setup)?;
        let panel = Panel {
            place: Place::Center,
            border: BORDER,
            gap: 0,
            radius: base::RADIUS_XL as u16,
        };
        let request = Request::OpenPanel {
            window: comune::WINDOW,
            panel,
            size,
        };
        desk.request(client, &request)?;
        Ok(Self {
            desk,
            client,
            picture: Picture::new(comune::WINDOW, view),
            setup,
            world,
            size,
            output: output.into(),
            actions: String::new(),
            phrase: String::new(),
            phrases: String::new(),
        })
    }

    fn line(&mut self, line: &str) {
        self.actions.push_str(line);
        self.actions.push('\n');
    }

    /// Avanza come `nova_ui::run_centered`.
    fn settle(&mut self) -> Outcome {
        for _ in 0..8 {
            let mut configuration = None;
            for event in self.desk.events(self.client) {
                if let EventKind::Configured(new) = event {
                    configuration = Some(new);
                }
                if let EventKind::KeyboardSet { layout, .. } = event {
                    self.setup.keyboard_changed(layout);
                }
                self.picture.view.handle(&mut self.setup, event);
            }
            if self.setup.take_keyboard_request() {
                self.desk.request(self.client, &Request::NextKeyboard)?;
            }
            self.setup.work();
            let size = natural_size(&self.picture.view, &self.setup)?;
            if size != self.size {
                self.size = size;
                let request = Request::Resize(self.picture.window, size);
                self.desk.request(self.client, &request)?;
            }
            if configuration.is_some() || self.picture.is_shown() {
                self.picture
                    .draw(&mut self.desk, self.client, configuration, &self.setup)?;
            }
            self.desk.advance();
        }
        if let Some(text) = self.desk.windows.take_description() {
            self.phrase = text.as_str().into();
        }
        Ok(())
    }

    /// Accende il lettore, che comincia dalla schermata aperta.
    fn turn_reader_on(&mut self) -> Outcome {
        self.line("tasti ctrl meta_l ret");
        self.line("attendi Lettore dello schermo pronto");
        let preferences = Preferences {
            reads_aloud: true,
            ..Preferences::default()
        };
        session::restyle(&mut self.desk, &preferences, 0)?;
        self.settle()
    }

    /// Lascia finire la frase.
    fn listen(&mut self) -> Outcome {
        // Dice più di dieci caratteri al secondo. Prima può finire la frase che questa interrompe.
        let seconds = 5 + self.phrase.chars().count() / 10;
        self.line(&format!("riposa {seconds}"));
        if self.phrase.is_empty() {
            return Err("il lettore non dice nulla".into());
        }
        self.phrases += &std::mem::take(&mut self.phrase);
        self.phrases.push('\n');
        Ok(())
    }

    /// Porta il focus su un componente con Tab.
    fn reach(&mut self, label: &str) -> Outcome {
        for _ in 0..12 {
            let nodes = self.picture.view.semantics(&self.setup);
            if nodes.iter().any(|node| node.focused && node.name == label) {
                return Ok(());
            }
            self.key(0x2b, "tab")?;
        }
        Err(format!("{label} non si raggiunge con la tastiera").into())
    }

    /// Il computer comunica qualcosa, e lo scrive nel registro.
    fn tell(&mut self, news: News, message: &str) -> Outcome {
        self.world.borrow_mut().news.push_back(news);
        self.line(&format!("attendi {message}"));
        self.settle()
    }

    fn click(&mut self, label: &str) -> Outcome {
        let nodes = self.picture.view.semantics(&self.setup);
        let node = nodes
            .iter()
            .find(|node| node.name == label && node.id.is_some() && !node.disabled)
            .ok_or_else(|| format!("{label} assente"))?;
        let center = node.bounds.center();
        let key = WindowKey {
            client: self.client,
            window: self.picture.window,
        };
        let window = self.desk.windows.window(key).ok_or("assistente assente")?;
        let place = window.content_bounds();
        let (x, y) = (center.x as i32 + place.x, center.y as i32 + place.y);
        self.point_at(x, y)?;
        for is_pressed in [true, false] {
            self.line(if is_pressed { "premi" } else { "rilascia" });
            self.desk
                .windows
                .pointer_button(Button::Primary, is_pressed, NOW);
            self.settle()?;
        }
        Ok(())
    }

    fn point_at(&mut self, x: i32, y: i32) -> Outcome {
        self.line(&format!("punta {x} {y}"));
        self.desk.windows.pointer_moved(session::point(x, y), NOW);
        self.settle()
    }

    fn key(&mut self, code: u16, name: &str) -> Outcome {
        self.line(&format!("tasti {name}"));
        for is_pressed in [true, false] {
            self.desk
                .windows
                .key(code, is_pressed, false, Modifiers::default(), NOW);
        }
        self.settle()
    }

    fn press_space(&mut self) -> Outcome {
        self.line("tasti spc");
        self.desk.windows.text(' ');
        self.settle()
    }

    fn write(&mut self, text: &str) -> Outcome {
        for letter in text.chars() {
            self.line(&match letter {
                ' ' => "tasti spc".into(),
                _ => format!("tasti {letter}"),
            });
            self.desk.windows.text(letter);
            self.settle()?;
        }
        Ok(())
    }

    /// Il servizio grafico si interrompe e riparte, senza che l'assistente perda il punto a cui era arrivato.
    fn interrupt_graphics(&mut self) -> Outcome {
        let (x, y) = (SCREEN.0 as i32 - 1, 0);
        self.point_at(x, y)?;
        let last = self.actions.trim_end().rfind('\n');
        self.actions.truncate(last.map_or(0, |end| end + 1));
        self.line(&format!("guasto {x} {y}"));
        Ok(())
    }

    fn look(&mut self, name: &str) -> Outcome {
        self.settle()?;
        self.desk.save(&self.output.join(format!("{name}.bgrx")))?;
        self.line(&format!("guarda-senza-barra {name}"));
        Ok(())
    }
}

/// Installa su un disco che contiene altro, dopo averci ripensato una volta.
pub(crate) fn install(output: &Path) -> Outcome<String> {
    let mut room = Room::new(output)?;
    let drives = vec![drive(0, SMALL, &[])?, drive(1, LARGE, &[OTHER])?];
    room.tell(News::Drives(drives), "Dischi esaminati: 2")?;
    room.look("benvenuto")?;
    // La tastiera basta: il primo pulsante ha già il focus.
    room.key(0x28, "ret")?;
    room.look("accanto")?;
    room.click("Continua")?;
    room.look("si-conserva")?;
    room.click("Indietro")?;
    room.look("di-nuovo")?;
    room.click("Su tutto il disco, cancellando ciò che contiene")?;
    room.look("tutto-il-disco")?;
    room.click("Continua")?;
    room.look("si-cancella")?;
    room.interrupt_graphics()?;
    room.look("dopo-il-guasto")?;
    room.click("Ho capito: ciò che è elencato andrà perso")?;
    room.look("conferma")?;
    room.click("Cancella e installa")?;
    room.line("con-calma");
    room.tell(News::Installed([1, 0, 0]), "NOVA OS installato: 1.0.0")?;
    room.look("installato")?;
    room.click("Riavvia")?;
    if room.world.borrow().end != Some(End::Restart) {
        return Err("il computer non si riavvia".into());
    }
    Ok(room.actions)
}

/// In un computer senza firmware UEFI: accanto a ciò che c'è non si può.
pub(crate) fn install_without_uefi(output: &Path) -> Outcome<String> {
    let mut room = Room::new(output)?;
    let large = Drive {
        beside: Err(Refusal::Firmware),
        ..drive(1, LARGE, &[OTHER])?
    };
    let drives = vec![drive(0, SMALL, &[])?, large];
    room.tell(News::Drives(drives), "Dischi esaminati: 2")?;
    room.look("benvenuto")?;
    room.key(0x28, "ret")?;
    room.look("tutto-il-disco")?;
    room.click("Continua")?;
    room.look("si-cancella")?;
    room.click("Ho capito: ciò che è elencato andrà perso")?;
    room.look("conferma")?;
    room.click("Cancella e installa")?;
    // Una chiavetta USB 2.0 si legge lentamente.
    room.line("attendi-con-calma NOVA OS installato: 1.0.0");
    room.world
        .borrow_mut()
        .news
        .push_back(News::Installed([1, 0, 0]));
    room.look("installato")?;
    room.click("Riavvia")?;
    if room.world.borrow().end != Some(End::Restart) {
        return Err("il computer non si riavvia".into());
    }
    Ok(room.actions)
}

/// Installa cifrando i documenti. Poi il computer riparte dal disco, chiede la frase e lascia creare il primo utente.
pub(crate) fn install_encrypted(output: &Path) -> Outcome<String> {
    let mut room = Room::new(output)?;
    let drives = vec![drive(0, SMALL, &[])?, drive(1, LARGE, &[OTHER])?];
    // Si attende di nuovo dopo il riavvio.
    room.line(INPUT_READY);
    room.tell(News::Drives(drives), "Dischi esaminati: 2")?;
    room.look("benvenuto")?;
    room.key(0x28, "ret")?;
    // Ogni schermata va attesa: i clic arrivano più in fretta di quanto si disegni.
    room.look("dove")?;
    room.click("Su tutto il disco, cancellando ciò che contiene")?;
    room.look("tutto-il-disco")?;
    room.click("Continua")?;
    room.look("si-cancella")?;
    room.click("Cifra documenti e applicazioni (sperimentale)")?;
    room.look("cifra")?;
    room.click("Ho capito: ciò che è elencato andrà perso")?;
    room.look("conferma")?;
    room.click("Continua")?;
    room.look("frase")?;
    room.write("corta")?;
    room.key(0x28, "ret")?;
    room.write("corta")?;
    room.key(0x28, "ret")?;
    room.look("frase-corta")?;
    for _ in "corta".chars() {
        room.key(0x2a, "backspace")?;
    }
    room.write(PHRASE)?;
    room.key(0x2b, "tab")?;
    for _ in "corta".chars() {
        room.key(0x2a, "backspace")?;
    }
    room.write(PHRASE)?;
    room.look("frase-scritta")?;
    room.key(0x28, "ret")?;
    room.look("chiave")?;
    room.click("L'ho copiata")?;
    room.look("riscrivi")?;
    let copy = RECOVERY.replace('-', "").to_lowercase();
    let (first, last) = copy.split_at(copy.len() - 1);
    room.write(first)?;
    room.key(0x28, "ret")?;
    room.look("chiave-sbagliata")?;
    room.write(last)?;
    room.key(0x28, "ret")?;
    let secrets = room.world.borrow_mut().secrets.take();
    let secrets = secrets.ok_or("i dati non si cifrano")?;
    if (&**secrets.phrase, &**secrets.recovery) != (PHRASE, RECOVERY) {
        return Err("frase o chiave diverse da quelle scritte".into());
    }
    // La frase e la chiave si preparano e si provano con un calcolo reso lento apposta.
    room.line("attendi-con-calma NOVA OS installato: 1.0.0");
    room.world
        .borrow_mut()
        .news
        .push_back(News::Installed([1, 0, 0]));
    room.look("installato")?;
    room.click("Riavvia")?;
    let mut actions = room.actions;

    actions += "puntatore-al-centro\n";
    actions += &format!("{INPUT_READY}\n");
    let mut locked = Session::start_at_phrase("accensione", PHRASE, output.into())?;
    let session = &mut locked;
    session.look("frase")?;
    session.write("sette gatti")?;
    session.key(ENTER)?;
    session.line("attendi-con-calma Frase non accettata");
    session.look("errata")?;
    session.click_guard("Cambia la frase")?;
    session.look("cambia")?;
    session.write(PHRASE)?;
    session.key(ENTER)?;
    session.write(NEW_PHRASE)?;
    session.key(ENTER)?;
    session.write(NEW_PHRASE)?;
    session.look("cambia-scritta")?;
    session.key(ENTER)?;
    session.line("attendi-con-calma Frase dei dati cambiata");
    session.line("attendi-con-calma Dati cifrati aperti");
    // Con i dati aperti il sistema ricomincia, e con esso lo schermo.
    actions += &locked.end_at_phrase()?;

    actions += "puntatore-al-centro\n";
    let mut mario = Session::start_at_login("primo", None, output.into())?;
    let session = &mut mario;
    session.look("benvenuto")?;
    session.write("mario")?;
    session.key(ENTER)?;
    session.write(PASSWORD)?;
    session.key(ENTER)?;
    session.write(PASSWORD)?;
    session.key(ENTER)?;
    let mut applications = Applications::initial();
    applications.arrange(&["impostazioni".into()]);
    session.enter("mario", Some(PASSWORD), "", applications)?;
    session.look("scrivania")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")?;
    actions += &mario.end(nova_desktop::End::LogOut)?.0;

    let mut last = Session::start_at_login("ultimo", Some(("", "")), output.into())?;
    last.look("accesso")?;
    last.click_guard("Spegni")?;
    Ok(actions + &last.end_at_login()?)
}

/// Come sopra, con la sola tastiera e ascoltando il lettore dello schermo.
pub(crate) fn install_by_ear(output: &Path) -> Outcome<String> {
    let mut room = Room::new(output)?;
    let drives = vec![drive(0, SMALL, &[])?, drive(1, LARGE, &[OTHER])?];
    room.tell(News::Drives(drives), "Dischi esaminati: 2")?;
    room.look("benvenuto")?;
    room.turn_reader_on()?;
    room.listen()?;
    room.reach("Installa")?;
    room.key(0x28, "ret")?;
    room.look("dove")?;
    room.listen()?;
    room.reach("Su tutto il disco, cancellando ciò che contiene")?;
    room.press_space()?;
    room.look("tutto-il-disco")?;
    room.reach("Continua")?;
    room.key(0x28, "ret")?;
    room.look("si-cancella")?;
    // Ciò che si perderà va detto per intero.
    room.listen()?;
    room.reach("Ho capito: ciò che è elencato andrà perso")?;
    room.press_space()?;
    room.look("conferma")?;
    room.listen()?;
    room.reach("Cancella e installa")?;
    room.key(0x28, "ret")?;
    room.line("con-calma");
    room.tell(News::Installed([1, 0, 0]), "NOVA OS installato: 1.0.0")?;
    room.look("installato")?;
    room.listen()?;
    room.reach("Riavvia")?;
    room.key(0x28, "ret")?;
    if room.world.borrow().end != Some(End::Restart) {
        return Err("il computer non si riavvia".into());
    }
    std::fs::write(room.output.join("frasi.txt"), &room.phrases)?;
    Ok(room.actions)
}

/// Ripara un disco che non si avvia: prima la tabella delle partizioni, poi i documenti e infine il sistema.
/// Con `is_encrypted` i documenti sono cifrati, e si aprono dopo una frase sbagliata.
pub(crate) fn repair(output: &Path, is_encrypted: bool) -> Outcome<String> {
    let with = |existing| -> Outcome<Drive> {
        Ok(Drive {
            has_nova: true,
            existing: Some(existing),
            ..drive(1, SMALL, &[OTHER])?
        })
    };
    let broken = Existing {
        is_table_damaged: true,
        active: None,
        previous: None,
        // Danneggiati anche loro: si aprono solo dopo il controllo.
        has_documents: false,
        is_encrypted,
        is_locked: is_encrypted,
        available: VERSION,
    };
    let opened = Existing {
        is_locked: false,
        ..broken.clone()
    };
    let mended = Existing {
        is_table_damaged: false,
        ..opened.clone()
    };
    let mut room = Room::new(output)?;
    let drives = vec![drive(0, SMALL, &[])?, with(broken.clone())?];
    room.tell(News::Drives(drives), "Dischi esaminati: 2")?;
    room.click("Ripara")?;
    room.look("quale")?;
    room.click("Continua")?;
    room.look("danneggiato")?;
    if is_encrypted {
        room.click("Apri i documenti cifrati")?;
        room.look("frase")?;
        room.write("sette gatti")?;
        room.key(0x28, "ret")?;
        let news = News::Unlocked(Err(Trouble::Secret), Box::new(with(broken)?));
        room.tell(news, "Riparazione non riuscita: WrongSecret")?;
        room.look("frase-errata")?;
        // Come si trova scritta sul foglio, ma senza trattini.
        room.write(&RECOVERY.replace('-', "").to_lowercase())?;
        room.key(0x28, "ret")?;
        let news = News::Unlocked(Ok(()), Box::new(with(opened)?));
        room.tell(news, "Documenti cifrati aperti")?;
        room.look("aperti")?;
    }
    room.click("Copia i documenti")?;
    let stick = Destination {
        name: "COPIE".into(),
        bytes: STICK,
        free: Some(FREE),
    };
    room.tell(News::Places(vec![stick]), "Dischi USB trovati: 1")?;
    room.look("dove-copiare")?;
    room.click("Copia")?;
    let saved = Saved {
        folder: "Documenti di NOVA OS".into(),
        files: 1,
        bytes: LETTER,
        to_check: 0,
        too_large: 0,
    };
    room.tell(News::Saved(Ok(saved)), "Documenti copiati: 1 file")?;
    room.look("documenti-copiati")?;
    room.click("Continua")?;
    room.look("dopo-la-copia")?;
    room.click("Correggi la tabella delle partizioni")?;
    room.look("tabella")?;
    room.click("Correggi")?;
    let news = News::Fixed(Ok(Fix::Table), Box::new(with(mended.clone())?));
    room.tell(news, "Correzione riuscita: Table")?;
    room.look("tabella-corretta")?;
    room.click("Controlla i documenti")?;
    let documents = Documents {
        problems: PROBLEMS,
        losses: Vec::new(),
    };
    let message = format!("Documenti controllati: {PROBLEMS} problemi, 0 irrecuperabili");
    room.tell(News::Checked(Ok(documents)), &message)?;
    room.look("problemi")?;
    room.click("Correggi")?;
    let mended = Existing {
        has_documents: true,
        ..mended
    };
    let news = News::Fixed(Ok(Fix::Documents), Box::new(with(mended.clone())?));
    room.tell(news, "Correzione riuscita: Documents")?;
    room.look("documenti-corretti")?;
    room.click("Reinstalla NOVA OS 1.0.0")?;
    room.look("reinstalla")?;
    room.click("Reinstalla")?;
    room.line("con-calma");
    let installed = Existing {
        active: Some(VERSION),
        ..mended
    };
    let news = News::Fixed(Ok(Fix::System), Box::new(with(installed)?));
    room.tell(news, "Correzione riuscita: System")?;
    room.look("riparato")?;
    let expected = if is_encrypted {
        // Il riavvio dal disco con i dati cifrati è di `install_encrypted`.
        for name in ["computer-riparato", "di-nuovo-inizio"] {
            room.click("Indietro")?;
            room.look(name)?;
        }
        room.click("Spegni")?;
        End::ShutDown
    } else {
        // Il primo pulsante da usare ha già il focus.
        room.key(0x28, "ret")?;
        End::Restart
    };
    let world = room.world.borrow();
    if is_encrypted && world.unlocks.len() != 2 {
        return Err("frase non provata".into());
    }
    if world.saves != [(1, 0)] {
        return Err("documenti non copiati".into());
    }
    if world.end != Some(expected) || world.fixes != [Fix::Table, Fix::Documents, Fix::System] {
        return Err("riparazione incompleta".into());
    }
    drop(world);
    Ok(room.actions)
}
