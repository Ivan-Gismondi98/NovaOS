//! Un elenco della spesa: usa pulsanti, menu, campi, elenchi, interruttori, cursori e domande, e ogni comando ha
//! un effetto vero sull'elenco o sull'aspetto. Non è un'applicazione del sistema.

#![forbid(unsafe_code)]

pub mod choices;
pub mod script;
#[cfg(target_os = "nova")]
pub mod settings;
pub mod steps;
pub mod tour;
pub mod writings;

use nova_display_protocol::Modifiers;
use nova_preferences::Preferences;
use nova_ui::core::{
    Action, Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextEdit, TextRole, WidgetId,
};
use nova_ui::theme::{Mode, ResolvedTheme, ThemeError, base, themes};
use nova_ui::{Application, Shortcut};

pub const TITLE: &str = "Spesa";
/// Dimensioni della finestra, in punti.
pub const SIZE: (u32, u32) = (760, 540);
pub const MINIMUM: (u32, u32) = (560, 400);

pub const THEME: WidgetId = WidgetId::new("tema");
pub const CONTRAST: WidgetId = WidgetId::new("contrasto");
pub const TEXT_SIZE: WidgetId = WidgetId::new("testo");
pub const ACTIONS: WidgetId = WidgetId::new("azioni");
pub const NAME: WidgetId = WidgetId::new("nome");
pub const ADD: WidgetId = WidgetId::new("aggiungi");
pub const LIST: WidgetId = WidgetId::new("elenco");
pub const ITEM: WidgetId = WidgetId::new("voce");
pub const DUPLICATE: WidgetId = WidgetId::new("duplica");
pub const SORT: WidgetId = WidgetId::new("ordina");
pub const REMOVE: WidgetId = WidgetId::new("elimina");
pub const CANCEL: WidgetId = WidgetId::new("annulla");
pub const CONFIRM: WidgetId = WidgetId::new("conferma");
const WINDOW: WidgetId = WidgetId::new("finestra");
const MENU: WidgetId = WidgetId::new("menu");
const QUESTION: WidgetId = WidgetId::new("domanda");

/// Tasti fisici della tastiera italiana.
const KEY_D: u16 = 0x07;
const DELETE: u16 = 0x4c;

const ITEMS: [&str; 24] = [
    "Pane",
    "Latte",
    "Uova",
    "Farina",
    "Zucchero",
    "Caffè",
    "Riso",
    "Pasta",
    "Pomodori",
    "Basilico",
    "Olio",
    "Sale",
    "Mele",
    "Pere",
    "Limoni",
    "Carote",
    "Patate",
    "Cipolle",
    "Burro",
    "Yogurt",
    "Formaggio",
    "Biscotti",
    "Miele",
    "Tè",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    Nothing,
    Menu,
    /// Conferma prima di eliminare.
    Question,
}

/// Prima scelta dell'applicazione, nello scenario che ne confronta la sola finestra: con la trasparenza si vedrebbe
/// anche ciò che c'è dietro.
pub const OPAQUE: &str = "trasparenza = spenta\n";

/// Riceve le scelte dell'utente sull'aspetto, nel formato del servizio delle preferenze.
pub type Ask = Box<dyn FnMut(&str)>;

pub struct Shopping {
    /// Aspetto del sistema.
    theme: ResolvedTheme,
    ask: Ask,
    items: Vec<String>,
    selected: Option<usize>,
    name: TextEdit,
    error: Option<String>,
    scroll: f32,
    open: Open,
}

impl Shopping {
    /// L'applicazione non cambia da sola il proprio aspetto: lo chiede con `ask`, e mostra quello che arriva.
    pub fn new(ask: Ask) -> Result<Self, ThemeError> {
        Ok(Self {
            theme: choices::theme(&Preferences::default())?.0,
            ask,
            items: ITEMS.map(String::from).to_vec(),
            selected: None,
            name: TextEdit::default(),
            error: None,
            scroll: 0.0,
            open: Open::Nothing,
        })
    }

    pub fn items(&self) -> &[String] {
        &self.items
    }

    pub fn selected(&self) -> Option<&str> {
        self.items.get(self.selected?).map(String::as_str)
    }

    pub fn theme(&self) -> &ResolvedTheme {
        &self.theme
    }

    fn theme_index(&self) -> usize {
        let id = self.theme.theme.id;
        themes::ALL
            .iter()
            .position(|theme| theme.id == id)
            .unwrap_or_default()
    }

    fn choose_theme(&mut self, index: usize) {
        let Some(theme) = themes::ALL.get(index) else {
            return;
        };
        let mode = match theme.mode {
            Mode::Light => "chiaro",
            Mode::Dark => "scuro",
        };
        (self.ask)(&format!("tema-{mode} = {}\naspetto = {mode}\n", theme.id.0));
    }

    fn add(&mut self) {
        let name = self.name.text().trim();
        if name.is_empty() {
            self.error = Some("Scrivi che cosa aggiungere".into());
            return;
        }
        if self.items.iter().any(|item| item == name) {
            self.error = Some(format!("{name} è già nell'elenco"));
            return;
        }
        self.items.insert(0, name.into());
        self.name = TextEdit::default();
        self.error = None;
        self.selected = Some(0);
        self.scroll = 0.0;
    }

    fn duplicate(&mut self) {
        if let Some(index) = self.selected
            && let Some(item) = self.items.get(index)
        {
            let copy = format!("{item} (copia)");
            self.items.insert(index + 1, copy);
            self.selected = Some(index + 1);
        }
    }

    fn sort(&mut self) {
        let selected = self.selected().map(String::from);
        self.items.sort_by_key(|item| item.to_lowercase());
        self.selected =
            selected.and_then(|selected| self.items.iter().position(|item| *item == selected));
    }

    fn remove(&mut self) {
        if let Some(index) = self.selected.take()
            && index < self.items.len()
        {
            self.items.remove(index);
        }
    }

    fn sidebar(&self) -> Node {
        let chosen = self.theme_index();
        let mut nodes = vec![Node::text("Aspetto", TextRole::Heading)];
        nodes.extend(themes::ALL.iter().enumerate().map(|(index, theme)| {
            let icon = match theme.mode {
                Mode::Light => "brightness",
                Mode::Dark => "moon",
            };
            Node::nav_item(THEME.item(index as u32), icon, theme.name, index == chosen)
        }));
        let scale = self.theme.text_scale.factor();
        nodes.extend([
            Node::separator(),
            Node::switch(CONTRAST, "Contrasto", self.theme.increased_contrast),
            Node::text("Dimensione del testo", TextRole::Caption).secondary(),
            Node::slider(TEXT_SIZE, "Dimensione del testo", scale - 1.0)
                .value_text(format!("{:.0}%", scale * 100.0)),
            Node::spacer(),
        ]);
        Node::column(nodes)
            .padding(base::SPACE_3)
            .gap(base::SPACE_2)
            .width(Length::Fixed(200.0 + 60.0 * (scale - 1.0)))
            .surface(Surface::Sidebar)
    }

    fn content(&self) -> Node {
        let rows: Vec<Node> = (0..)
            .zip(&self.items)
            .map(|(index, item)| {
                let is_selected = self.selected == Some(index as usize);
                Node::nav_item(ITEM.item(index), "leaf", item, is_selected)
            })
            .collect();
        let count = match self.items.len() {
            1 => "1 voce".into(),
            count => format!("{count} voci"),
        };
        Node::column([
            Node::row([
                Node::text("Elenco della spesa", TextRole::Title).width(Length::Fill),
                Node::button(ACTIONS, "Azioni", ButtonStyle::Secondary)
                    .leading_icon("chevron-down"),
            ])
            .gap(base::SPACE_3),
            Node::row([
                Node::field(NAME, "Nuova voce", "Che cosa serve?", &self.name)
                    .error(self.error.clone()),
                Node::button(ADD, "Aggiungi", ButtonStyle::Primary),
            ])
            .align(Align::Start)
            .gap(base::SPACE_3),
            Node::scroll(
                LIST,
                "Voci",
                self.scroll,
                Node::column(rows).padding(base::SPACE_1).gap(2.0),
            ),
            Node::text(count, TextRole::Caption).secondary(),
        ])
        .padding(base::SPACE_4)
        .gap(base::SPACE_3)
        .width(Length::Fill)
    }

    fn menu(&self) -> Layer {
        let needs_item = self.selected.is_none();
        let items = Node::column([
            Node::menu_item(DUPLICATE, "Duplica", Some("Ctrl+D")).disabled(needs_item),
            Node::menu_item(SORT, "Ordina per nome", None),
            Node::separator(),
            Node::menu_item(REMOVE, "Elimina…", Some("Canc")).disabled(needs_item),
        ])
        .padding(6.0)
        .surface(Surface::Panel);
        let width = 240.0 * self.theme.text_scale.factor();
        Layer::menu(MENU, "Azioni", ACTIONS, width, items)
    }

    fn question(&self) -> Layer {
        let name = self.selected().unwrap_or_default();
        let content = Node::column([
            Node::paragraph(format!("Eliminare {name}?"), TextRole::Heading),
            Node::paragraph("La voce non si può recuperare.", TextRole::Body).secondary(),
            Node::row([
                Node::spacer(),
                Node::button(CANCEL, "Annulla", ButtonStyle::Secondary),
                Node::button(CONFIRM, "Elimina", ButtonStyle::Primary),
            ])
            .gap(base::SPACE_2),
        ])
        .padding(base::SPACE_4)
        .gap(base::SPACE_3)
        .surface(Surface::Panel);
        let width = 340.0 * self.theme.text_scale.factor();
        Layer::dialog(QUESTION, "Conferma", width, content)
    }
}

impl Application for Shopping {
    fn restyled(&mut self, theme: &ResolvedTheme) {
        self.theme = *theme;
    }

    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let root = Node::row([self.sidebar(), self.content()]).align(Align::Stretch);
        let window = Layer::new(WINDOW, TITLE, Rect::new(0.0, 0.0, width, height), root);
        let mut layers = vec![window];
        match self.open {
            Open::Nothing => {}
            Open::Menu => layers.push(self.menu()),
            Open::Question => layers.push(self.question()),
        }
        layers
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(id) => {
                self.open = match id {
                    ACTIONS => Open::Menu,
                    REMOVE => Open::Question,
                    _ => Open::Nothing,
                };
                match id {
                    CONTRAST => {
                        let value = if self.theme.increased_contrast {
                            "normale"
                        } else {
                            "aumentato"
                        };
                        (self.ask)(&format!("contrasto = {value}\n"));
                    }
                    ADD => self.add(),
                    DUPLICATE => self.duplicate(),
                    SORT => self.sort(),
                    CONFIRM => self.remove(),
                    _ => {
                        let theme =
                            (0..themes::ALL.len()).find(|index| id == THEME.item(*index as u32));
                        let item =
                            (0..self.items.len()).find(|index| id == ITEM.item(*index as u32));
                        if let Some(index) = theme {
                            self.choose_theme(index);
                        } else if item.is_some() {
                            self.selected = item;
                        }
                    }
                }
            }
            Action::SetValue(TEXT_SIZE, value) => {
                // Passi del 5%.
                let percent = 100 + 5 * (value * 20.0).round() as u16;
                (self.ask)(&format!("testo = {percent}%\n"));
            }
            Action::Edit(NAME, command) => {
                self.name.apply(command);
                self.error = None;
            }
            Action::Scroll(LIST, offset) => self.scroll = offset,
            Action::Submit(NAME) => self.add(),
            Action::Dismiss(_) => self.open = Open::Nothing,
            _ => {}
        }
    }

    fn shortcut(&mut self, shortcut: Shortcut) -> bool {
        let control = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        if self.open != Open::Nothing || self.selected.is_none() {
            return false;
        }
        match shortcut {
            Shortcut {
                code: KEY_D,
                modifiers,
            } if modifiers == control => self.duplicate(),
            Shortcut {
                code: DELETE,
                modifiers,
            } if modifiers == Modifiers::default() => self.open = Open::Question,
            _ => return false,
        }
        true
    }
}
