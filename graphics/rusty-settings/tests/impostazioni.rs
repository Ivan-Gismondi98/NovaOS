//! Ciò che le impostazioni mostrano e chiedono, senza il sistema.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use nova_display_protocol::{
    Button, Configuration, EventKind, Modifiers, Point, Scale, Size, TransparencyCost,
};
use nova_interaction::Operation;
use nova_permissions::Resource;
use nova_preferences::{Appearance, Gestures, Preferences, Transparency};
use nova_ui::Application as _;
use nova_ui::View;
use nova_ui::core::{Role, SemanticNode};
use nova_ui::theme::MinuteOfDay;
use rusty_settings::{Entry, Grant, Page, Permission, Services, Settings};

/// Ciò che i servizi finti ricordano.
#[derive(Default)]
struct World {
    preferences: Preferences,
    gestures: Gestures,
    applications: Vec<Entry>,
    changes: usize,
    /// Motivo con cui rifiutano ogni richiesta.
    fault: Option<&'static str>,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<World>>);

impl Services for Fake {
    fn preferences(&mut self) -> Result<Preferences, String> {
        let world = self.0.borrow();
        world
            .fault
            .map_or(Ok(world.preferences), |fault| Err(fault.into()))
    }

    fn change(&mut self, text: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if let Some(fault) = world.fault {
            return Err(fault.into());
        }
        world.preferences = world.preferences.changed(text).unwrap();
        world.changes += 1;
        Ok(())
    }

    fn gestures(&mut self) -> Result<Gestures, String> {
        let world = self.0.borrow();
        world
            .fault
            .map_or(Ok(world.gestures.clone()), |fault| Err(fault.into()))
    }

    fn change_gestures(&mut self, text: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if let Some(fault) = world.fault {
            return Err(fault.into());
        }
        world.gestures = world.gestures.changed(text).unwrap();
        world.changes += 1;
        Ok(())
    }

    fn applications(&mut self) -> Vec<Entry> {
        self.0.borrow().applications.clone()
    }

    fn choose(&mut self, name: &str, resource: Resource, is_allowed: bool) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if let Some(fault) = world.fault {
            return Err(fault.into());
        }
        let mut entries = world.applications.iter_mut();
        let entry = entries.find(|entry| entry.name == name).unwrap();
        let mut permissions = entry.permissions.iter_mut();
        let permission = permissions.find(|permission| permission.resource == resource);
        permission.unwrap().grant = if is_allowed {
            Grant::Allowed
        } else {
            Grant::Denied
        };
        Ok(())
    }

    fn facts(&mut self) -> Vec<(String, String)> {
        vec![("Versione".into(), "1.2.3".into())]
    }
}

/// Finestra delle impostazioni.
struct Window {
    world: Rc<RefCell<World>>,
    settings: Settings,
    view: View,
}

impl Window {
    fn new(world: World) -> Self {
        let fake = Fake(Rc::new(RefCell::new(world)));
        let world = fake.0.clone();
        let mut window = Self {
            world,
            settings: Settings::new(Box::new(fake)),
            view: View::new(true).unwrap(),
        };
        window.style("");
        // Alta abbastanza da mostrare ogni pagina intera.
        window.resize(860, 1400);
        window
    }

    fn style(&mut self, text: &str) {
        let noon = MinuteOfDay::new(12, 0).unwrap();
        let preferences = Preferences::default().changed(text).unwrap();
        self.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(width, height).unwrap(),
            scale: Scale::new(100).unwrap(),
        }));
    }

    fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.settings, event);
        self.view.invalidate();
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.settings)
    }

    fn node(&mut self, role: Role, name: &str) -> SemanticNode {
        let nodes = self.nodes();
        let mut found = nodes
            .iter()
            .filter(|node| node.role == role && node.name == name);
        match found.next() {
            Some(node) => node.clone(),
            None => panic!("{name} assente da {nodes:#?}"),
        }
    }

    fn has(&mut self, name: &str) -> bool {
        self.nodes().iter().any(|node| node.name.contains(name))
    }

    fn click_at(&mut self, x: f32, y: f32) {
        let unit = Point::UNIT as f32;
        let position = Point {
            x: (x * unit) as i32,
            y: (y * unit) as i32,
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

    fn click(&mut self, role: Role, name: &str) {
        let center = self.node(role, name).bounds.center();
        self.click_at(center.x, center.y);
    }

    /// Preme un punto di un cursore, da 0 a 1.
    fn slide(&mut self, name: &str, value: f32) {
        let bounds = self.node(Role::Slider, name).bounds;
        self.click_at(bounds.x + bounds.width * value, bounds.center().y);
    }

    fn write(&mut self, text: &str) {
        for letter in text.chars() {
            self.send(EventKind::Text(letter));
        }
    }

    fn enter(&mut self) {
        for is_pressed in [true, false] {
            self.send(EventKind::Key {
                time: Duration::ZERO,
                code: 0x28,
                is_pressed,
                is_repeated: false,
                modifiers: Modifiers::default(),
            });
        }
    }

    fn preferences(&self) -> Preferences {
        self.world.borrow().preferences
    }
}

fn entry(name: &str, permissions: &[(Resource, Grant)]) -> Entry {
    Entry {
        name: name.to_lowercase(),
        title: name.into(),
        permissions: permissions
            .iter()
            .map(|(resource, grant)| Permission {
                resource: *resource,
                reason: format!("Serve a {name}."),
                grant: *grant,
            })
            .collect(),
    }
}

#[test]
fn every_choice_is_saved_at_once() {
    let mut window = Window::new(World::default());
    assert_eq!(window.settings.page(), Page::Look);
    assert!(!window.has("Chiara dalle"));
    window.click(Role::Radio, "Automatica");
    assert_eq!(window.preferences().appearance, Appearance::Automatic);
    window.slide("Scura dalle", 0.5);
    assert_eq!(window.preferences().dark_from.minutes() % 15, 0);
    window.slide("Scura dalle", 0.0);
    assert_eq!(window.preferences().dark_from.minutes(), 0);
    window.click(Role::Radio, "NOVA Deep Blue");
    window.click(Role::Radio, "Viola");
    window.click(Role::Switch, "Contrasto aumentato");
    window.slide("Dimensione del testo", 0.5);
    let percent = window.preferences().text_scale.percent();
    assert!(
        (101..200).contains(&percent) && percent.is_multiple_of(5),
        "{percent}"
    );
    window.slide("Dimensione del testo", 0.99);
    window.click(Role::Radio, "Ridotte");
    let expected = "tema-scuro = deep-blue\naspetto = automatico\nscuro-dalle = 00:00\ncolore = #8250df\n\
                    contrasto = aumentato\ntesto = 200%\nmovimento = ridotto";
    assert_eq!(
        window.preferences(),
        Preferences::default().changed(expected).unwrap()
    );
    // Il servizio non riceve ciò che vale già.
    let changes = window.world.borrow().changes;
    window.click(Role::Radio, "Ridotte");
    assert_eq!(window.world.borrow().changes, changes);

    window.click(Role::Button, "Ripristina i valori iniziali");
    assert_eq!(window.preferences(), Preferences::default());
}

#[test]
fn a_page_resets_only_its_own_choices() {
    let mut window = Window::new(World::default());
    window.click(Role::Radio, "Scura");
    window.click(Role::NavigationItem, "Scrivania");
    window.click(Role::Radio, "A sinistra");
    window.click(Role::Button, "Ripristina i valori iniziali");
    let expected = Preferences::default().changed("aspetto = scuro").unwrap();
    assert_eq!(window.preferences(), expected);
}

#[test]
fn any_color_can_be_written() {
    let mut window = Window::new(World::default());
    let label = "Altro colore";
    window.click(Role::TextField, label);
    window.write("#12345");
    window.enter();
    assert!(window.node(Role::TextField, label).invalid);
    assert_eq!(window.preferences().accent, None);
    window.write("6");
    assert!(!window.node(Role::TextField, label).invalid);
    window.enter();
    let expected = Preferences::default().changed("colore = #123456").unwrap();
    assert_eq!(window.preferences(), expected);
}

#[test]
fn a_failed_change_goes_back_and_says_why() {
    let mut window = Window::new(World::default());
    let reason = "Il disco è pieno.";
    window.world.borrow_mut().fault = Some(reason);
    window.click(Role::Radio, "Scura");
    assert_eq!(window.settings.problem(), Some(reason));
    assert!(window.has(reason));
    assert_eq!(window.node(Role::Radio, "Chiara").selected, Some(true));
    window.world.borrow_mut().fault = None;
    window.click(Role::Radio, "Scura");
    assert_eq!(window.settings.problem(), None);
    assert_eq!(window.node(Role::Radio, "Scura").selected, Some(true));
}

#[test]
fn without_the_service_nothing_is_invented() {
    let mut window = Window::new(World {
        fault: Some("Non risponde."),
        ..World::default()
    });
    assert!(window.has("Le preferenze non sono disponibili."));
    assert!(window.nodes().iter().all(|node| node.role != Role::Radio));
    window.world.borrow_mut().fault = None;
    window.click(Role::Button, "Riprova");
    assert_eq!(window.node(Role::Radio, "Chiara").selected, Some(true));
}

#[test]
fn permissions_change_one_at_a_time() {
    let mut window = Window::new(World {
        applications: vec![
            entry("Agenda", &[]),
            entry(
                "Ricette",
                &[
                    (Resource::Network, Grant::Undecided),
                    (Resource::Microphone, Grant::Allowed),
                    (Resource::Screen, Grant::SessionOnly),
                ],
            ),
        ],
        ..World::default()
    });
    window.click(Role::NavigationItem, "Applicazioni e permessi");
    assert!(window.has("Non chiede permessi."));
    assert!(window.has("Serve a Ricette. Non hai ancora scelto."));
    window.click(Role::Switch, "Usare la rete");
    window.click(Role::Switch, "Ascoltare dal microfono");
    // Si concede solo quando l'applicazione lo chiede.
    window.click(Role::Switch, "Leggere lo schermo");
    let grants = |window: &Window| -> Vec<Grant> {
        let permissions = &window.settings.applications()[1].permissions;
        permissions
            .iter()
            .map(|permission| permission.grant)
            .collect()
    };
    assert_eq!(
        grants(&window),
        [Grant::Allowed, Grant::Denied, Grant::SessionOnly]
    );
    window.world.borrow_mut().fault = Some("Non salvata.");
    window.click(Role::Switch, "Usare la rete");
    assert_eq!(grants(&window)[0], Grant::Allowed);
    assert_eq!(window.settings.problem(), Some("Non salvata."));
}

#[test]
fn search_leads_to_the_right_page() {
    let mut window = Window::new(World::default());
    window.click(Role::TextField, "Cerca");
    window.write("PERMÉSSI rete");
    assert!(!window.has("Informazioni"));
    window.enter();
    assert_eq!(window.settings.page(), Page::Applications);
    // Cercando di nuovo si ricomincia.
    window.click(Role::TextField, "Cerca");
    window.write("versione");
    window.click(Role::NavigationItem, "Versione di NOVA OS");
    assert_eq!(window.settings.page(), Page::About);
    assert!(window.has("1.2.3"));
    window.click(Role::TextField, "Cerca");
    window.write("xyz");
    assert!(window.has("Nessuna impostazione trovata."));
}

/// Con il testo al 200% e la finestra più piccola ogni scelta resta raggiungibile.
#[test]
fn large_text_fits_in_the_smallest_window() {
    let mut window = Window::new(World::default());
    let (width, height) = rusty_settings::MINIMUM;
    window.style("testo = 200%");
    window.resize(width, height);
    for node in window.nodes() {
        let right = node.bounds.x + node.bounds.width;
        assert!(
            right <= width as f32 + 0.5,
            "{} esce: {:?}",
            node.name,
            node.bounds
        );
    }
}

#[test]
fn the_cost_of_transparency_is_shown_with_its_effect() {
    let mut window = Window::new(World::default());
    assert!(!window.has("ogni immagine"));
    let cost = |with| {
        EventKind::TransparencyMeasured(TransparencyCost {
            without: Duration::from_micros(2_310),
            with: Duration::from_micros(with),
            limit: Duration::from_micros(3_472),
        })
    };
    let measured = |window: &mut Window, event| {
        if let EventKind::TransparencyMeasured(cost) = event {
            window.settings.measured(cost);
        }
        window.view.invalidate();
    };
    measured(&mut window, cost(3_080));
    assert!(window.has("richiede 3,1 ms invece di 2,3 ms: 0,8 ms in più."));
    assert!(window.has("Auto la accende perché non supera 3,5 ms"));
    measured(&mut window, cost(9_000));
    assert!(window.has("Auto la spegne perché supera 3,5 ms"));

    window.click(Role::Radio, "Accesa");
    assert_eq!(
        window.settings.preferences().unwrap().transparency,
        Transparency::On
    );
    assert!(window.has("6,7 ms in più.") && !window.has("Auto la"));
}

#[test]
fn a_gesture_gets_another_operation() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Interazione e gesti");
    assert_eq!(window.node(Role::Radio, "Standard").selected, Some(true));
    window.click(Role::Button, "3 dita verso l'alto: Nessuna azione");
    window.click(Role::Radio, "Applicazioni");
    let up = Gestures::swipes().next().unwrap();
    assert_eq!(
        window.world.borrow().gestures.operation(up),
        Operation::Launcher
    );
    window.click(Role::Button, "Fatto");
    window.node(Role::Button, "3 dita verso l'alto: Applicazioni");
    // Un altro profilo toglie la modifica.
    window.click(Role::Radio, "Minimal");
    window.node(Role::Button, "3 dita verso l'alto: Nessuna azione");
    window.click(Role::Switch, "Solo gesti semplici");
    window.click(Role::Switch, "Scorrimento naturale");
    let button = window.node(Role::Button, "3 dita verso l'alto: Nessuna azione");
    assert!(button.disabled);
    window.click(Role::Button, "Ripristina i valori iniziali");
    assert_eq!(window.world.borrow().gestures, Gestures::default());
}

#[test]
fn operations_reached_only_with_a_gesture_are_reported() {
    let gestures = Gestures::default();
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Interazione e gesti");
    // Nel profilo Standard ogni operazione ha anche un tasto.
    assert!(gestures.engine().unwrap().profile().warnings().is_empty());
    let nodes = window.nodes();
    assert!(
        !nodes
            .iter()
            .any(|node| node.name.contains("solo con un gesto"))
    );
}
