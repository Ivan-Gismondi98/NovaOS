//! Aspetto della finestra.

use nova_ui::core::{
    Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextEdit, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};

use crate::disks::{Content, Disk};
use crate::files::{Dialog, Dragged, Files, MAX_TABS, Place, TITLE, Tab, Target, label};
use crate::folder::Preview;
use crate::text;
use crate::transfer::Kind;

const WINDOW: WidgetId = WidgetId::new("finestra");
const DRAG: WidgetId = WidgetId::new("trascinamento");
/// Larghezza di ciò che segue il puntatore, con il testo al 100%.
const DRAGGED: f32 = 220.0;
pub(crate) const TAB: WidgetId = WidgetId::new("scheda");
pub(crate) const NEW_TAB: WidgetId = WidgetId::new("nuova-scheda");
pub(crate) const CLOSE_TAB: WidgetId = WidgetId::new("chiudi-scheda");
pub(crate) const DOCUMENTS: WidgetId = WidgetId::new("documenti");
pub(crate) const TRASH: WidgetId = WidgetId::new("cestino");
pub(crate) const DISK: WidgetId = WidgetId::new("disco");
pub(crate) const BACK: WidgetId = WidgetId::new("indietro");
pub(crate) const FORWARD: WidgetId = WidgetId::new("avanti");
pub(crate) const UP: WidgetId = WidgetId::new("su");
pub(crate) const REFRESH: WidgetId = WidgetId::new("aggiorna");
pub(crate) const SEARCH: WidgetId = WidgetId::new("cerca");
pub(crate) const LIST: WidgetId = WidgetId::new("elenco");
pub(crate) const ITEM: WidgetId = WidgetId::new("elemento");
pub(crate) const PREVIEW: WidgetId = WidgetId::new("dettagli");
pub(crate) const CHOOSE: WidgetId = WidgetId::new("scegli");
pub(crate) const COMMAND: WidgetId = WidgetId::new("comando");
pub(crate) const PREPARE: WidgetId = WidgetId::new("prepara");
pub(crate) const REPAIR: WidgetId = WidgetId::new("controlla-disco");
pub(crate) const STOP: WidgetId = WidgetId::new("interrompi");
pub(crate) const DIALOG: WidgetId = WidgetId::new("domanda");
pub(crate) const NAME: WidgetId = WidgetId::new("nome");
/// Elenco di un riordino.
pub(crate) const PLAN: WidgetId = WidgetId::new("spostamenti");
pub(crate) const CONFIRM: WidgetId = WidgetId::new("conferma");
pub(crate) const CANCEL: WidgetId = WidgetId::new("annulla");

/// Elementi mostrati, al massimo: gli altri si trovano cercando.
pub(crate) const MAX_SHOWN: usize = 1000;
/// Larghezze con il testo al 100%.
const SIDEBAR: f32 = 180.0;
const DETAILS: f32 = 230.0;
const BUTTON: f32 = 110.0;
/// Altezza di una fascia sopra all'elenco, spazio compreso.
const ROW: f32 = 48.0;
/// Sotto a questa larghezza l'elenco non lascia spazio ai dettagli.
const LIST_WIDTH: f32 = 300.0;
/// Altezza dell'elenco di un riordino, almeno e al massimo, e di ogni riga.
const PLAN_HEIGHT: [f32; 2] = [48.0, 200.0];
const PLAN_LINE: f32 = 26.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    NewFolder,
    Copy,
    Cut,
    Paste,
    Rename,
    Delete,
    Restore,
    Destroy,
    Empty,
    Undo,
    Compress,
    Extract,
    Show,
}

impl Command {
    pub(crate) const ALL: [Self; 13] = [
        Self::NewFolder,
        Self::Copy,
        Self::Cut,
        Self::Paste,
        Self::Rename,
        Self::Delete,
        Self::Restore,
        Self::Destroy,
        Self::Empty,
        Self::Undo,
        Self::Compress,
        Self::Extract,
        Self::Show,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::NewFolder => "Crea cartella",
            Self::Copy => "Copia",
            Self::Cut => "Taglia",
            Self::Paste => "Incolla",
            Self::Rename => "Rinomina",
            Self::Delete => "Elimina",
            Self::Restore => "Ripristina",
            Self::Destroy => "Elimina per sempre",
            Self::Empty => "Svuota il Cestino",
            Self::Undo => "Annulla",
            Self::Compress => "Comprimi",
            Self::Extract => "Estrai",
            Self::Show => "Apri",
        }
    }
}

impl Files {
    fn title_of(&self, place: &Place) -> String {
        match place {
            Place::Trash => "Cestino".into(),
            Place::Folder(folder) if *folder == self.root => "Documenti".into(),
            Place::Folder(folder) => {
                let disk = self.found.iter().find(|disk| disk.path == *folder);
                disk.map_or_else(|| text::name(folder), |disk| disk.name.clone())
            }
        }
    }

    /// Percorso dall'inizio del posto, con nomi per l'utente.
    fn path_of(&self, place: &Place) -> String {
        let Place::Folder(folder) = place else {
            return self.title_of(place);
        };
        let disk = self
            .found
            .iter()
            .find(|disk| folder.starts_with(&disk.path));
        let start = disk.map_or(&self.root, |disk| &disk.path);
        let mut path = self.title_of(&Place::Folder(start.clone()));
        for part in folder.strip_prefix(start).into_iter().flatten() {
            path += " / ";
            path += &text::name(part.as_ref());
        }
        path
    }

    pub(crate) fn show(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let scale = theme.text_scale.factor();
        let scaled = |width: f32| width * (0.4 + 0.6 * scale);
        let sidebar = scaled(SIDEBAR);
        let rest = width - sidebar - 2.0 * base::SPACE_4;
        let root = Node::row([
            self.sidebar(sidebar),
            self.content((rest, height), scaled(BUTTON), scaled(DETAILS)),
        ]);
        let area = Rect::new(0.0, 0.0, width, height);
        let mut layers = vec![Layer::new(WINDOW, TITLE, area, root.align(Align::Stretch))];
        if let Some(dialog) = &self.dialog {
            let width = scaled(400.0).min(width - 2.0 * base::SPACE_4);
            layers.push(show_dialog(dialog, width));
        }
        if let Some(dragged) = self.dragged.as_ref().filter(|dragged| !dragged.is_out) {
            layers.push(self.show_dragged(dragged, width, scale));
        }
        layers
    }

    /// Accanto al puntatore, ciò che succede lasciando gli elementi in quel punto.
    fn show_dragged(&self, dragged: &Dragged, width: f32, scale: f32) -> Layer {
        let mut selected = self.selected();
        let what = match (selected.next(), selected.next()) {
            (Some(item), None) => format!("«{}»", item.name),
            _ => text::count(self.tab().selected.len()),
        };
        let effect = match &dragged.target {
            None => "Lascia su una cartella".into(),
            Some(Target::Trash) => "Elimina".into(),
            Some(Target::Folder(kind, folder)) => {
                let doing = match kind {
                    Kind::Copy => "Copia",
                    Kind::Move => "Sposta",
                };
                let place = self.title_of(&Place::Folder(folder.clone()));
                format!("{doing} in «{place}»")
            }
        };
        let root = Node::column([
            Node::paragraph(what, TextRole::Label),
            Node::paragraph(effect, TextRole::Caption),
        ])
        .padding(base::SPACE_2)
        .surface(Surface::Panel);
        let size = DRAGGED * scale;
        // Mai sotto al puntatore: nasconderebbe la cartella.
        let left = dragged.at.x + base::SPACE_3;
        let left = if left + size > width {
            (dragged.at.x - base::SPACE_3 - size).max(0.0)
        } else {
            left
        };
        let area = Rect::new(left, dragged.at.y + base::SPACE_3, size, 0.0);
        Layer::new(DRAG, "Trascinamento", area, root)
    }

    fn sidebar(&self, width: f32) -> Node {
        let place = &self.tab().place;
        let is_home = matches!(place, Place::Folder(folder) if folder.starts_with(&self.root));
        let mut nodes = vec![Node::nav_item(DOCUMENTS, "document", "Documenti", is_home)];
        nodes.extend((0..).zip(&self.found).map(|(index, disk)| {
            let is_open = matches!(place, Place::Folder(folder) if folder.starts_with(&disk.path));
            Node::nav_item(DISK.item(index), "drive", disk.name.as_str(), is_open)
        }));
        if self.can_repair {
            nodes.push(Node::nav_item(
                REPAIR,
                "shield-check",
                "Controlla un disco…",
                false,
            ));
        }
        nodes.push(Node::nav_item(
            TRASH,
            "trash",
            "Cestino",
            *place == Place::Trash,
        ));
        nodes.push(Node::spacer());
        Node::column(nodes)
            .padding(base::SPACE_3)
            .gap(base::SPACE_1)
            .width(Length::Fixed(width))
            .surface(Surface::Sidebar)
    }

    fn content(&self, (width, height): (f32, f32), button: f32, details: f32) -> Node {
        let tab = self.tab();
        let mut nodes = Vec::new();
        nodes.push(self.show_tabs());
        let move_button = |id, icon, name, is_possible: bool| {
            Node::icon_button(id, icon, name).disabled(!is_possible)
        };
        nodes.push(
            Node::row([
                move_button(BACK, "arrow-left", "Indietro", !tab.back.is_empty()),
                move_button(FORWARD, "arrow-right", "Avanti", !tab.forward.is_empty()),
                move_button(
                    UP,
                    "arrow-up",
                    "Cartella superiore",
                    self.parent().is_some(),
                ),
                move_button(REFRESH, "refresh", "Aggiorna", true),
                Node::field(SEARCH, "Cerca qui", "Cerca qui", &tab.search).leading_icon("search"),
            ])
            .gap(base::SPACE_1)
            .align(Align::Center)
            .width(Length::Fill),
        );
        nodes.push(Node::text(self.path_of(&tab.place), TextRole::Heading));
        if let Some(disk) = self.unknown_disk() {
            nodes.extend(show_unknown(disk));
            if let Some(message) = &self.message {
                nodes.push(Node::paragraph(message.as_str(), TextRole::Body));
            }
            return Node::column(nodes)
                .padding(base::SPACE_4)
                .gap(base::SPACE_2)
                .width(Length::Fill);
        }
        // Senza i dettagli, ciò che si può fare da lì passa tra le altre azioni.
        let shows_details = width - details >= LIST_WIDTH;
        nodes.extend(self.show_commands(width, button, shows_details));
        nodes.push(self.show_state(button * 1.9));
        // Con il testo grande in una finestra piccola l'elenco non avrebbe più posto: allora scorre tutto insieme.
        let above = nodes.len() as f32 * ROW * button / BUTTON;
        if height - above < ROW * 3.0 {
            nodes.push(self.show_rows());
            let column = Node::column(nodes).gap(base::SPACE_2).width(Length::Fill);
            let all = Node::scroll(LIST, self.title_of(&tab.place), tab.scroll, column);
            return Node::column([all])
                .padding(base::SPACE_4)
                .width(Length::Fill);
        }
        let list = Node::scroll(
            LIST,
            self.title_of(&tab.place),
            tab.scroll,
            self.show_rows(),
        );
        let list = Node::column([list])
            .width(Length::Fill)
            .height(Length::Fill);
        let mut parts = vec![list];
        if shows_details {
            parts.push(self.show_details(details));
        }
        nodes.push(
            Node::row(parts)
                .gap(base::SPACE_3)
                .align(Align::Stretch)
                .width(Length::Fill)
                .height(Length::Fill),
        );
        Node::column(nodes)
            .padding(base::SPACE_4)
            .gap(base::SPACE_2)
            .width(Length::Fill)
    }

    fn show_tabs(&self) -> Node {
        let mut nodes: Vec<_> = (0..)
            .zip(&self.tabs)
            .map(|(index, tab)| {
                let icon = match &tab.place {
                    Place::Trash => "trash",
                    Place::Folder(folder) if folder.starts_with(&self.root) => "document",
                    Place::Folder(_) => "drive",
                };
                let is_current = index as usize == self.current;
                Node::nav_item(TAB.item(index), icon, self.title_of(&tab.place), is_current)
            })
            .collect();
        if self.tabs.len() > 1 {
            nodes.push(Node::icon_button(
                CLOSE_TAB,
                "close",
                "Chiudi questa scheda",
            ));
        }
        let add = Node::button(NEW_TAB, "Nuova scheda", ButtonStyle::Plain);
        nodes.push(add.disabled(self.tabs.len() >= MAX_TABS));
        Node::row(nodes)
            .gap(base::SPACE_1)
            .align(Align::Center)
            .width(Length::Fill)
    }

    fn show_commands(&self, width: f32, button: f32, shows_details: bool) -> Vec<Node> {
        // Nel Cestino le azioni sono poche e con nomi più lunghi.
        let button = match self.tab().place {
            Place::Trash => button * 1.4,
            Place::Folder(_) => button,
        };
        let columns = ((width + base::SPACE_2) / (button + base::SPACE_2)).max(1.0) as usize;
        let mut commands = self.commands();
        if !shows_details {
            commands.extend(self.file_commands());
        }
        let mut buttons = commands.into_iter().map(|(command, is_possible)| {
            let id = COMMAND.item(command as u32);
            Node::button(id, command.title(), ButtonStyle::Secondary)
                .disabled(!is_possible)
                .width(Length::Fill)
        });
        let mut rows = Vec::new();
        loop {
            let mut row: Vec<_> = buttons.by_ref().take(columns).collect();
            if row.is_empty() {
                return rows;
            }
            while row.len() < columns {
                row.push(Node::row([]).width(Length::Fill));
            }
            rows.push(Node::row(row).gap(base::SPACE_2).width(Length::Fill));
        }
    }

    /// Lavoro in corso, esito dell'ultima azione o numero di elementi.
    fn show_state(&self, choose_width: f32) -> Node {
        let tab = self.tab();
        let mut nodes = Vec::new();
        if let Some(job) = &self.job {
            nodes.push(Node::text(job.describe(), TextRole::Body).width(Length::Fill));
            nodes.push(Node::button(STOP, "Interrompi", ButtonStyle::Secondary));
        } else {
            let text = match &self.message {
                Some(message) => message.clone(),
                None => describe(tab),
            };
            if self.has_failed && self.message.is_some() {
                nodes.push(Node::icon("info", 20.0));
            }
            nodes.push(Node::paragraph(text, TextRole::Body).width(Length::Fill));
            let choose = Node::switch(CHOOSE, "Scegli più elementi", self.is_choosing);
            nodes.push(
                choose
                    .disabled(tab.items.is_empty())
                    .width(Length::Fixed(choose_width)),
            );
        }
        Node::row(nodes)
            .gap(base::SPACE_2)
            .align(Align::Center)
            .width(Length::Fill)
    }

    fn show_rows(&self) -> Node {
        let tab = self.tab();
        let items = tab.items.iter().take(MAX_SHOWN);
        let mut rows: Vec<_> = (0..)
            .zip(items)
            .map(|(index, item)| {
                let id = ITEM.item(index);
                let detail = item.line(self.utc_quarters);
                let row = Node::list_item(id, item.icon(), item.name.as_str(), detail)
                    .selected(tab.selected.contains(&item.path));
                match self.thumbnails.get(item) {
                    Some(picture) => row.with_picture(picture.clone()),
                    None => row,
                }
            })
            .collect();
        if tab.items.len() > MAX_SHOWN {
            let rest = text::count(tab.items.len() - MAX_SHOWN);
            let text = format!("Altri {rest}: usa la ricerca per trovarli.");
            rows.push(Node::paragraph(text, TextRole::Body));
        }
        Node::column(rows).width(Length::Fill).gap(base::SPACE_1)
    }

    fn show_details(&self, width: f32) -> Node {
        let mut selected = self.selected();
        let mut nodes = Vec::new();
        // Prima dell'anteprima, che può essere lunga.
        let on_file = self
            .file_commands()
            .into_iter()
            .map(|(command, is_possible)| {
                let id = COMMAND.item(command as u32);
                Node::button(id, command.title(), ButtonStyle::Secondary).disabled(!is_possible)
            });
        match (selected.next(), selected.next()) {
            (Some(item), None) => {
                nodes.push(match &self.tab().preview {
                    Some(Preview::Picture(picture)) => {
                        // Accanto resta il posto per la barra di scorrimento.
                        let side = width - 3.0 * base::SPACE_3;
                        let label = format!("Anteprima di {}", item.name);
                        Node::image(picture.clone(), label, (side, side))
                    }
                    _ => Node::picture(item.icon(), 64.0),
                });
                nodes.push(Node::paragraph(item.name.as_str(), TextRole::Label));
                let line = item.line(self.utc_quarters);
                if !line.is_empty() {
                    nodes.push(Node::paragraph(line, TextRole::Caption));
                }
                if !self.is_writable() && item.trashed.is_none() {
                    nodes.push(Node::paragraph("Sola lettura", TextRole::Caption));
                }
                nodes.extend(on_file);
                match &self.tab().preview {
                    Some(Preview::Text(text)) => {
                        nodes.push(Node::separator());
                        nodes.push(Node::paragraph(text.as_str(), TextRole::Caption));
                    }
                    Some(Preview::Loading(_)) => {
                        nodes.push(Node::paragraph("Preparo l'anteprima…", TextRole::Caption));
                    }
                    Some(Preview::Nothing(reason)) => {
                        nodes.push(Node::paragraph(reason.as_str(), TextRole::Caption));
                    }
                    Some(Preview::Picture(_)) | None => {}
                }
            }
            (Some(_), Some(_)) => {
                let count = text::count(2 + selected.count());
                nodes.push(Node::paragraph(format!("{count} scelti"), TextRole::Label));
                nodes.extend(on_file);
            }
            (None, _) => nodes.push(Node::paragraph(
                "Scegli un elemento per vederne i dettagli.",
                TextRole::Caption,
            )),
        }
        // Un'anteprima lunga scorre da sola, senza portare fuori ciò che la circonda.
        let column = Node::column(nodes).gap(base::SPACE_2).width(Length::Fill);
        let panel = Node::scroll(PREVIEW, "Dettagli", self.tab().preview_scroll, column);
        Node::column([panel])
            .padding(base::SPACE_3)
            .width(Length::Fixed(width))
            .surface(Surface::Card)
    }
}

/// Un disco senza file da mostrare.
fn show_unknown(disk: &Disk) -> Vec<Node> {
    let text = |text: &str| Node::paragraph(text, TextRole::Body).width(Length::Fill);
    if disk.content == Content::Preparing {
        return vec![text(
            "Preparo il disco. Non toglierlo finché non compare «Il disco è pronto».",
        )];
    }
    vec![
        text(
            "NOVA OS non riesce a leggere questo disco. Può essere vuoto o danneggiato, oppure contenere dati \
             cifrati o di un altro sistema.",
        ),
        text(
            "Se è vuoto, o se non ti serve ciò che contiene, puoi prepararlo per conservare i tuoi file.",
        ),
        Node::button(PREPARE, "Prepara il disco…", ButtonStyle::Secondary),
    ]
}

fn describe(tab: &Tab) -> String {
    let count = text::count(tab.items.len());
    let state = match &tab.finder {
        Some(finder) if !finder.is_done() => format!("Ricerca in corso: {count}"),
        Some(finder) if finder.has_gaps => {
            format!("{count}. La ricerca non è completa: prova con un nome più preciso.")
        }
        Some(_) if tab.items.is_empty() => "Nessun elemento con questo nome.".into(),
        None if tab.items.is_empty() && tab.place == Place::Trash => "Il Cestino è vuoto.".into(),
        None if tab.items.is_empty() => "Questa cartella è vuota.".into(),
        _ => count,
    };
    match tab.selected.len() {
        0 => state,
        1 => format!("{state}, 1 scelto"),
        chosen => format!("{state}, {chosen} scelti"),
    }
}

fn show_dialog(dialog: &Dialog, width: f32) -> Layer {
    let ask = |title: &str, name: &TextEdit, problem: &Option<String>, confirm: &'static str| {
        let field = Node::field(NAME, "Nome", "Nome", name).error(problem.clone());
        (title.to_owned(), field, confirm, "Annulla")
    };
    let (title, body, confirm, cancel) = match dialog {
        Dialog::NewFolder(name, problem) => ask("Nuova cartella", name, problem, "Crea"),
        Dialog::Rename(path, name, problem) => {
            let title = format!("Rinomina «{}»", text::name(path));
            ask(&title, name, problem, "Rinomina")
        }
        Dialog::Destroy(items) => {
            let title = match &items[..] {
                [item] => format!("Eliminare «{}» per sempre?", item.name()),
                items => format!("Eliminare {} per sempre?", text::count(items.len())),
            };
            let text = "Non potrai più recuperare ciò che elimini.";
            let text = Node::paragraph(text, TextRole::Body);
            (title, text, "Elimina per sempre", "Annulla")
        }
        Dialog::Erase(paths) => {
            let title = match &paths[..] {
                [path] => format!("Eliminare «{}» per sempre?", text::name(path)),
                paths => format!("Eliminare {} per sempre?", text::count(paths.len())),
            };
            let text =
                "I dischi esterni non hanno un Cestino: non potrai più recuperare ciò che elimini.";
            let text = Node::paragraph(text, TextRole::Body);
            (title, text, "Elimina per sempre", "Annulla")
        }
        Dialog::Prepare(disk, name) => {
            let title = format!("Cancellare tutto su «{}»?", disk.name);
            let text = "Diventerà un disco vuoto, che si usa anche con altri computer (exFAT). Ciò che contiene \
                        adesso non si potrà più recuperare.";
            let problem =
                "Al massimo 11 lettere, cifre, spazi, punti o trattini, 8 in greco e cirillico.";
            let body = Node::column([
                Node::paragraph(text, TextRole::Body),
                Node::field(NAME, "Nome", "Nome, se vuoi", name)
                    .error(label(name).is_none().then(|| problem.into())),
            ])
            .gap(base::SPACE_3)
            .width(Length::Fill);
            (title, body, "Cancella e prepara", "Annulla")
        }
        Dialog::Tidy(plan, last, scroll) => {
            let title = format!("Spostare {} in «{}»?", text::count(plan.len()), plan.place);
            let lines = plan.lines().map(|(from, to)| {
                let line = format!("{from} va in {to}");
                Node::paragraph(line, TextRole::Body)
            });
            let lines = Node::column(lines.collect::<Vec<_>>())
                .gap(base::SPACE_1)
                .width(Length::Fill);
            let height = (PLAN_LINE * plan.len() as f32).clamp(PLAN_HEIGHT[0], PLAN_HEIGHT[1]);
            let list = Node::column([Node::scroll(PLAN, "Spostamenti", *scroll, lines)])
                .width(Length::Fill)
                .height(Length::Fixed(height));
            let mut note =
                String::from("Succede solo ciò che è in questo elenco: nulla si elimina.");
            if plan.has_more {
                note += " Gli altri file restano dove sono: puoi ripetere il riordino.";
            }
            if let Some(last) = last {
                note += &format!(" Ultimo riordino: {last}.");
            }
            let body = Node::column([list, Node::paragraph(note, TextRole::Caption)])
                .gap(base::SPACE_2)
                .width(Length::Fill);
            (title, body, "Sposta", "Annulla")
        }
        Dialog::Leave => {
            let text = "Se interrompi, gli originali restano intatti e la copia incompleta viene eliminata. \
                        Poi potrai chiudere la finestra.";
            let text = Node::paragraph(text, TextRole::Body);
            (
                "Una copia è in corso".into(),
                text,
                "Interrompi",
                "Continua",
            )
        }
    };
    let confirm_style = match dialog {
        // La scelta che non si può annullare non è quella in evidenza.
        Dialog::Destroy(_)
        | Dialog::Erase(_)
        | Dialog::Prepare(..)
        | Dialog::Leave
        | Dialog::Tidy(..) => ButtonStyle::Secondary,
        _ => ButtonStyle::Primary,
    };
    let cancel_style = match confirm_style {
        ButtonStyle::Primary => ButtonStyle::Secondary,
        _ => ButtonStyle::Primary,
    };
    let is_question = confirm_style == ButtonStyle::Secondary;
    let cancel = Node::button(CANCEL, cancel, cancel_style);
    let is_wrong = matches!(dialog, Dialog::Prepare(_, name) if label(name).is_none());
    let confirm = Node::button(CONFIRM, confirm, confirm_style).disabled(is_wrong);
    // La prima riceve il focus: Invio non deve eliminare.
    let buttons = if is_question {
        [cancel, confirm]
    } else {
        [confirm, cancel]
    };
    let mut row = vec![Node::spacer().height(Length::Content)];
    row.extend(buttons);
    let root = Node::column([
        Node::paragraph(title.as_str(), TextRole::Heading),
        body,
        Node::row(row).gap(base::SPACE_2).width(Length::Fill),
    ])
    .padding(base::SPACE_4)
    .gap(base::SPACE_3)
    .surface(Surface::Panel);
    Layer::dialog(DIALOG, title, width, root)
}
