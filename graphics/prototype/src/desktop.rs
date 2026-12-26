//! Desktop dimostrativo costruito con i componenti di `nova-ui-core`.
//!
//! Funzionano davvero la navigazione nelle cartelle di Linux, in sola lettura, la ricerca
//! per nome e le preferenze del tema. I servizi che NOVA non ha ancora sono dichiarati non
//! disponibili e non mostrano valori.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use nova_interaction::{
    Assistance, Button, Engine as Rules, Interaction as Gesture, Operation, Preset, ProfileLibrary,
    Scope,
};
use nova_theme::{
    Appearance, DockPlacement, MinuteOfDay, Preferences, ResolvedTheme, TextScale, ThemeError,
    ThemeId, ThemeManager, base, themes,
};
use nova_ui_core::{
    Action, Align, Availability, ButtonStyle, Layer, LayerColor, Length, Modality, Node, Point,
    Rect, Surface, TextEdit, TextRole, WidgetId,
};

use crate::arrangement::{Arrangement, Editor, MAX_GROWTH};
use crate::cost::{AUTOMATIC_LIMIT, TransparencyCost, TransparencyMode};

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
pub const PAGE: WidgetId = WidgetId::new("pagina");
pub const PROFILE: WidgetId = WidgetId::new("profilo");
pub const SINGLE_CLICK: WidgetId = WidgetId::new("clic-singolo");
pub const SIMPLE_ONLY: WidgetId = WidgetId::new("solo-gesti-semplici");
pub const HOLD_TIME: WidgetId = WidgetId::new("durata-pressioni");
pub const ARRANGE: WidgetId = WidgetId::new("modifica-disposizione");
pub const CONTEXT: WidgetId = WidgetId::new("menu-contestuale");
pub const CHOICE: WidgetId = WidgetId::new("voce");
pub const PREVIEW: WidgetId = WidgetId::new("anteprima");
pub const CLOSE_PREVIEW: WidgetId = WidgetId::new("chiudi-anteprima");
pub const EDITOR: WidgetId = WidgetId::new("modifica");
pub const GRIP: WidgetId = WidgetId::new("presa");
pub const EDIT_WIDTH: WidgetId = WidgetId::new("larghezza");
pub const EDIT_OPACITY: WidgetId = WidgetId::new("opacita");
pub const EDIT_RADIUS: WidgetId = WidgetId::new("arrotondamento");
pub const EDIT_COLOR: WidgetId = WidgetId::new("colore");
pub const EDIT_VISIBLE: WidgetId = WidgetId::new("visibile");
pub const EDIT_CANCEL: WidgetId = WidgetId::new("annulla-modifica");
pub const EDIT_RESET: WidgetId = WidgetId::new("ripristina");
pub const EDIT_DONE: WidgetId = WidgetId::new("fine-modifica");
pub const BAR: WidgetId = WidgetId::new("barra");
pub const DOCK: WidgetId = WidgetId::new("dock");
pub const SIDE_DOCK: WidgetId = WidgetId::new("dock-laterale");
const NOTICE: WidgetId = WidgetId::new("avviso");

const GRIP_LAYER: WidgetId = WidgetId::new("livello-presa");
/// Colori ammessi in Edit Mode.
const COLORS: [(&str, Option<LayerColor>); 3] = [
    ("Come il tema", None),
    ("Come le finestre", Some(LayerColor::Window)),
    ("Come i titoli", Some(LayerColor::TitleBar)),
];
const MAX_RADIUS: f32 = 40.0;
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
    Interaction(nova_interaction::Problem),
    Profile(nova_interaction::LibraryError),
}

impl std::fmt::Display for DesktopError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Theme(error) => write!(formatter, "preferenza rifiutata: {error}"),
            Self::Folder(error) => write!(formatter, "cartella non leggibile: {error}"),
            Self::Interaction(error) => write!(formatter, "profilo rifiutato: {error}"),
            Self::Profile(error) => write!(formatter, "profilo non salvato: {error}"),
        }
    }
}

impl std::error::Error for DesktopError {}

/// Elemento a cui si riferisce un'operazione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Entry(u32),
    /// Parte della Desktop Shell che si può modificare.
    Component(WidgetId),
    Desktop,
    /// Contenuto di una finestra o parte non modificabile.
    Other,
}

struct ContextMenu {
    position: Point,
    subject: Subject,
    operations: Vec<Operation>,
}

struct Preview {
    entry: Entry,
    /// Dati letti dal file, oppure il motivo per cui mancano.
    lines: Vec<String>,
}

/// Stato dell'intera dimostrazione; i componenti lo ricevono e non lo conservano.
pub struct Desktop {
    manager: ThemeManager<'static>,
    folder: Folder,
    selected: BTreeSet<u32>,
    /// Un clic aggiunge o toglie dalla selezione.
    selecting: bool,
    search: TextEdit,
    files_open: bool,
    settings_open: bool,
    menu_open: bool,
    quick_open: bool,
    interaction_page: bool,
    profiles: ProfileLibrary,
    assistance: Assistance,
    rules: Rules,
    /// Ultima interazione riconosciuta, mostrata nelle Impostazioni come prova.
    recognized: String,
    message: Option<String>,
    context: Option<ContextMenu>,
    preview: Option<Preview>,
    arrangement: Arrangement,
    editor: Option<Editor>,
    transparency_mode: TransparencyMode,
    transparency_cost: Option<TransparencyCost>,
}

impl Desktop {
    pub fn new(theme: ThemeId, folder: Folder) -> Result<Self, DesktopError> {
        let preferences = select_theme(Preferences::default(), theme);
        Ok(Self {
            manager: ThemeManager::new(themes::ALL, preferences, NOON)
                .map_err(DesktopError::Theme)?,
            folder,
            selected: BTreeSet::new(),
            selecting: false,
            search: TextEdit::default(),
            files_open: true,
            settings_open: true,
            menu_open: false,
            quick_open: true,
            interaction_page: false,
            rules: Rules::new(Preset::Standard.profile(), Assistance::default())
                .map_err(DesktopError::Interaction)?,
            profiles: ProfileLibrary::default(),
            assistance: Assistance::default(),
            recognized: "Nessuna".into(),
            message: None,
            context: None,
            preview: None,
            arrangement: Arrangement::default(),
            editor: None,
            transparency_mode: TransparencyMode::default(),
            transparency_cost: None,
        })
    }

    /// Testo nell'avviso in basso.
    pub fn show_message(&mut self, message: &str) {
        self.message = Some(message.into());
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

    /// Tema attivo come sarebbe con o senza trasparenza.
    pub fn theme_with_transparency(
        &self,
        transparency: bool,
    ) -> Result<ResolvedTheme, DesktopError> {
        let preferences = Preferences {
            transparency,
            ..self.preferences()
        };
        preferences
            .resolve(themes::ALL, NOON)
            .map_err(DesktopError::Theme)
    }

    /// Mostra nelle Impostazioni il costo misurato su questo computer.
    pub fn set_transparency_cost(&mut self, cost: TransparencyCost) -> Result<(), DesktopError> {
        self.transparency_cost = Some(cost);
        self.set_transparency(self.transparency_mode)
    }

    pub fn set_transparency(&mut self, mode: TransparencyMode) -> Result<(), DesktopError> {
        self.transparency_mode = mode;
        let mut preferences = self.preferences();
        preferences.transparency = mode.is_on(self.transparency_cost);
        self.set_preferences(preferences)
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
            Action::SetValue(TEXT_SIZE, value) => {
                // Passi del 5%, per evitare dimensioni intermedie illeggibili.
                let percent = 100 + (value * 20.0).round() as u16 * 5;
                if let Some(scale) = TextScale::from_percent(percent) {
                    preferences.text_scale = scale;
                }
            }
            Action::Edit(SEARCH, command) => {
                self.search.apply(command);
                self.clear_selection();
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
            Action::Dismiss(CONTEXT) => self.context = None,
            Action::Dismiss(PREVIEW) | Action::Activate(CLOSE_PREVIEW) => self.preview = None,
            Action::Dismiss(EDITOR) | Action::Activate(EDIT_CANCEL) => self.editor = None,
            Action::Activate(EDIT_DONE) => {
                if let Some(editor) = self.editor.take() {
                    self.arrangement = editor.arrangement;
                }
            }
            Action::Activate(ARRANGE) => self.edit(Subject::Other),
            Action::Activate(SINGLE_CLICK) => self.toggle_single_click()?,
            Action::Activate(SIMPLE_ONLY) => {
                self.assistance.simple_only = !self.assistance.simple_only;
                self.update_rules()?;
            }
            Action::SetValue(HOLD_TIME, value) => {
                self.assistance.time_percent = 100 + (value * 8.0).round() as u16 * 25;
                self.update_rules()?;
            }
            Action::SetValue(EDIT_WIDTH | EDIT_OPACITY | EDIT_RADIUS, value) => {
                self.adjust(action, value);
            }
            Action::Activate(id) => {
                let mode = (0..)
                    .zip(TransparencyMode::ALL)
                    .find_map(|(index, mode)| (id == TRANSPARENCY.item(index)).then_some(mode));
                if let Some(mode) = mode {
                    self.transparency_mode = mode;
                    preferences.transparency = mode.is_on(self.transparency_cost);
                } else if let Some(theme) = (0..)
                    .zip(themes::ALL)
                    .find_map(|(index, theme)| (id == THEME.item(index)).then_some(theme.id))
                {
                    preferences = select_theme(preferences, theme);
                } else if let Some(index) =
                    (0..self.folder.entries.len() as u32).find(|index| id == ENTRY.item(*index))
                {
                    // Da tastiera non c'è un doppio clic: Invio apre.
                    self.perform(Operation::Open, Subject::Entry(index))?;
                } else if !self.choose(id)? {
                    self.activate_window(id);
                }
            }
            _ => {}
        }
        self.set_preferences(preferences)
    }

    fn adjust(&mut self, action: Action, value: f32) {
        let theme = self.theme().theme;
        let Some(editor) = &mut self.editor else {
            return;
        };
        let current = editor.current_mut();
        let minimum = current.color.unwrap_or_default().minimum_opacity(&theme);
        match action {
            Action::SetValue(EDIT_WIDTH, _) => {
                current.growth = Some(1.0 + value * (MAX_GROWTH - 1.0));
            }
            Action::SetValue(EDIT_OPACITY, _) => {
                current.opacity = Some(minimum + value * (1.0 - minimum));
            }
            _ => current.radius = Some((value * MAX_RADIUS).round()),
        }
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

    fn open_folder(&mut self, path: PathBuf) -> Result<(), DesktopError> {
        self.folder = Folder::read(path).map_err(DesktopError::Folder)?;
        self.clear_selection();
        self.search = TextEdit::default();
        Ok(())
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.selecting = false;
    }

    pub fn selected(&self) -> impl Iterator<Item = u32> {
        self.selected.iter().copied()
    }

    pub fn is_selecting(&self) -> bool {
        self.selecting
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    pub fn profiles(&self) -> &ProfileLibrary {
        &self.profiles
    }

    pub fn arrangement(&self) -> &Arrangement {
        self.editor
            .as_ref()
            .map_or(&self.arrangement, |editor| &editor.arrangement)
    }

    pub fn editor_mut(&mut self) -> Option<&mut Editor> {
        self.editor.as_mut()
    }

    pub fn editor(&self) -> Option<&Editor> {
        self.editor.as_ref()
    }

    pub fn context_operations(&self) -> &[Operation] {
        self.context
            .as_ref()
            .map_or(&[], |context| context.operations.as_slice())
    }

    pub fn notify(&mut self, message: impl Into<String>) {
        self.message = Some(message.into());
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Annota che cosa è stato riconosciuto e l'operazione che ne segue.
    pub fn recognized(&mut self, gesture: Gesture, operation: Option<Operation>) {
        let result = operation.map_or("nessuna azione", Operation::label);
        self.recognized = format!("{}: {result}", gesture.label());
    }

    /// Il prototipo sa eseguire l'operazione su questo elemento.
    pub fn supports(&self, operation: Operation, subject: Subject) -> bool {
        let entry = matches!(subject, Subject::Entry(_));
        match operation {
            Operation::Select => entry || subject == Subject::Desktop,
            Operation::Open | Operation::Preview | Operation::SelectMany => entry,
            Operation::ContextMenu => subject != Subject::Other,
            Operation::EditMode => matches!(subject, Subject::Component(_) | Subject::Desktop),
            Operation::CloseWindow => self.settings_open || self.files_open,
            Operation::Launcher | Operation::QuickControls | Operation::Search => true,
            _ => false,
        }
    }

    pub fn perform(&mut self, operation: Operation, subject: Subject) -> Result<(), DesktopError> {
        self.message = None;
        match (operation, subject) {
            (Operation::Select, Subject::Entry(index)) => {
                if self.selecting {
                    if !self.selected.remove(&index) {
                        self.selected.insert(index);
                    }
                } else {
                    self.selected = BTreeSet::from([index]);
                }
            }
            (Operation::Select, _) => self.clear_selection(),
            (Operation::SelectMany, Subject::Entry(index)) => {
                self.selecting = true;
                self.selected.insert(index);
            }
            (Operation::Open, Subject::Entry(index)) => return self.open_entry(index),
            (Operation::Preview, Subject::Entry(index)) => self.preview = self.inspect(index),
            (Operation::EditMode, _) => self.edit(subject),
            (Operation::Launcher, _) => self.menu_open = true,
            (Operation::QuickControls, _) => self.quick_open = !self.quick_open,
            // Le Impostazioni, se aperte, sono la finestra attiva.
            (Operation::CloseWindow, _) if self.settings_open => self.settings_open = false,
            (Operation::CloseWindow, _) if self.files_open => self.files_open = false,
            (Operation::Open | Operation::Preview | Operation::SelectMany, _) => {
                self.message = Some("Nessun elemento selezionato".into());
            }
            // Il focus appartiene al toolkit: lo sposta la sessione.
            (Operation::Search, _) => {}
            _ => {
                self.message = Some(format!("{}: assente nel prototipo", operation.label()));
            }
        }
        Ok(())
    }

    fn open_entry(&mut self, index: u32) -> Result<(), DesktopError> {
        let Some(entry) = self.folder.entries.get(index as usize) else {
            return Ok(());
        };
        match &self.folder.path {
            Some(path) if entry.folder => {
                let path = path.join(&entry.name);
                self.open_folder(path)
            }
            _ => {
                self.message = Some("Nessuna applicazione per aprirlo".into());
                Ok(())
            }
        }
    }

    pub fn show_context_menu(&mut self, position: Point, subject: Subject) {
        let operations: &[Operation] = match subject {
            Subject::Entry(_) => &[Operation::Open, Operation::Preview, Operation::SelectMany],
            Subject::Component(_) => &[Operation::EditMode],
            _ => &[
                Operation::Launcher,
                Operation::QuickControls,
                Operation::EditMode,
            ],
        };
        if let Subject::Entry(index) = subject
            && !self.selected.contains(&index)
        {
            self.selected = BTreeSet::from([index]);
        }
        self.context = Some(ContextMenu {
            position,
            subject,
            operations: operations.to_vec(),
        });
    }

    fn edit(&mut self, subject: Subject) {
        let components = self.components();
        let first = match subject {
            Subject::Component(id) => Some(id),
            _ => components.first().map(|(id, _)| *id),
        };
        if let Some(selected) = first {
            self.context = None;
            self.preview = None;
            self.menu_open = false;
            self.editor = Some(Editor::new(self.arrangement, selected));
        }
    }

    /// Parti della Desktop Shell presenti e modificabili, con il loro nome.
    pub fn components(&self) -> Vec<(WidgetId, &'static str)> {
        let dock = self.theme().dock;
        [
            (
                DOCK,
                "Dock",
                matches!(dock, DockPlacement::Bottom | DockPlacement::Both),
            ),
            (
                SIDE_DOCK,
                "Dock laterale",
                matches!(dock, DockPlacement::Side | DockPlacement::Both),
            ),
            (QUICK, "Controlli rapidi", self.quick_open),
        ]
        .into_iter()
        .filter(|(_, _, present)| *present)
        .map(|(id, name, _)| (id, name))
        .collect()
    }

    /// Scelta in un menu, nella pagina delle interazioni o durante la modifica.
    fn choose(&mut self, id: WidgetId) -> Result<bool, DesktopError> {
        if let Some(context) = &self.context {
            let chosen = (0..)
                .zip(&context.operations)
                .find_map(|(index, operation)| (id == CHOICE.item(index)).then_some(*operation));
            if let Some(operation) = chosen {
                let subject = context.subject;
                self.context = None;
                self.perform(operation, subject)?;
                return Ok(true);
            }
        }
        for (page, open) in [(0, false), (1, true)] {
            if id == PAGE.item(page) {
                self.interaction_page = open;
                return Ok(true);
            }
        }
        let names = self.profile_names();
        if let Some((_, name)) = (0..)
            .zip(&names)
            .find(|(index, _)| id == PROFILE.item(*index))
        {
            self.profiles.select(name).map_err(DesktopError::Profile)?;
            self.update_rules()?;
            return Ok(true);
        }
        let components = self.components();
        let Some(editor) = &mut self.editor else {
            return Ok(false);
        };
        if let Some((component, _)) = (0..)
            .zip(components)
            .find_map(|(index, component)| (id == GRIP.item(index)).then_some(component))
        {
            editor.selected = component;
        } else if let Some((_, color)) = (0..)
            .zip(COLORS)
            .find_map(|(index, color)| (id == EDIT_COLOR.item(index)).then_some(color))
        {
            editor.current_mut().color = color;
        } else if id == EDIT_RESET {
            *editor.current_mut() = Default::default();
        } else if id == EDIT_VISIBLE {
            let current = editor.current_mut();
            current.hidden = !current.hidden;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn profile_names(&self) -> Vec<String> {
        Preset::ALL
            .iter()
            .map(|preset| preset.name().to_owned())
            .chain(
                self.profiles
                    .custom()
                    .iter()
                    .map(|profile| profile.name.clone()),
            )
            .collect()
    }

    fn opens_with_one_click(&self) -> bool {
        let click = Gesture::click(Button::Left, 1);
        self.profiles.active().find(&Scope::EVERYWHERE, click) == Some(Operation::Open)
    }

    /// I profili del sistema non cambiano: la prima modifica ne crea una copia.
    fn toggle_single_click(&mut self) -> Result<(), DesktopError> {
        let mut profile = self.profiles.active().clone();
        let (single, double) = (
            Gesture::click(Button::Left, 1),
            Gesture::click(Button::Left, 2),
        );
        if self.opens_with_one_click() {
            profile.assign(Scope::EVERYWHERE, single, Some(Operation::Select));
            profile.assign(Scope::EVERYWHERE, double, Some(Operation::Open));
        } else {
            profile.assign(Scope::EVERYWHERE, single, Some(Operation::Open));
            profile.assign(Scope::EVERYWHERE, double, None);
        }
        let is_preset = Preset::ALL
            .iter()
            .any(|preset| preset.name() == profile.name);
        if is_preset {
            let used = self.profile_names();
            let free = |name: &String| !used.contains(name);
            profile.name = (1..)
                .map(|number| match number {
                    1 => "Personalizzato".to_owned(),
                    _ => format!("Personalizzato {number}"),
                })
                .find(free)
                .unwrap_or_default();
            let name = profile.name.clone();
            self.profiles.add(profile).map_err(DesktopError::Profile)?;
            self.profiles.select(&name).map_err(DesktopError::Profile)?;
        } else {
            self.profiles
                .update(profile)
                .map_err(DesktopError::Profile)?;
        }
        self.update_rules()
    }

    fn update_rules(&mut self) -> Result<(), DesktopError> {
        self.rules = Rules::new(self.profiles.active().clone(), self.assistance)
            .map_err(DesktopError::Interaction)?;
        Ok(())
    }

    /// Dati reali del file. Il contenuto si mostra solo se è testo.
    fn inspect(&self, index: u32) -> Option<Preview> {
        let entry = self.folder.entries.get(index as usize)?.clone();
        let mut lines = Vec::new();
        match &self.folder.path {
            None => lines.push("Elenco di prova: nessun file da leggere".into()),
            Some(path) => {
                let path = path.join(&entry.name);
                match describe(&path, entry.folder) {
                    Ok(found) => lines = found,
                    Err(error) => lines.push(format!("Non leggibile: {error}")),
                }
            }
        }
        Some(Preview { entry, lines })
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
            // Con il testo ingrandito la finestra serve intera, quindi parte dall'alto.
            let y = if theme.text_scale.factor() > 1.05 {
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
                self.message
                    .as_deref()
                    .unwrap_or("Prototipo su Linux: nessun servizio NOVA"),
                TextRole::Caption,
            )])
            .padding(6.0)
            .surface(Surface::Panel),
        ));
        for layer in &mut layers {
            self.arrangement()
                .apply(layer, width, height, self.bar_height());
        }
        if self.editor.is_none() {
            layers.retain(|layer| !self.arrangement.is_hidden(layer.id));
        }
        if self.menu_open {
            layers.push(self.menu());
        }
        if let Some(context) = &self.context {
            layers.push(self.context_menu(context, width, height));
        }
        if let Some(preview) = &self.preview {
            layers.push(self.preview_layer(preview, width));
        }
        if let Some(editor) = &self.editor {
            self.edit_layers(editor, width, height, &mut layers);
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
                            self.selected.contains(index),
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
        let summary = if self.selecting {
            format!("{} selezionati, Esc per finire", self.selected.len())
        } else {
            summary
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
        let page =
            |index, icon, label, selected| Node::nav_item(PAGE.item(index), icon, label, selected);
        let pages = [
            page(0, "palette", "Aspetto", !self.interaction_page),
            page(1, "pointer", "Interazione e gesti", self.interaction_page),
        ];
        // Con il testo grande due voci affiancate verrebbero accorciate.
        let pages = if self.theme().text_scale.factor() > 1.3 {
            Node::column(pages)
        } else {
            Node::row(pages)
        };
        let content = if self.interaction_page {
            self.interaction_settings()
        } else {
            self.appearance_settings()
        };
        let content = Node::column([pages.gap(base::SPACE_1), content])
            .gap(6.0)
            .padding(base::SPACE_3);
        let root = Node::column([
            self.title_bar("settings", "RustySettings", CLOSE.item(1)),
            content,
        ])
        .surface(Surface::Window);
        Layer::new(SETTINGS, "RustySettings", area, root)
    }

    fn appearance_settings(&self) -> Node {
        let preferences = self.preferences();
        let current = self.theme().theme.id;
        let choices: Vec<Node> = (0..)
            .zip(themes::ALL)
            .map(|(index, theme)| {
                choice(
                    THEME.item(index),
                    "palette",
                    theme.name,
                    theme.id == current,
                )
            })
            .collect();
        let factor = preferences.text_scale.factor();
        let modes: Vec<Node> = (0..)
            .zip(TransparencyMode::ALL)
            .map(|(index, mode)| {
                let selected = mode == self.transparency_mode;
                let item = choice(TRANSPARENCY.item(index), "display", mode.label(), selected);
                if preferences.increased_contrast {
                    let reason = "Il contrasto elevato usa superfici piene";
                    item.availability(Availability::Unavailable(reason.into()))
                } else {
                    item
                }
            })
            .collect();
        let modes = if factor > 1.3 {
            Node::column(modes)
        } else {
            Node::row(modes)
        };
        Node::column([
            card(choices),
            Node::switch(
                CONTRAST,
                "Contrasto elevato",
                preferences.increased_contrast,
            ),
            Node::text("Trasparenza", TextRole::Body),
            card(vec![modes.gap(2.0)]),
            Node::paragraph(self.transparency_note(), TextRole::Caption).secondary(),
            Node::text("Dimensione del testo", TextRole::Body),
            Node::slider(TEXT_SIZE, "Dimensione del testo", factor - 1.0)
                .value_text(format!("{}%", (factor * 100.0).round())),
        ])
        .gap(6.0)
    }

    fn transparency_note(&self) -> String {
        let Some(cost) = self.transparency_cost else {
            return "Rallenta il movimento delle finestre. La differenza su questo computer \
                    non è ancora stata misurata: fino ad allora Auto la tiene spenta."
                .into();
        };
        // La differenza si calcola sui valori mostrati, altrimenti i conti non tornerebbero.
        let tenths = |time: Duration| (time.as_secs_f64() * 10_000.0).round();
        let number = |tenths: f64| format!("{:.1}", tenths / 10.0).replace('.', ",");
        let (without, with) = (tenths(cost.without), tenths(cost.with));
        let extra = number((with - without).max(0.0));
        let (without, with) = (number(without), number(with));
        let cost = format!(
            "Rallenta il movimento delle finestre: su questo computer {extra} millisecondi \
             in più per immagine, da {without} a {with}."
        );
        if self.transparency_mode != TransparencyMode::Automatic {
            return cost;
        }
        let state = if self.preferences().transparency {
            "accesa"
        } else {
            "spenta"
        };
        let limit = number(tenths(AUTOMATIC_LIMIT));
        format!("{cost} Auto la tiene {state}: il limite è {limit}.")
    }

    fn interaction_settings(&self) -> Node {
        let active = &self.profiles.active().name;
        let profiles: Vec<Node> = (0..)
            .zip(self.profile_names())
            .map(|(index, name)| {
                let selected = name == *active;
                let icon = if (index as usize) < Preset::ALL.len() {
                    "pointer"
                } else {
                    "user"
                };
                choice(PROFILE.item(index), icon, &name, selected)
            })
            .collect();
        let columns = if self.theme().text_scale.factor() > 1.3 {
            1
        } else {
            2
        };
        let profiles = profiles
            .chunks(columns)
            .map(|row| Node::row(row.to_vec()).gap(2.0))
            .collect();
        let percent = self.assistance.time_percent;
        Node::column([
            card(profiles),
            Node::switch(
                SINGLE_CLICK,
                "Apri con un clic",
                self.opens_with_one_click(),
            ),
            Node::switch(
                SIMPLE_ONLY,
                "Solo gesti semplici",
                self.assistance.simple_only,
            ),
            Node::text("Durata delle pressioni", TextRole::Body),
            Node::slider(
                HOLD_TIME,
                "Durata delle pressioni",
                f32::from(percent - 100) / 200.0,
            )
            .value_text(format!("{percent}%")),
            Node::text(format!("Ultima: {}", self.recognized), TextRole::Caption).secondary(),
            Node::button(ARRANGE, "Modifica disposizione", ButtonStyle::Secondary),
        ])
        .gap(6.0)
    }

    fn context_menu(&self, context: &ContextMenu, width: f32, height: f32) -> Layer {
        let factor = self.theme().text_scale.factor();
        let items: Vec<Node> = (0..)
            .zip(&context.operations)
            .map(|(index, operation)| Node::menu_item(CHOICE.item(index), operation.label(), None))
            .collect();
        let row = self.theme().text(base::TYPE_BODY).line_height + 12.0;
        let size = Point {
            x: 220.0 * factor,
            y: items.len() as f32 * row.max(base::SIZE_CONTROL) + 12.0,
        };
        let root = Node::column(items).padding(6.0).surface(Surface::Panel);
        let rect = Rect::new(
            context.position.x.min(width - size.x - base::SPACE_2),
            context.position.y.min(height - size.y - base::SPACE_2),
            size.x,
            0.0,
        );
        Layer::new(CONTEXT, "Menu contestuale", rect, root).modality(Modality::Popup)
    }

    fn preview_layer(&self, preview: &Preview, width: f32) -> Layer {
        let factor = self.theme().text_scale.factor();
        let size = 420.0 * factor.min(1.6);
        let mut content = vec![
            Node::row([
                Node::picture(icon_for(&preview.entry), 48.0),
                Node::paragraph(preview.entry.name.as_str(), TextRole::Heading),
            ])
            .gap(base::SPACE_3),
        ];
        content.extend(
            preview
                .lines
                .iter()
                .map(|line| Node::text(line.as_str(), TextRole::Caption)),
        );
        content.push(Node::button(
            CLOSE_PREVIEW,
            "Chiudi",
            ButtonStyle::Secondary,
        ));
        let root = Node::column(content)
            .gap(base::SPACE_2)
            .padding(base::SPACE_4)
            .surface(Surface::Window);
        let top = self.bar_height() + 4.0 * base::SPACE_6;
        let rect = Rect::new((width - size) / 2.0, top, size, 0.0);
        Layer::new(PREVIEW, "Anteprima", rect, root).modality(Modality::Dialog)
    }

    /// Prese sopra ai componenti e pannello con le proprietà di quello scelto.
    fn edit_layers(&self, editor: &Editor, width: f32, height: f32, layers: &mut Vec<Layer>) {
        let components = self.components();
        for (index, (id, name)) in (0..).zip(&components) {
            let grip = Node::grip(GRIP.item(index), *name, *id == editor.selected);
            let layer = Layer::covering(GRIP_LAYER.item(index), *name, *id, grip);
            layers.push(layer.modality(Modality::Edit));
        }
        let Some((_, name)) = components.iter().find(|(id, _)| *id == editor.selected) else {
            return;
        };
        let Some(component) = layers.iter().find(|layer| layer.id == editor.selected) else {
            return;
        };
        let (theme, current) = (self.theme(), editor.current());
        let limits = Arrangement::width_limits(component.rect.width, current);
        let minimum = current
            .color
            .unwrap_or_default()
            .minimum_opacity(&theme.theme);
        let share = |value: f32, (low, high): (f32, f32)| (value - low) / (high - low);
        let label = |text| Node::text(text, TextRole::Caption);
        let opacity = current.opacity.unwrap_or(minimum).max(minimum);
        let mut opacity_slider = Node::slider(
            EDIT_OPACITY,
            "Opacità",
            if minimum < 1.0 {
                share(opacity, (minimum, 1.0))
            } else {
                1.0
            },
        )
        .value_text(format!("{}%", (opacity * 100.0).round()));
        if minimum >= 1.0 {
            let reason = "La trasparenza è spenta nelle impostazioni";
            opacity_slider = opacity_slider.availability(Availability::Unavailable(reason.into()));
        }
        let default_radius = if editor.selected == DOCK {
            theme.theme.dock_radius
        } else {
            base::RADIUS_XL
        };
        let radius = current.radius.unwrap_or(default_radius).min(MAX_RADIUS);
        let colors: Vec<Node> = (0..)
            .zip(COLORS)
            .map(|(index, (name, color))| {
                choice(
                    EDIT_COLOR.item(index),
                    "palette",
                    name,
                    current.color == color,
                )
            })
            .collect();
        let root = Node::column([
            Node::text(*name, TextRole::Heading),
            label("Larghezza"),
            Node::slider(EDIT_WIDTH, "Larghezza", share(component.rect.width, limits))
                .value_text(format!("{}", component.rect.width.round())),
            label("Opacità"),
            opacity_slider,
            label("Arrotondamento"),
            Node::slider(EDIT_RADIUS, "Arrotondamento", radius / MAX_RADIUS)
                .value_text(format!("{}", radius.round())),
            card(colors),
            Node::switch(EDIT_VISIBLE, "Visibile", !current.hidden).availability(
                if editor.selected == QUICK {
                    Availability::Unavailable("Si apre e si chiude dalla barra".into())
                } else {
                    Availability::Ready
                },
            ),
            Node::row([
                Node::button(EDIT_CANCEL, "Annulla", ButtonStyle::Secondary),
                Node::button(EDIT_RESET, "Ripristina", ButtonStyle::Secondary),
                Node::spacer().height(Length::Content),
                Node::button(EDIT_DONE, "Fine", ButtonStyle::Primary),
            ])
            .gap(base::SPACE_2),
        ])
        .gap(base::SPACE_1)
        .padding(base::SPACE_4)
        .surface(Surface::Window);
        let factor = theme.text_scale.factor();
        let size = 330.0 * factor.min(1.7);
        let target = component.rect;
        // Accanto al componente, dal lato con più spazio.
        let x = if target.center().x < width / 2.0 {
            target.right() + base::SPACE_6
        } else {
            target.x - size - base::SPACE_6
        };
        let tall = 420.0 * factor;
        let y = target
            .y
            .min(height - tall - base::SPACE_4)
            .max(self.bar_height() + base::SPACE_2);
        let rect = Rect::new(x.clamp(0.0, width - size), y, size, 0.0);
        layers
            .push(Layer::new(EDITOR, "Modifica disposizione", rect, root).modality(Modality::Edit));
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
        // Se il dock è più largo le icone restano al centro.
        let items = Node::row(self.dock_items(2)).gap(gap);
        let root = Node::row([Node::spacer(), items, Node::spacer()])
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

/// Voce di un elenco in cui se ne sceglie una sola.
fn choice(id: WidgetId, icon: &'static str, label: &str, selected: bool) -> Node {
    Node::nav_item(id, if selected { "check" } else { icon }, label, selected)
}

fn card(items: Vec<Node>) -> Node {
    Node::column(items)
        .gap(2.0)
        .padding(base::SPACE_1)
        .surface(Surface::Card)
}

/// Dimensione e prime righe di un file, oppure numero di elementi di una cartella.
fn describe(path: &Path, folder: bool) -> io::Result<Vec<String>> {
    const LINES: usize = 8;
    if folder {
        let count = fs::read_dir(path)?.count();
        return Ok(vec![format!("Cartella, {count} elementi")]);
    }
    let size = fs::metadata(path)?.len();
    let mut lines = vec![match size {
        0..1024 => format!("{size} byte"),
        _ => format!("{:.1} KiB", size as f64 / 1024.0).replace('.', ","),
    }];
    let mut start = Vec::new();
    fs::File::open(path)?.take(4096).read_to_end(&mut start)?;
    // Un carattere può essere tagliato a metà alla fine della parte letta.
    let text = match std::str::from_utf8(&start) {
        Ok(text) => text,
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&start[..error.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => {
            lines.push("Contenuto non testuale: anteprima non disponibile".into());
            return Ok(lines);
        }
    };
    lines.extend(text.lines().take(LINES).map(str::to_owned));
    Ok(lines)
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
