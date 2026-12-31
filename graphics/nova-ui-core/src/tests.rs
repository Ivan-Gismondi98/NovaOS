use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};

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
    // Dodici caratteri per riga. Mai una virgola, un punto o una parentesi chiusa all'inizio, né una aperta alla fine.
    let paragraph = |text| texts(Node::paragraph(text, TextRole::Body));
    assert_eq!(
        paragraph("NOVA 日本語中国語字、漢字と仮名（かな）の文章。"),
        ["NOVA 日本語中国語", "字、漢字と仮名（かな）の", "文章。"]
    );
    assert_eq!(
        paragraph("一二三四五六七八九十一（二"),
        ["一二三四五六七八九十一", "（二"]
    );
    // In coreano si va a capo tra le parole, finché entrano.
    assert_eq!(
        paragraph("한국어로 문장을 쓰는 시험입니다"),
        ["한국어로 문장을 쓰는", "시험입니다"]
    );
    assert_eq!(
        paragraph("가나다라마바사아자차카타파하"),
        ["가나다라마바사아자차카타", "파하"]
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
fn a_slider_held_still_keeps_its_value_when_the_layout_changes() {
    let mut app = App::new();
    let mut ui = Interaction::default();
    let point = app.frame().rect(VOLUME).unwrap().center();
    app.send(&mut ui, UiEvent::PointerPressed(point));
    let theme = theme(Preferences {
        text_scale: TextScale::from_percent(200).unwrap(),
        ..Preferences::default()
    });
    let larger = Frame::new(&theme, app.layers(), &Fixed);
    assert_ne!(larger.rect(VOLUME), app.frame().rect(VOLUME));
    assert_eq!(ui.handle(&larger, UiEvent::PointerMoved(point)), None);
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
    edit.apply(EditCommand::Move(Motion::Left));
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

const LIST: WidgetId = WidgetId::new("list");

/// Zona alta 100 punti con venti righe, sotto a un campo.
fn list(offset: f32) -> Frame {
    let rows: Vec<Node> = (0..20)
        .map(|index| Node::nav_item(ENTRY.item(index), "display", "Voce", false))
        .collect();
    let root = Node::column([
        Node::scroll(LIST, "Voci", offset, Node::column(rows)).height(Length::Fixed(100.0)),
        Node::field(NAME, "Nome", "", &TextEdit::with_text("perché")),
    ]);
    let layer = Layer::new(WINDOW, "Elenco", Rect::new(0.0, 0.0, 200.0, 140.0), root);
    Frame::new(&light(), vec![layer], &Fixed)
}

fn at(x: f32, y: f32) -> Point {
    Point { x, y }
}

#[test]
fn a_list_scrolls_within_its_limits() {
    let frame = list(0.0);
    let row = frame.rect(ENTRY).unwrap().height;
    let maximum = 20.0 * row - 100.0;
    assert!(frame.problems().is_empty());
    assert_eq!(frame.scroll_at(at(50.0, 50.0), -10.0), None);
    assert_eq!(
        frame.scroll_at(at(50.0, 50.0), 10.0),
        Some(Action::Scroll(LIST, 10.0))
    );
    // Fuori dall'elenco.
    assert_eq!(frame.scroll_at(at(50.0, 120.0), 10.0), None);
    // Uno scorrimento eccessivo mostra comunque la fine.
    let end = list(10_000.0);
    assert_eq!(end.rect(ENTRY.item(19)).unwrap().bottom(), 100.0);
    assert_eq!(
        end.scroll_at(at(50.0, 50.0), -5.0),
        Some(Action::Scroll(LIST, maximum - 5.0))
    );
}

#[test]
fn hidden_rows_cannot_be_used_or_seen() {
    let frame = list(0.0);
    // La quinta riga sta sotto al campo.
    let hidden = frame.rect(ENTRY.item(3)).unwrap();
    assert!(hidden.bottom() > 100.0);
    let hit = frame.hit_test(at(50.0, 110.0)).unwrap();
    assert_eq!(hit.widget, Some(NAME));
    assert!(hit.edits);
    let texts = frame
        .paint(&Interaction::default())
        .commands
        .iter()
        .filter(|command| matches!(command, Command::Text { text, .. } if text == "Voce"))
        .count();
    assert_eq!(texts, 4);
}

#[test]
fn clips_are_always_closed() {
    for offset in [0.0, 35.0] {
        let frame = list(offset);
        let mut interaction = Interaction::default();
        interaction.set_focus(&frame, ENTRY.item(1));
        let mut depth = 0;
        for command in frame.paint(&interaction).commands {
            match command {
                Command::PushClip { .. } => depth += 1,
                Command::PopClip => depth -= 1,
                _ => {}
            }
            assert!(depth >= 0);
        }
        assert_eq!(depth, 0);
    }
}

#[test]
fn keyboard_focus_is_brought_into_view() {
    let frame = list(0.0);
    assert_eq!(frame.reveal(ENTRY), None);
    let Some(Action::Scroll(LIST, offset)) = frame.reveal(ENTRY.item(10)) else {
        panic!("la riga nascosta non compare");
    };
    let frame = list(offset);
    let row = frame.rect(ENTRY.item(10)).unwrap();
    assert!(row.y >= 0.0 && row.bottom() <= 100.0);
    assert_eq!(frame.reveal(ENTRY.item(10)), None);
    // Verso l'alto.
    let Some(Action::Scroll(LIST, offset)) = frame.reveal(ENTRY.item(2)) else {
        panic!("la riga precedente non compare");
    };
    assert!(list(offset).rect(ENTRY.item(2)).unwrap().y >= 0.0);
    // Un componente fuori dagli elenchi è sempre in vista.
    assert_eq!(frame.reveal(NAME), None);
}

#[test]
fn pages_scroll_with_the_keyboard() {
    let mut interaction = Interaction::default();
    let down = UiEvent::KeyPressed(Key::PageDown);
    let Some(Action::Scroll(LIST, offset)) = interaction.handle(&list(0.0), down) else {
        panic!("Pag giù senza effetto");
    };
    assert!(offset > 0.0 && offset < 100.0);
    let up = UiEvent::KeyPressed(Key::PageUp);
    assert_eq!(interaction.handle(&list(0.0), up), None);
    let back = interaction.handle(&list(offset), up);
    assert_eq!(back, Some(Action::Scroll(LIST, 0.0)));
}

#[test]
fn the_scroll_bar_follows_the_pointer() {
    let mut interaction = Interaction::default();
    let frame = list(0.0);
    interaction.set_focus(&frame, NAME);
    let bar = 195.0;
    assert!(frame.hit_test(at(bar, 5.0)).unwrap().drags);
    // Il cursore della barra non salta quando lo si prende.
    let press = UiEvent::PointerPressed(at(bar, 5.0));
    assert_eq!(interaction.handle(&frame, press), None);
    let moved = UiEvent::PointerMoved(at(0.0, 500.0));
    let end = interaction.handle(&frame, moved);
    let maximum = 20.0 * frame.rect(ENTRY).unwrap().height - 100.0;
    assert_eq!(end, Some(Action::Scroll(LIST, maximum)));
    let release = UiEvent::PointerReleased(at(0.0, 500.0));
    assert_eq!(interaction.handle(&list(maximum), release), None);
    assert_eq!(interaction.focus(), Some(NAME));
    // Un clic sulla barra porta lì il cursore.
    let press = UiEvent::PointerPressed(at(bar, 99.0));
    assert_eq!(
        interaction.handle(&frame, press),
        Some(Action::Scroll(LIST, maximum))
    );
}

#[test]
fn a_press_places_the_caret() {
    let frame = list(0.0);
    let field = frame.rect(NAME).unwrap();
    let size = nova_theme::base::TYPE_BODY.size / 2.0;
    let start = field.x + nova_theme::base::SPACE_3;
    let place = |x: f32| frame.text_at(at(x, field.center().y), &Fixed);
    let moved = |position| Some((NAME, position));
    assert_eq!(place(start - 5.0), moved(0));
    assert_eq!(place(start + 2.0 * size + 1.0), moved(2));
    assert_eq!(place(start + 3.0 * size - 1.0), moved(3));
    // «é» occupa due byte.
    assert_eq!(place(field.right() - 1.0), moved("perché".len()));
    assert_eq!(frame.text_at(at(50.0, 50.0), &Fixed), None);

    let mut edit = TextEdit::with_text("perché");
    edit.apply(EditCommand::Move(Motion::To(6)));
    assert_eq!(edit.before_caret(), "perch");
    edit.apply(EditCommand::Move(Motion::To(100)));
    assert_eq!(edit.before_caret(), "perché");
}

#[test]
fn menus_stay_next_to_their_button_and_inside_the_window() {
    let menu = |y: f32| {
        let root = Node::column([
            Node::row([]).height(Length::Fixed(y)),
            Node::row([
                Node::spacer(),
                Node::button(SAVE, "Azioni", ButtonStyle::Secondary),
            ]),
        ]);
        let window = Layer::new(WINDOW, "Prova", Rect::new(0.0, 0.0, 300.0, 200.0), root);
        let items = Node::column([
            Node::menu_item(ENTRY.item(0), "Apri", None),
            Node::menu_item(ENTRY.item(1), "Chiudi", None),
        ]);
        let menu = Layer::menu(MENU, "Azioni", SAVE, 200.0, items);
        let frame = Frame::new(&light(), vec![window, menu], &Fixed);
        assert!(frame.problems().is_empty());
        (frame.rect(SAVE).unwrap(), frame.rect(MENU).unwrap())
    };
    let (button, below) = menu(10.0);
    assert!(below.y > button.bottom());
    assert_eq!(below.right(), button.right());
    let (button, above) = menu(150.0);
    assert!(above.bottom() < button.y);
}

#[test]
fn dialogs_open_at_the_center() {
    let window = Layer::new(
        WINDOW,
        "Prova",
        Rect::new(0.0, 0.0, 300.0, 200.0),
        Node::spacer(),
    );
    let content = Node::button(SAVE, "Sì", ButtonStyle::Primary);
    // Più larga della finestra.
    let dialog = Layer::dialog(MENU, "Domanda", 500.0, content);
    let frame = Frame::new(&light(), vec![window, dialog], &Fixed);
    let rect = frame.rect(MENU).unwrap();
    assert_eq!((rect.x, rect.width), (0.0, 300.0));
    assert_eq!(rect.center().y, 100.0);
    assert!(frame.is_modal());
}

#[test]
fn an_inactive_window_hides_focus_and_caret() {
    let frame = list(0.0);
    let mut interaction = Interaction::default();
    interaction.set_focus(&frame, NAME);
    let active = frame.paint(&interaction);
    interaction.handle(&frame, UiEvent::WindowFocused(false));
    assert!(!interaction.focus_visible());
    assert_eq!(interaction.focus(), Some(NAME));
    assert!(frame.paint(&interaction).commands.len() < active.commands.len());
    interaction.handle(&frame, UiEvent::WindowFocused(true));
    assert_eq!(frame.paint(&interaction), active);
}

#[test]
fn leaving_the_window_cancels_the_press() {
    let mut app = App::new();
    let mut interaction = Interaction::default();
    let point = app.frame().rect(WIFI).unwrap().center();
    app.send(&mut interaction, UiEvent::PointerPressed(point));
    app.send(&mut interaction, UiEvent::PointerLeft);
    app.send(&mut interaction, UiEvent::PointerReleased(point));
    assert!(!app.wifi);
}

/// Un campo di ricerca, due righe con un pulsante ciascuna.
fn search_layer() -> Vec<Layer> {
    let row = |index: u32, name: &str| {
        Node::row([
            Node::list_item(
                WidgetId::new("riga").item(index),
                "application",
                name,
                "Descrizione",
            )
            .with_initial(),
            Node::icon_button(
                WidgetId::new("segna").item(index),
                "pin",
                format!("Segna {name}"),
            ),
        ])
    };
    let field = Node::field(
        WidgetId::new("cerca"),
        "Cerca",
        "Cerca",
        &TextEdit::default(),
    );
    let root = Node::column([field, row(0, "Appunti"), row(1, "Ricette")]);
    let area = Rect::new(0.0, 0.0, 400.0, 300.0);
    [Layer::new(WidgetId::new("elenco"), "Elenco", area, root)].into()
}

#[test]
fn arrows_go_from_the_search_to_the_results() {
    let theme = theme(Preferences::default());
    let frame = Frame::new(&theme, search_layer(), &Fixed);
    let mut interaction = Interaction::default();
    let mut press = |key| {
        interaction.handle(&frame, UiEvent::KeyPressed(key));
        interaction.pointed()
    };
    let row = |index| Some(WidgetId::new("riga").item(index));
    assert_eq!(press(Key::Tab), Some(WidgetId::new("cerca")));
    assert_eq!(press(Key::Down), row(0));
    assert_eq!(press(Key::Down), row(1));
    assert_eq!(press(Key::Tab), Some(WidgetId::new("segna").item(1)));
    let nodes = frame.semantics(&interaction);
    let node = nodes.iter().find(|node| node.name == "Ricette").unwrap();
    assert_eq!(node.role, Role::ListItem);
    assert_eq!(node.value.as_deref(), Some("Descrizione"));
    let position = node.position.unwrap();
    assert_eq!((position.index, position.count), (2, 2));
}

#[test]
fn a_key_moves_a_slider_by_a_whole_step() {
    let root = Node::slider(VOLUME, "Dimensione", 0.5).steps(4);
    let layer = Layer::new(WINDOW, "Passi", Rect::new(0.0, 0.0, 300.0, 300.0), root);
    let frame = Frame::new(&light(), vec![layer], &Fixed);
    let mut interaction = Interaction::default();
    interaction.handle(&frame, UiEvent::KeyPressed(Key::Tab));
    let action = interaction.handle(&frame, UiEvent::KeyPressed(Key::Right));
    assert_eq!(action, Some(Action::SetValue(VOLUME, 0.75)));
}

/// Una persona che non vede lo schermo sente dov'è arrivata, poi solo ciò che cambia.
#[test]
fn a_narrator_says_only_what_changes() {
    let mut app = App::new();
    let mut ui = Interaction::default();
    let mut narrator = Narrator::default();
    let mut hear = |app: &App, ui: &Interaction| narrator.update(&app.frame().semantics(ui));
    ui.sync(&app.frame());
    assert_eq!(hear(&app, &ui).as_deref(), Some("Impostazioni"));
    assert_eq!(hear(&app, &ui), None);

    ui.set_focus(&app.frame(), NAV.item(1));
    assert_eq!(hear(&app, &ui).as_deref(), Some("Aspetto, pagina, 2 di 3"));
    app.selected = 1;
    assert_eq!(hear(&app, &ui).as_deref(), Some("selezionato"));
    app.selected = 0;
    assert_eq!(hear(&app, &ui).as_deref(), Some("non selezionato"));

    ui.set_focus(&app.frame(), WIFI);
    assert_eq!(
        hear(&app, &ui).as_deref(),
        Some("Wi-Fi, interruttore, spento")
    );
    app.wifi = true;
    assert_eq!(hear(&app, &ui).as_deref(), Some("acceso"));

    ui.set_focus(&app.frame(), VOLUME);
    assert_eq!(hear(&app, &ui).as_deref(), Some("Volume, cursore, 50%"));
    app.volume = 0.6;
    assert_eq!(hear(&app, &ui).as_deref(), Some("60%"));
    app.volume_state = Availability::Unavailable("Nessun servizio audio".into());
    assert_eq!(
        hear(&app, &ui).as_deref(),
        Some("non disponibile, Nessun servizio audio")
    );

    app.menu = true;
    ui.set_focus(&app.frame(), ENTRY.item(0));
    assert_eq!(
        hear(&app, &ui).as_deref(),
        Some("Azioni, menu. Apri, voce di menu, Invio, 1 di 3")
    );
}

#[test]
fn typing_is_read_one_character_at_a_time() {
    let mut app = App::new();
    let mut ui = Interaction::default();
    let mut narrator = Narrator::default();
    app.name = TextEdit::with_text("c");
    ui.sync(&app.frame());
    ui.set_focus(&app.frame(), NAME);
    let mut hear = |app: &mut App, name: TextEdit| {
        app.name = name;
        narrator.update(&app.frame().semantics(&ui))
    };
    let first = hear(&mut app, TextEdit::with_text("c"));
    assert_eq!(
        first.as_deref(),
        Some("Impostazioni. Nome, campo di testo, c")
    );
    for (text, heard) in [
        ("ca", "a"),
        ("ca ", "spazio"),
        ("ca", "spazio cancellato"),
        ("casa blu", "casa blu"),
        ("", "vuoto"),
    ] {
        let said = hear(&mut app, TextEdit::with_text(text));
        assert_eq!(said.as_deref(), Some(heard));
    }
    // Chi seleziona sente che cosa ha scelto.
    let mut text = TextEdit::with_text("pane e latte");
    hear(&mut app, text.clone());
    text.apply(EditCommand::Select(Motion::PreviousWord));
    let said = hear(&mut app, text.clone());
    assert_eq!(said.as_deref(), Some("«latte» selezionato"));
    text.apply(EditCommand::Move(Motion::End));
    let said = hear(&mut app, text);
    assert_eq!(said.as_deref(), Some("niente di selezionato"));
    hear(&mut app, TextEdit::default());
    // Di una password non si sente nulla che aiuti a indovinarla.
    let mut secret = TextEdit::secret();
    assert_eq!(hear(&mut app, secret.clone()), None);
    secret.apply(EditCommand::Insert('z'));
    assert_eq!(hear(&mut app, secret).as_deref(), Some("un carattere"));
}

#[test]
fn a_selection_is_replaced_by_what_is_written() {
    let mut edit = TextEdit::with_text("tre città belle");
    let mut select = |command, expected: &str| {
        edit.apply(command);
        assert_eq!(edit.selected(), expected, "{command:?}");
    };
    select(EditCommand::Select(Motion::PreviousWord), "belle");
    select(EditCommand::Select(Motion::Left), " belle");
    // Senza Maiusc il cursore va all'estremo della selezione.
    select(EditCommand::Move(Motion::Right), "");
    select(EditCommand::Select(Motion::Left), "e");
    select(EditCommand::SelectWord(6), "città");
    select(EditCommand::Select(Motion::To(100)), "città belle");
    select(EditCommand::SelectWord(6), "città");
    edit.apply(EditCommand::Insert('è'));
    assert_eq!((edit.text(), edit.before_caret()), ("tre è belle", "tre è"));
    edit.apply(EditCommand::SelectAll);
    edit.apply(EditCommand::Backspace);
    assert_eq!(edit.text(), "");
    edit.apply(EditCommand::SelectWord(3));
    assert_eq!(edit.selected(), "");

    // In una password gli spazi non si scoprono.
    let mut edit = TextEdit::secret();
    for character in "una frase".chars() {
        edit.apply(EditCommand::Insert(character));
    }
    edit.apply(EditCommand::SelectWord(1));
    assert_eq!(edit.selected(), "una frase");
}

#[test]
fn changes_to_a_field_are_undone_and_repeated() {
    fn write(edit: &mut TextEdit, text: &str) {
        text.chars()
            .for_each(|character| edit.apply(EditCommand::Insert(character)));
    }
    let mut edit = TextEdit::with_text("tre");
    let expect = |edit: &mut TextEdit, command, text: &str, before: &str| {
        edit.apply(command);
        assert_eq!((edit.text(), edit.before_caret()), (text, before));
    };
    // Una parola alla volta.
    write(&mut edit, " città belle");
    expect(&mut edit, EditCommand::Undo, "tre città ", "tre città ");
    expect(&mut edit, EditCommand::Undo, "tre ", "tre ");
    expect(&mut edit, EditCommand::Undo, "tre", "tre");
    expect(&mut edit, EditCommand::Undo, "tre", "tre");
    expect(&mut edit, EditCommand::Redo, "tre ", "tre ");
    expect(&mut edit, EditCommand::Redo, "tre città ", "tre città ");
    expect(
        &mut edit,
        EditCommand::Redo,
        "tre città belle",
        "tre città belle",
    );
    expect(
        &mut edit,
        EditCommand::Redo,
        "tre città belle",
        "tre città belle",
    );

    // I caratteri eliminati di seguito tornano insieme, nei due versi.
    edit.apply(EditCommand::Move(Motion::To(6)));
    edit.apply(EditCommand::Backspace);
    edit.apply(EditCommand::Backspace);
    edit.apply(EditCommand::Delete);
    assert_eq!(edit.text(), "tre tà belle");
    expect(&mut edit, EditCommand::Undo, "tre città belle", "tre cit");

    // Un testo incollato al posto di una selezione è una sola modifica, e poi non si ripete ciò che era annullato.
    edit.apply(EditCommand::SelectWord(5));
    edit.apply(EditCommand::Pasting(true));
    write(&mut edit, "case molto");
    edit.apply(EditCommand::Pasting(false));
    write(&mut edit, "!");
    expect(
        &mut edit,
        EditCommand::Redo,
        "tre case molto! belle",
        "tre case molto!",
    );
    expect(
        &mut edit,
        EditCommand::Undo,
        "tre case molto belle",
        "tre case molto",
    );
    expect(&mut edit, EditCommand::Undo, "tre città belle", "tre città");

    // Spostare il cursore separa le modifiche.
    edit.apply(EditCommand::Move(Motion::Start));
    write(&mut edit, "a");
    edit.apply(EditCommand::Move(Motion::End));
    write(&mut edit, "b");
    expect(
        &mut edit,
        EditCommand::Undo,
        "atre città belle",
        "atre città belle",
    );
    for _ in 0..300 {
        edit.apply(EditCommand::Move(Motion::End));
        write(&mut edit, "c");
    }
    (0..300).for_each(|_| edit.apply(EditCommand::Undo));
    assert_eq!(edit.text().len(), "atre città belle".len() + 200);

    // Una password non lascia tracce.
    let mut secret = TextEdit::secret();
    write(&mut secret, "segreta");
    secret.apply(EditCommand::Backspace);
    secret.apply(EditCommand::Undo);
    assert_eq!(secret.text(), "segret");
}

#[test]
fn every_line_of_a_question_is_said() {
    let line = |text: &str| Node::paragraph(text, TextRole::Body);
    let question = Node::column([
        line("Vuoi continuare?"),
        line("Uno."),
        line("Due"),
        line("Tre"),
        line("Quattro"),
        Node::button(NAME, "Annulla", ButtonStyle::Primary),
    ]);
    let area = Rect::new(0.0, 0.0, 400.0, 4000.0);
    let layers = vec![
        Layer::new(WidgetId::new("domanda"), "Domanda", area, question).modality(Modality::Dialog),
    ];
    let frame = Frame::new(&light(), layers, &Fixed);
    let mut ui = Interaction::default();
    ui.sync(&frame);
    ui.set_focus(&frame, NAME);
    assert_eq!(
        Narrator::default().update(&frame.semantics(&ui)).as_deref(),
        Some(
            "Domanda, finestra di dialogo. Vuoi continuare? Uno. Due. Tre. Quattro. Annulla, pulsante"
        )
    );
}

#[test]
fn a_long_question_never_hides_what_enter_would_do() {
    let question = Node::column([
        Node::paragraph("è".repeat(600), TextRole::Body),
        Node::button(NAME, "Non eliminare", ButtonStyle::Primary),
    ]);
    let area = Rect::new(0.0, 0.0, 400.0, 4000.0);
    let layers = vec![
        Layer::new(WidgetId::new("domanda"), "Domanda", area, question).modality(Modality::Dialog),
    ];
    let frame = Frame::new(&light(), layers, &Fixed);
    let mut ui = Interaction::default();
    ui.sync(&frame);
    ui.set_focus(&frame, NAME);
    let said = Narrator::default().update(&frame.semantics(&ui)).unwrap();
    assert!(said.len() <= 750, "{}", said.len());
    assert!(said.starts_with("Domanda") && said.ends_with("è… Non eliminare, pulsante"));
}

#[test]
fn arrows_follow_what_is_seen_in_right_to_left_text() {
    let mut edit = TextEdit::with_text("שלום עולם");
    let mut after = |command| {
        edit.apply(command);
        String::from(edit.before_caret())
    };
    assert_eq!(after(EditCommand::Move(Motion::Start)), "");
    assert_eq!(after(EditCommand::Move(Motion::Left)), "ש");
    assert_eq!(after(EditCommand::Move(Motion::PreviousWord)), "שלום");
    assert_eq!(after(EditCommand::Move(Motion::Right)), "שלו");
    // I tasti che eliminano seguono invece l'ordine di scrittura.
    assert_eq!(after(EditCommand::Backspace), "של");
    assert_eq!(after(EditCommand::Delete), "של");
    assert_eq!(after(EditCommand::Select(Motion::NextWord)), "");
    assert_eq!(edit.selected(), "של");
    edit.apply(EditCommand::Move(Motion::Left));
    assert_eq!(edit.before_caret(), "של");

    // Decide la prima lettera. Cifre e segni non contano.
    for (text, expected) in [
        ("12. שלום", true),
        ("٣ file", false),
        ("سلام file", true),
        ("file سلام", false),
        ("", false),
    ] {
        assert_eq!(is_rtl(text), expected, "{text}");
    }
    // In un campo segreto si vedono solo punti, che vanno da sinistra a destra.
    let mut secret = TextEdit::secret();
    "שלום"
        .chars()
        .for_each(|letter| secret.apply(EditCommand::Insert(letter)));
    secret.apply(EditCommand::Move(Motion::Left));
    assert_eq!(secret.before_caret(), "שלו");
}
