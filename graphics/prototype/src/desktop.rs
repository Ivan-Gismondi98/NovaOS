//! Desktop dimostrativo costruito con i componenti di `nova-ui-core`.
//!
//! Funzionano davvero la navigazione nelle cartelle di Linux, in sola lettura, la ricerca
//! per nome e le preferenze del tema. I servizi che NOVA non ha ancora sono dichiarati non
//! disponibili e non mostrano valori.

use std::fs;
use std::io;
use std::path::PathBuf;

use nova_theme::{
    Appearance, DockPlacement, MinuteOfDay, Preferences, ResolvedTheme, TextScale, ThemeError,
    ThemeId, ThemeManager, base, themes,
};
use nova_ui_core::{
    Action, Align, Availability, ButtonStyle, Layer, Length, Modality, Node, Rect, Surface,
    TextEdit, TextRole, WidgetId,
};

pub const FILES: WidgetId = WidgetId::new("rusty-files");
pub const ENTRY: WidgetId = WidgetId::new("elemento");
pub const UP: WidgetId = WidgetId::new("cartella-superiore");
pub const SEARCH: WidgetId = WidgetId::new("cerca");
pub const SETTINGS: WidgetId = WidgetId::new("rusty-settings");
pub const THEME: WidgetId = WidgetId::new("tema");
pub const CONTRAST: WidgetId = WidgetId::new("contrasto");
pub const TRANSPARENCY: WidgetId = WidgetId::new("trasparenza");
pub const TEXT_SIZE: WidgetId = WidgetId::new("dimensione-testo");
pub const QUICK: WidgetId = WidgetId::new("controlli-rapidi");
pub const QUICK_BUTTON: WidgetId = WidgetId::new("pulsante-controlli-rapidi");
pub const DARK: WidgetId = WidgetId::new("modalita-scura");
pub const APPLICATIONS: WidgetId = WidgetId::new("applicazioni");
pub const MENU: WidgetId = WidgetId::new("menu-applicazioni");
pub const OPEN: WidgetId = WidgetId::new("apri");
pub const CLOSE: WidgetId = WidgetId::new("chiudi");
const BAR: WidgetId = WidgetId::new("barra");
const DOCK: WidgetId = WidgetId::new("dock");
const SIDE_DOCK: WidgetId = WidgetId::new("dock-laterale");
const NOTICE: WidgetId = WidgetId::new("avviso");

const NO_SERVICE: &str = "Servizio assente";
/// Le preferenze qui usate non dipendono dall'ora.
const NOON: MinuteOfDay = match MinuteOfDay::new(12, 0) {
    Some(time) => time,
    None => panic!("ora valida"),
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
}

/// Cartella mostrata da RustyFiles.
#[derive(Clone, Debug)]
pub struct Folder {
    /// `None` per gli elenchi fissi delle immagini di prova.
    path: Option<PathBuf>,
    name: String,
    entries: Vec<Entry>,
}

impl Folder {
    pub fn read(path: PathBuf) -> io::Result<Self> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            entries.push(Entry {
                name: entry.file_name().to_string_lossy().into_owned(),
                folder: entry.file_type()?.is_dir(),
            });
        }
        // Prima le cartelle, poi i file, ciascuno in ordine alfabetico.
        entries.sort_by_key(|entry| (!entry.folder, entry.name.to_lowercase()));
        let name = path
            .file_name()
            .map_or_else(|| "/".into(), |name| name.to_string_lossy().into_owned());
        Ok(Self {
            path: Some(path),
            name,
            entries,
        })
    }

    /// Elenco fisso, uguale su ogni computer.
    pub fn fixed(name: &str, entries: &[(&str, bool)]) -> Self {
        Self {
            path: None,
            name: name.into(),
            entries: entries
                .iter()
                .map(|(name, folder)| Entry {
                    name: (*name).into(),
                    folder: *folder,
                })
                .collect(),
        }
    }
}

#[derive(Debug)]
pub enum DesktopError {
    Theme(ThemeError),
    Folder(io::Error),
}

impl std::fmt::Display for DesktopError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Theme(error) => write!(formatter, "preferenza rifiutata: {error}"),
            Self::Folder(error) => write!(formatter, "cartella non leggibile: {error}"),
        }
    }
}

impl std::error::Error for DesktopError {}

/// Stato dell'intera dimostrazione; i componenti lo ricevono e non lo conservano.
pub struct Desktop {
    manager: ThemeManager<'static>,
    folder: Folder,
    selected: Option<u32>,
    search: TextEdit,
    files_open: bool,
    settings_open: bool,
    menu_open: bool,
    quick_open: bool,
}

impl Desktop {
    pub fn new(theme: ThemeId, folder: Folder) -> Result<Self, DesktopError> {
        let preferences = select_theme(Preferences::default(), theme);
        Ok(Self {
            manager: ThemeManager::new(themes::ALL, preferences, NOON)
                .map_err(DesktopError::Theme)?,
            folder,
            selected: None,
            search: TextEdit::default(),
            files_open: true,
            settings_open: true,
            menu_open: false,
            quick_open: true,
        })
    }

    pub fn theme(&self) -> &ResolvedTheme {
        self.manager.current()
    }

    pub fn preferences(&self) -> Preferences {
        *self.manager.preferences()
    }

    pub fn set_preferences(&mut self, preferences: Preferences) -> Result<(), DesktopError> {
        self.manager
            .apply(preferences, NOON)
            .map(|_| ())
            .map_err(DesktopError::Theme)
    }

    pub fn folder_name(&self) -> &str {
        &self.folder.name
    }

    /// Elementi che corrispondono alla ricerca, con l'indice nella cartella.
    pub fn visible_entries(&self) -> impl Iterator<Item = (u32, &Entry)> {
        let query = self.search.text().to_lowercase();
        (0..)
            .zip(&self.folder.entries)
            .filter(move |(_, entry)| entry.name.to_lowercase().contains(&query))
    }

    pub fn apply(&mut self, action: Action) -> Result<(), DesktopError> {
        let mut preferences = self.preferences();
        match action {
            Action::Activate(DARK) => {
                preferences.appearance = match preferences.appearance {
                    Appearance::Dark => Appearance::Light,
                    _ => Appearance::Dark,
                };
            }
            Action::Activate(CONTRAST) => {
                preferences.increased_contrast = !preferences.increased_contrast;
            }
            Action::Activate(TRANSPARENCY) => {
                preferences.reduced_transparency = !preferences.reduced_transparency;
            }
            Action::SetValue(TEXT_SIZE, value) => {
                // Passi del 5%, per evitare dimensioni intermedie illeggibili.
                let percent = 100 + (value * 20.0).round() as u16 * 5;
                if let Some(scale) = TextScale::from_percent(percent) {
                    preferences.text_scale = scale;
                }
            }
            Action::Edit(SEARCH, command) => {
                self.search.apply(command);
                self.selected = None;
            }
            Action::Activate(UP) => {
                let parent = self.folder.path.as_ref().and_then(|path| path.parent());
                if let Some(parent) = parent {
                    let parent = parent.to_owned();
                    self.open_folder(parent)?;
                }
            }
            Action::Activate(QUICK_BUTTON) => self.quick_open = !self.quick_open,
            Action::Activate(APPLICATIONS) => self.menu_open = true,
            Action::Dismiss(MENU) => self.menu_open = false,
            Action::Activate(id) => {
                if let Some(theme) = (0..)
                    .zip(themes::ALL)
                    .find_map(|(index, theme)| (id == THEME.item(index)).then_some(theme.id))
                {
                    preferences = select_theme(preferences, theme);
                } else if let Some(index) =
                    (0..self.folder.entries.len() as u32).find(|index| id == ENTRY.item(*index))
                {
                    self.activate_entry(index)?;
                } else {
                    self.activate_window(id);
                }
            }
            _ => {}
        }
        self.set_preferences(preferences)
    }

    fn activate_window(&mut self, id: WidgetId) {
        // Ogni applicazione si apre dal menu, dal dock in basso e da quello laterale.
        if [0, 2, 4].map(|item| OPEN.item(item)).contains(&id) {
            self.files_open = true;
        } else if [1, 3, 5].map(|item| OPEN.item(item)).contains(&id) {
            self.settings_open = true;
        } else if id == CLOSE {
            self.files_open = false;
        } else if id == CLOSE.item(1) {
            self.settings_open = false;
        }
        self.menu_open = false;
    }

    /// La prima attivazione seleziona, la seconda apre la cartella.
    fn activate_entry(&mut self, index: u32) -> Result<(), DesktopError> {
        let folder = self.folder.entries.get(index as usize).filter(|e| e.folder);
        if self.selected == Some(index)
            && let (Some(entry), Some(path)) = (folder, &self.folder.path)
        {
            let path = path.join(&entry.name);
            return self.open_folder(path);
        }
        self.selected = Some(index);
        Ok(())
    }

    fn open_folder(&mut self, path: PathBuf) -> Result<(), DesktopError> {
        self.folder = Folder::read(path).map_err(DesktopError::Folder)?;
        self.selected = None;
        self.search = TextEdit::default();
        Ok(())
    }

    /// Livelli della schermata, per uno schermo di `width` × `height` pixel logici.
    pub fn layers(&self, width: f32, height: f32) -> Vec<Layer> {
        let theme = self.theme();
        let mut layers = vec![self.bar(width)];
        let side = matches!(theme.dock, DockPlacement::Side | DockPlacement::Both);
        let left = if side {
            layers.push(self.side_dock());
            base::SIZE_DOCK_SIDE + 2.0 * base::SPACE_4
        } else {
            base::SPACE_6
        };
        let top = self.bar_height() + base::SPACE_6;
        let quick_width = base::SIZE_QUICK_PANEL * theme.text_scale.factor().min(1.6);
        let quick_left = width - quick_width - base::SPACE_4;
        // Con il testo ingrandito le finestre si dispongono una sull'altra, come sul desktop.
        if self.files_open {
            let area = Rect::new(
                left,
                top,
                (quick_left - left - base::SPACE_4).min(760.0),
                (height - top - 110.0).min(500.0),
            );
            layers.push(self.files(area, self.settings_open));
        }
        if self.settings_open {
            let size = 440.0 * theme.text_scale.factor().min(1.5);
            // Con il testo molto grande la finestra serve intera, quindi parte dall'alto.
            let y = if theme.text_scale.factor() > 1.3 {
                top
            } else {
                440.0
            };
            let area = Rect::new(width - size - base::SPACE_4, y, size, 0.0);
            layers.push(self.settings(area));
        }
        if self.quick_open {
            layers.push(self.quick(Rect::new(quick_left, top - 8.0, quick_width, 0.0)));
        }
        if matches!(theme.dock, DockPlacement::Bottom | DockPlacement::Both) {
            layers.push(self.dock(width, height));
        }
        let notice_height = theme.text(base::TYPE_CAPTION).line_height + 12.0;
        layers.push(Layer::new(
            NOTICE,
            "Avviso",
            Rect::new(
                base::SPACE_4,
                height - notice_height - base::SPACE_3,
                250.0 * theme.text_scale.factor(),
                0.0,
            ),
            Node::column([Node::text(
                "Prototipo su Linux: nessun servizio NOVA",
                TextRole::Caption,
            )])
            .padding(6.0)
            .surface(Surface::Panel),
        ));
        if self.menu_open {
            layers.push(self.menu());
        }
        layers
    }

    fn bar_height(&self) -> f32 {
        let text = self.theme().text(base::TYPE_BODY).line_height;
        base::SIZE_TOPBAR.max(text + base::SPACE_4)
    }

    fn bar(&self, width: f32) -> Layer {
        let content = Node::row([
            Node::row([]).width(Length::Fixed(base::SPACE_1)),
            Node::picture("simbolo-semplificato", 24.0),
            Node::text("NOVA OS", TextRole::Heading),
            Node::button(APPLICATIONS, "Applicazioni", ButtonStyle::Plain),
            Node::spacer(),
            Node::text("Prototipo", TextRole::Caption).secondary(),
            Node::icon_button(QUICK_BUTTON, "settings", "Controlli rapidi"),
            Node::row([]).width(Length::Fixed(base::SPACE_1)),
        ])
        .gap(base::SPACE_3)
        .padding(base::SPACE_1)
        .surface(Surface::Bar);
        Layer::new(
            BAR,
            "Barra superiore",
            Rect::new(0.0, 0.0, width, self.bar_height()),
            content,
        )
    }

    fn title_bar(&self, icon: &'static str, title: &str, close: WidgetId) -> Node {
        Node::row([
            Node::picture(icon, 22.0),
            Node::text(title, TextRole::Label),
            Node::spacer(),
            Node::icon_button(close, "close", format!("Chiudi {title}")),
        ])
        .gap(base::SPACE_2)
        .padding(base::SPACE_2)
        .surface(Surface::TitleBar)
    }

    fn files(&self, area: Rect, inactive: bool) -> Layer {
        let places = [
            ("home", "Home"),
            ("document", "Documenti"),
            ("image", "Immagini"),
            ("download", "Download"),
            ("trash", "Cestino"),
        ];
        let sidebar = Node::column(
            std::iter::once(Node::text("Preferiti", TextRole::Caption).secondary())
                .chain((0..).zip(places).map(|(index, (icon, label))| {
                    // I percorsi preferiti richiedono il profilo utente di NOVA.
                    Node::nav_item(FILES.item(index + 1), icon, label, false).disabled(true)
                }))
                .collect::<Vec<_>>(),
        )
        .gap(2.0)
        .padding(base::SPACE_2)
        .surface(Surface::Sidebar)
        .width(Length::Fixed(sidebar_width(self.theme())));

        let inner = area.width - 2.0 * base::SPACE_2 - sidebar_width(self.theme());
        let columns = (inner / (base::SIZE_GRID_PITCH * self.theme().text_scale.factor()))
            .floor()
            .max(1.0) as usize;
        let caption = self.theme().text(base::TYPE_CAPTION).line_height;
        let icon_size = base::SIZE_FILE_ICON * (1.0 + self.theme().text_scale.factor()) / 2.0;
        let row_height = icon_size + 2.0 * caption + base::SPACE_4;
        let used = 38.0 + 46.0 + caption + 4.0 * base::SPACE_3;
        let rows = ((area.height - used) / row_height).floor().max(1.0) as usize;

        let entries: Vec<_> = self.visible_entries().collect();
        let shown = entries.len().min(rows * columns);
        let mut content: Vec<Node> = entries[..shown]
            .chunks(columns)
            .map(|chunk| {
                let mut cells: Vec<Node> = chunk
                    .iter()
                    .map(|(index, entry)| {
                        Node::grid_item(
                            ENTRY.item(*index),
                            icon_for(entry),
                            base::SIZE_FILE_ICON,
                            entry.name.as_str(),
                            self.selected == Some(*index),
                        )
                    })
                    .collect();
                cells.resize(columns, Node::spacer().height(Length::Content));
                Node::row(cells).align(Align::Start).gap(base::SPACE_1)
            })
            .collect();
        content.push(Node::spacer());
        // Lo scorrimento non esiste ancora: gli elementi esclusi vengono contati.
        let summary = match entries.len() - shown {
            0 => format!("{} elementi", entries.len()),
            hidden => format!("{} elementi, {hidden} non visibili", entries.len()),
        };
        content.push(Node::text(summary, TextRole::Caption).secondary());

        let toolbar = Node::row([
            Node::icon_button(UP, "arrow-up", "Cartella superiore")
                .disabled(self.folder.path.is_none()),
            Node::text(self.folder.name.as_str(), TextRole::Label).width(Length::Fill),
            Node::field(SEARCH, "Cerca", "Cerca nella cartella", &self.search)
                .leading_icon("search"),
        ])
        .padding(base::SPACE_2)
        .gap(base::SPACE_2);
        let root = Node::column([
            self.title_bar("files", "RustyFiles", CLOSE),
            toolbar,
            Node::row([
                sidebar,
                Node::separator(),
                Node::column(content)
                    .width(Length::Fill)
                    .gap(base::SPACE_1)
                    .padding(base::SPACE_2),
            ])
            .align(Align::Stretch)
            .height(Length::Fill),
        ])
        .surface(Surface::Window);
        let layer = Layer::new(FILES, "RustyFiles", area, root);
        if inactive { layer.inactive() } else { layer }
    }

    fn settings(&self, area: Rect) -> Layer {
        let preferences = self.preferences();
        let current = self.theme().theme.id;
        let choices: Vec<Node> = (0..)
            .zip(themes::ALL)
            .map(|(index, theme)| {
                Node::nav_item(
                    THEME.item(index),
                    if theme.id == current {
                        "check"
                    } else {
                        "palette"
                    },
                    theme.name,
                    theme.id == current,
                )
            })
            .collect();
        let factor = preferences.text_scale.factor();
        let content = Node::column([
            Node::text("Aspetto", TextRole::Title),
            Node::column(choices)
                .gap(2.0)
                .padding(base::SPACE_1)
                .surface(Surface::Card),
            Node::switch(
                CONTRAST,
                "Contrasto elevato",
                preferences.increased_contrast,
            ),
            Node::switch(
                TRANSPARENCY,
                "Riduci trasparenza",
                preferences.reduced_transparency,
            ),
            Node::text("Dimensione del testo", TextRole::Body),
            Node::slider(TEXT_SIZE, "Dimensione del testo", factor - 1.0)
                .value_text(format!("{}%", (factor * 100.0).round())),
        ])
        .gap(6.0)
        .padding(base::SPACE_3);
        let root = Node::column([
            self.title_bar("settings", "RustySettings", CLOSE.item(1)),
            content,
        ])
        .surface(Surface::Window);
        Layer::new(SETTINGS, "RustySettings", area, root)
    }

    fn quick(&self, area: Rect) -> Layer {
        let missing = || Availability::Unavailable(NO_SERVICE.into());
        let dark = self.preferences().appearance == Appearance::Dark;
        let tile = |index, icon, label| {
            Node::tile(QUICK.item(index), icon, label, false).availability(missing())
        };
        let root = Node::column([
            Node::text("Controlli rapidi", TextRole::Heading),
            Node::row([
                tile(1, "wifi-off", "Wi-Fi"),
                tile(2, "bluetooth-off", "Bluetooth"),
                Node::tile(DARK, "moon", "Modalità scura", dark),
            ])
            .align(Align::Stretch)
            .gap(base::SPACE_2),
            Node::row([
                tile(3, "leaf", "Risparmio energia"),
                tile(4, "vpn", "VPN"),
                tile(5, "airplane", "Modalità aereo"),
            ])
            .align(Align::Stretch)
            .gap(base::SPACE_2),
            slider_row(6, "brightness", "Luminosità", missing()),
            slider_row(7, "volume-off", "Volume", missing()),
        ])
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Panel);
        Layer::new(QUICK, "Controlli rapidi", area, root)
    }

    /// Applicazioni nel dock: si aprono solo quelle che il prototipo contiene.
    fn dock_items(&self, first: u32) -> [Node; 2] {
        [
            Node::dock_item(OPEN.item(first), "files", "RustyFiles", self.files_open),
            Node::dock_item(
                OPEN.item(first + 1),
                "settings",
                "RustySettings",
                self.settings_open,
            ),
        ]
    }

    fn dock(&self, width: f32, height: f32) -> Layer {
        let gap = base::SIZE_DOCK_PITCH - base::SIZE_DOCK_ICON;
        let size = 2.0 * base::SIZE_DOCK_PITCH + base::SPACE_2;
        let root = Node::row(self.dock_items(2))
            .gap(gap)
            .padding(gap * 0.7)
            .surface(Surface::Dock);
        Layer::new(
            DOCK,
            "Dock",
            Rect::new(
                (width - size) / 2.0,
                height - base::SIZE_DOCK - base::SPACE_3,
                size,
                base::SIZE_DOCK,
            ),
            root,
        )
    }

    fn side_dock(&self) -> Layer {
        let root = Node::column(self.dock_items(4))
            .align(Align::Center)
            .gap(base::SPACE_5)
            .padding(base::SPACE_4)
            .surface(Surface::Panel);
        Layer::new(
            SIDE_DOCK,
            "Dock laterale",
            Rect::new(
                base::SPACE_4,
                self.bar_height() + base::SPACE_4,
                base::SIZE_DOCK_SIDE,
                0.0,
            ),
            root,
        )
    }

    fn menu(&self) -> Layer {
        let factor = self.theme().text_scale.factor();
        let root = Node::column([
            Node::menu_item(OPEN, "RustyFiles", None),
            Node::menu_item(OPEN.item(1), "RustySettings", None),
        ])
        .padding(6.0)
        .surface(Surface::Panel);
        Layer::new(
            MENU,
            "Applicazioni",
            Rect::new(150.0 * factor, self.bar_height() + 4.0, 200.0 * factor, 0.0),
            root,
        )
        .modality(Modality::Popup)
    }
}

fn select_theme(mut preferences: Preferences, id: ThemeId) -> Preferences {
    let dark = themes::ALL
        .iter()
        .any(|theme| theme.id == id && theme.mode == nova_theme::Mode::Dark);
    if dark {
        preferences.dark_theme = id;
        preferences.appearance = Appearance::Dark;
    } else {
        preferences.light_theme = id;
        preferences.appearance = Appearance::Light;
    }
    preferences
}

fn sidebar_width(theme: &ResolvedTheme) -> f32 {
    156.0 * theme.text_scale.factor().min(1.5)
}

fn slider_row(index: u32, icon: &'static str, label: &str, state: Availability) -> Node {
    Node::row([
        // Allineata al binario, non al testo di stato che sta sotto.
        Node::row([Node::icon(icon, 20.0)]).height(Length::Fixed(base::SIZE_HIT_MIN)),
        Node::slider(QUICK.item(index), label, 0.0).availability(state),
    ])
    .align(Align::Start)
    .gap(base::SPACE_2)
}

fn icon_for(entry: &Entry) -> &'static str {
    if entry.folder {
        return "folder";
    }
    let extension = entry.name.rsplit_once('.').map(|(_, extension)| extension);
    match extension {
        Some("md" | "txt" | "rs" | "toml" | "lock" | "yml") => "file-text",
        Some("png" | "jpg" | "svg") => "file-image",
        Some("zip" | "gz" | "xz") => "archive",
        _ => "file",
    }
}
