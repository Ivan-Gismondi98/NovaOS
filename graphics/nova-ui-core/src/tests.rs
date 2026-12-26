use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use nova_theme::{
    Appearance, DockPlacement, MinuteOfDay, Preferences, ResolvedTheme, TextScale, TextStyle,
    themes,
};

use crate::*;

const SAVE: WidgetId = WidgetId::new("save");
const WIFI: WidgetId = WidgetId::new("wifi");
const VOLUME: WidgetId = WidgetId::new("volume");
const NAME: WidgetId = WidgetId::new("name");
const NAV: WidgetId = WidgetId::new("nav");
const MENU: WidgetId = WidgetId::new("menu");
const ENTRY: WidgetId = WidgetId::new("entry");
const WINDOW: WidgetId = WidgetId::new("window");

/// Ogni carattere è largo mezzo quadrato: i risultati non dipendono da un font.
struct Fixed;

impl TextMeasurer for Fixed {
    fn width(&self, text: &str, style: TextStyle) -> f32 {
        text.chars().count() as f32 * style.size / 2.0
    }
}

fn theme(preferences: Preferences) -> ResolvedTheme {
    let noon = MinuteOfDay::new(12, 0).unwrap();
    preferences.resolve(themes::ALL, noon).unwrap()
}

fn light() -> ResolvedTheme {
    theme(Preferences::default())
}

struct App {
    wifi: bool,
    volume: f32,
    name: TextEdit,
    selected: u32,
    menu: bool,
    volume_state: Availability,
}

impl App {
    fn new() -> Self {
        Self {
            wifi: false,
            volume: 0.5,
            name: TextEdit::default(),
            selected: 0,
            menu: false,
            volume_state: Availability::Ready,
        }
    }

    fn layers(&self) -> Vec<Layer> {
        let navigation: Vec<Node> = ["Sistema", "Aspetto", "Audio"]
            .into_iter()
            .zip(0..)
            .map(|(label, i)| Node::nav_item(NAV.item(i), "display", label, i == self.selected))
            .collect();
        let content = Node::column([
            Node::text("Impostazioni", TextRole::Title),
            Node::switch(WIFI, "Wi-Fi", self.wifi),
            Node::slider(VOLUME, "Volume", self.volume).availability(self.volume_state.clone()),
            Node::field(NAME, "Nome", "Nome del computer", &self.name),
            Node::button(SAVE, "Salva", ButtonStyle::Primary),
        ])
        .gap(8.0)
        .width(Length::Fill);
        let root = Node::row([
            Node::column(navigation).width(Length::Fixed(140.0)),
            content,
        ])
        .align(Align::Stretch)
        .padding(12.0)
        .gap(12.0)
        .surface(Surface::Window);
        let mut layers = vec![Layer::new(
            WINDOW,
            "Impostazioni",
            Rect::new(100.0, 50.0, 480.0, 320.0),
            root,
        )];
        if self.menu {
            let items = Node::column([
                Node::menu_item(ENTRY.item(0), "Apri", Some("Invio")),
                Node::menu_item(ENTRY.item(1), "Rinomina", None),
                Node::menu_item(ENTRY.item(2), "Elimina", None).disabled(true),
            ])
            .padding(6.0)
            .surface(Surface::Panel);
            layers.push(
                Layer::new(MENU, "Azioni", Rect::new(300.0, 100.0, 200.0, 0.0), items)
                    .modality(Modality::Popup),
            );
        }
        layers
    }

    fn frame(&self) -> Frame {
        Frame::new(&light(), self.layers(), &Fixed)
    }

    /// Applica l'azione come farebbe un'applicazione vera.
    fn send(&mut self, interaction: &mut Interaction, event: UiEvent) -> Option<Action> {
        let action = interaction.handle(&self.frame(), event);
        match action {
            Some(Action::Activate(WIFI)) => self.wifi = !self.wifi,
            Some(Action::SetValue(VOLUME, value)) => self.volume = value,
            Some(Action::Edit(NAME, command)) => self.name.apply(command),
            Some(Action::Dismiss(MENU)) => self.menu = false,
            _ => {}
        }
        action
    }

    fn key(&mut self, interaction: &mut Interaction, key: Key) -> Option<Action> {
        self.send(interaction, UiEvent::KeyPressed(key))
    }

    fn click(&mut self, interaction: &mut Interaction, id: WidgetId) -> Option<Action> {
        let point = self.frame().rect(id).unwrap().center();
        self.send(interaction, UiEvent::PointerPressed(point));
        self.send(interaction, UiEvent::PointerReleased(point))
    }
}

#[test]
fn row_shares_the_remaining_space() {
    let node = Node::row([
        Node::spacer(),
        Node::button(SAVE, "Salva", ButtonStyle::Primary).width(Length::Fixed(100.0)),
        Node::button(WIFI, "Rete", ButtonStyle::Primary).width(Length::Fill),
    ])
    .gap(10.0)
    .padding(10.0);
    let layer = Layer::new(WINDOW, "Prova", Rect::new(0.0, 0.0, 340.0, 50.0), node);
    let frame = Frame::new(&light(), vec![layer], &Fixed);
    assert_eq!(frame.rect(SAVE), Some(Rect::new(120.0, 10.0, 100.0, 30.0)));
    assert_eq!(frame.rect(WIFI), Some(Rect::new(230.0, 10.0, 100.0, 30.0)));
    assert!(frame.problems().is_empty());
}

#[test]
fn a_layer_without_height_fits_its_content() {
    let mut app = App::new();
    app.menu = true;
    let rect = app.frame().rect(MENU).unwrap();
    assert_eq!(rect.height, 3.0 * 30.0 + 2.0 * 6.0);
}

#[test]
fn problems_are_reported() {
    let node = Node::column([
        Node::button(SAVE, "", ButtonStyle::Primary),
        Node::button(SAVE, "Salva", ButtonStyle::Primary).height(Length::Fixed(20.0)),
        Node::text("Fuori", TextRole::Body),
    ]);
    let layer = Layer::new(WINDOW, "Prova", Rect::new(0.0, 0.0, 200.0, 55.0), node);
    let problems = Frame::new(&light(), vec![layer], &Fixed).problems();
    let has = |expected: fn(&Problem) -> bool| problems.iter().any(expected);
    assert!(has(|p| matches!(p, Problem::MissingName(SAVE))));
    assert!(has(|p| matches!(p, Problem::DuplicateId(SAVE))));
    assert!(has(|p| matches!(p, Problem::SmallTarget(SAVE, _))));
    assert!(has(|p| matches!(p, Problem::Overflow(WINDOW, _))));
}

#[test]
fn long_text_wraps_or_is_shortened() {
    let narrow = Rect::new(0.0, 0.0, 80.0, 0.0);
    let texts = |node: Node| -> Vec<String> {
        let layer = Layer::new(WINDOW, "Prova", narrow, node);
        let frame = Frame::new(&light(), vec![layer], &Fixed);
        assert!(frame.problems().is_empty());
        frame
            .paint(&Interaction::default())
            .commands
            .into_iter()
            .filter_map(|command| match command {
                Command::Text { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    };
    let long = "Servizio audio assente";
    assert_eq!(
        texts(Node::paragraph(long, TextRole::Body)),
        ["Servizio", "audio", "assente"]
    );
    assert_eq!(
        texts(Node::text(long, TextRole::Body).width(Length::Fill)),
        ["Servizio au…"]
    );
}

#[test]
fn everything_works_from_the_keyboard() {
    let mut app = App::new();
    let mut ui = Interaction::default();
    app.key(&mut ui, Key::Tab);
    assert_eq!(ui.focus(), Some(NAV.item(0)));
    assert!(ui.focus_visible());
    app.key(&mut ui, Key::Down);
    app.key(&mut ui, Key::Down);
    app.key(&mut ui, Key::Down);
    assert_eq!(ui.focus(), Some(NAV.item(0)));
    app.key(&mut ui, Key::Up);
    assert_eq!(ui.focus(), Some(NAV.item(2)));

    app.key(&mut ui, Key::Tab);
    assert_eq!(
        app.key(&mut ui, Key::Character(' ')),
        Some(Action::Activate(WIFI))
    );
    assert!(app.wifi);
    app.key(&mut ui, Key::Tab);
    app.key(&mut ui, Key::Right);
    assert!((app.volume - 0.55).abs() < 1e-6);
    app.key(&mut ui, Key::End);
    assert_eq!(app.volume, 1.0);
    assert_eq!(app.key(&mut ui, Key::Right), None);

    app.key(&mut ui, Key::Tab);
    for character in "perché no".chars() {
        app.key(&mut ui, Key::Character(character));
    }
    app.key(&mut ui, Key::Home);
    app.key(&mut ui, Key::Delete);
    app.key(&mut ui, Key::Character('P'));
    assert_eq!(app.name.text(), "Perché no");
    assert_eq!(app.key(&mut ui, Key::Enter), Some(Action::Submit(NAME)));

    app.key(&mut ui, Key::Tab);
    assert_eq!(app.key(&mut ui, Key::Enter), Some(Action::Activate(SAVE)));
    app.key(&mut ui, Key::Tab);
    assert_eq!(ui.focus(), Some(NAV.item(0)));
    app.key(&mut ui, Key::BackTab);
    assert_eq!(ui.focus(), Some(SAVE));
}

#[test]
fn a_click_needs_press_and_release_on_the_same_control() {
    let mut app = App::new();
    let mut ui = Interaction::default();
    assert_eq!(app.click(&mut ui, SAVE), Some(Action::Activate(SAVE)));
    assert!(!ui.focus_visible());
    let save = app.frame().rect(SAVE).unwrap().center();
    let wifi = app.frame().rect(WIFI).unwrap().center();
    app.send(&mut ui, UiEvent::PointerPressed(save));
    assert_eq!(app.send(&mut ui, UiEvent::PointerReleased(wifi)), None);
}

#[test]
fn a_slider_follows_the_pointer_outside_its_area() {
    let mut app = App::new();
    let mut ui = Interaction::default();
    let start = app.frame().rect(VOLUME).unwrap().center();
    app.send(&mut ui, UiEvent::PointerPressed(start));
    let far = Point {
        x: 2000.0,
        y: start.y + 300.0,
    };
    app.send(&mut ui, UiEvent::PointerMoved(far));
    assert_eq!(app.volume, 1.0);
    app.send(&mut ui, UiEvent::PointerReleased(far));
    app.send(&mut ui, UiEvent::PointerMoved(start));
    assert_eq!(app.volume, 1.0);
}

#[test]
fn a_menu_traps_the_focus_and_gives_it_back() {
    let mut app = App::new();
    let mut ui = Interaction::default();
    app.key(&mut ui, Key::BackTab);
    assert_eq!(ui.focus(), Some(SAVE));
    app.menu = true;
    ui.sync(&app.frame());
    assert_eq!(ui.focus(), Some(ENTRY.item(0)));
    app.key(&mut ui, Key::Tab);
    app.key(&mut ui, Key::Tab);
    // La voce disabilitata non riceve il focus.
    assert_eq!(ui.focus(), Some(ENTRY.item(0)));
    assert_eq!(app.key(&mut ui, Key::Escape), Some(Action::Dismiss(MENU)));
    ui.sync(&app.frame());
    assert_eq!(ui.focus(), Some(SAVE));

    app.menu = true;
    let outside = app.frame().rect(NAV).unwrap().center();
    assert_eq!(
        app.send(&mut ui, UiEvent::PointerPressed(outside)),
        Some(Action::Dismiss(MENU))
    );
    assert!(!app.menu);
}

#[test]
fn an_unavailable_service_shows_the_reason_and_no_value() {
    let mut app = App::new();
    let mut ui = Interaction::default();
    app.volume_state = Availability::Unavailable("Nessun servizio audio".into());
    for _ in 0..5 {
        app.key(&mut ui, Key::Tab);
    }
    assert_eq!(ui.focus(), Some(VOLUME));
    assert_eq!(app.key(&mut ui, Key::Right), None);
    assert_eq!(app.click(&mut ui, VOLUME), None);

    let frame = app.frame();
    let nodes = frame.semantics(&ui);
    let volume = nodes.iter().find(|node| node.id == Some(VOLUME)).unwrap();
    assert_eq!(volume.role, Role::Slider);
    assert_eq!(volume.value, None);
    assert_eq!(volume.description.as_deref(), Some("Nessun servizio audio"));
    assert!(volume.disabled && volume.focused);
    let shown = frame.paint(&ui).commands;
    assert!(
        !shown
            .iter()
            .any(|command| matches!(command, Command::Text { text, .. } if text == "50%"))
    );
    assert!(shown.iter().any(
        |command| matches!(command, Command::Text { text, .. } if text == "Nessun servizio audio")
    ));
}

#[test]
fn the_semantic_tree_describes_the_screen() {
    let mut app = App::new();
    app.menu = true;
    app.wifi = true;
    let mut ui = Interaction::default();
    ui.sync(&app.frame());
    let nodes = app.frame().semantics(&ui);
    let roles: Vec<Role> = nodes.iter().map(|node| node.role).collect();
    assert_eq!(
        roles,
        [
            Role::Window,
            Role::NavigationItem,
            Role::NavigationItem,
            Role::NavigationItem,
            Role::Heading,
            Role::Switch,
            Role::Slider,
            Role::TextField,
            Role::Button,
            Role::Menu,
            Role::MenuItem,
            Role::MenuItem,
            Role::MenuItem,
        ]
    );
    assert!(
        nodes[0].disabled,
        "la finestra sotto al menu non è raggiungibile"
    );
    assert_eq!(nodes[1].selected, Some(true));
    assert_eq!(nodes[5].toggled, Some(Toggled::On));
    assert_eq!(nodes[6].value.as_deref(), Some("50%"));
    assert_eq!(nodes[10].parent, Some(9));
    assert!(nodes[10].focused);
    assert!(nodes.iter().all(|node| !node.name.is_empty()));
}

#[test]
fn solid_materials_never_request_a_blur() {
    let app = App::new();
    let blurs = |theme: &ResolvedTheme| {
        Frame::new(theme, app.layers(), &Fixed)
            .paint(&Interaction::default())
            .commands
            .iter()
            .filter(|command| matches!(command, Command::Backdrop { .. }))
            .count()
    };
    let glass = theme(Preferences {
        transparency: true,
        ..Preferences::default()
    });
    assert_eq!(blurs(&glass), 1);
    // Senza una scelta dell'utente le superfici sono piene.
    let solid = light();
    assert_eq!(solid.theme.materials, solid.theme.materials.solid());
    assert_eq!(blurs(&solid), 0);
}

#[test]
fn every_theme_and_text_size_keeps_the_content_inside() {
    let app = App::new();
    let tiles = || {
        let tile =
            |i, label, state| Node::tile(WIFI.item(i), "wifi", label, i == 1).availability(state);
        Node::row([
            tile(1, "Wi-Fi", Availability::Ready),
            tile(2, "Risparmio energia", Availability::Busy),
            tile(
                3,
                "VPN",
                Availability::Unavailable("Non configurata".into()),
            ),
        ])
        .align(Align::Start)
        .gap(8.0)
        .padding(12.0)
    };
    for dark_theme in [themes::COSMIC.id, themes::DEEP_BLUE.id] {
        for appearance in [Appearance::Light, Appearance::Dark] {
            for percent in [100, 125, 150, 200] {
                let theme = theme(Preferences {
                    dark_theme,
                    appearance,
                    text_scale: TextScale::from_percent(percent).unwrap(),
                    dock: Some(DockPlacement::Bottom),
                    ..Preferences::default()
                });
                let mut layers = app.layers();
                let grow = f32::from(percent) / 100.0;
                layers[0].rect.height *= grow;
                let area = Rect::new(0.0, 0.0, 320.0 * grow, 0.0);
                layers.push(Layer::new(VOLUME.item(9), "Rapidi", area, tiles()));
                let frame = Frame::new(&theme, layers, &Fixed);
                assert_eq!(frame.problems(), [], "{} al {percent}%", theme.theme.name);
            }
        }
    }
}

#[test]
fn the_caret_never_splits_a_character() {
    let mut edit = TextEdit::with_text("è😀");
    edit.apply(EditCommand::Left);
    assert_eq!(edit.before_caret(), "è");
    edit.apply(EditCommand::Backspace);
    edit.apply(EditCommand::Backspace);
    assert_eq!(edit.text(), "😀");
    edit.apply(EditCommand::Insert('\n'));
    edit.apply(EditCommand::Delete);
    edit.apply(EditCommand::Delete);
    assert_eq!(edit.text(), "");
}

#[test]
fn grid_arrows_cross_the_rows() {
    let item = |index| Node::grid_item(ENTRY.item(index), "folder", 56.0, "Cartella", false);
    let root = Node::column([
        Node::row([item(0), item(1)]),
        Node::row([item(2), item(3)]),
        Node::button(SAVE, "Salva", ButtonStyle::Primary),
    ]);
    let layer = Layer::new(WINDOW, "Griglia", Rect::new(0.0, 0.0, 300.0, 300.0), root);
    let frame = Frame::new(&light(), vec![layer], &Fixed);
    let mut interaction = Interaction::default();
    interaction.handle(&frame, UiEvent::KeyPressed(Key::Tab));
    let mut visited = Vec::new();
    for _ in 0..4 {
        interaction.handle(&frame, UiEvent::KeyPressed(Key::Right));
        visited.push(interaction.focus());
    }
    // Dopo l'ultimo elemento si torna al primo, senza passare dal pulsante.
    assert_eq!(visited, [1, 2, 3, 0].map(|index| Some(ENTRY.item(index))));
}

#[test]
fn long_grid_names_stop_at_two_lines() {
    let name = "un nome molto lungo che non entra in due righe di testo";
    let root = Node::grid_item(ENTRY, "file", 56.0, name, true);
    let layer = Layer::new(WINDOW, "Griglia", Rect::new(0.0, 0.0, 92.0, 0.0), root);
    let frame = Frame::new(&light(), vec![layer], &Fixed);
    assert_eq!(frame.problems(), []);
    let scene = frame.paint(&Interaction::default());
    let lines: Vec<&str> = scene
        .commands
        .iter()
        .filter_map(|command| match command {
            Command::CenteredText { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[1].ends_with('…'));
    // Chi usa un lettore di schermo riceve comunque il nome intero.
    assert_eq!(frame.semantics(&Interaction::default())[1].name, name);
}
