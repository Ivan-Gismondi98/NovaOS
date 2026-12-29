//! Aspetto della finestra.

use nova_ui::core::{Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};
use rusty_files::{count, name};

use crate::chooser::Chooser;

pub const TITLE: &str = "Scegli un file";
pub const SAVE_TITLE: &str = "Salva un file";
pub const FOLDER_TITLE: &str = "Scegli una cartella";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (760, 540);
pub const MINIMUM: (u32, u32) = (480, 380);

const WINDOW: WidgetId = WidgetId::new("finestra");
pub(crate) const SIDEBAR: WidgetId = WidgetId::new("posti");
pub(crate) const DOCUMENTS: WidgetId = WidgetId::new("documenti");
pub(crate) const DISK: WidgetId = WidgetId::new("disco");
pub(crate) const UP: WidgetId = WidgetId::new("su");
pub(crate) const SEARCH: WidgetId = WidgetId::new("cerca");
pub(crate) const LIST: WidgetId = WidgetId::new("elenco");
/// Tutto ciò che sta a destra, quando scorre insieme all'elenco.
pub(crate) const CONTENT: WidgetId = WidgetId::new("contenuto");
pub(crate) const ITEM: WidgetId = WidgetId::new("elemento");
pub(crate) const NAME: WidgetId = WidgetId::new("nome");
pub(crate) const CHOOSE: WidgetId = WidgetId::new("scegli");
pub(crate) const CANCEL: WidgetId = WidgetId::new("annulla");

/// Elementi mostrati, al massimo: gli altri si trovano cercando.
pub(crate) const MAX_SHOWN: usize = 500;
/// Con il testo al 100%.
const SIDEBAR_WIDTH: f32 = 170.0;
/// Ciò che sta sopra e sotto l'elenco, con il testo al 100%.
const AROUND: f32 = 230.0;
/// Campo del nome, con il testo al 100%.
const FIELD: f32 = 44.0;
/// Elenco più basso che si usi bene.
const LOWEST: f32 = 120.0;

impl Chooser {
    pub(crate) fn show_window(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let scale = theme.text_scale.factor();
        let root = Node::row([
            self.show_places(SIDEBAR_WIDTH * (0.4 + 0.6 * scale)),
            self.show_content(height, scale),
        ]);
        let area = Rect::new(0.0, 0.0, width, height);
        let root = root.align(Align::Stretch);
        vec![Layer::new(WINDOW, self.title(), area, root)]
    }

    fn title(&self) -> &'static str {
        match self.draft {
            Some(_) => SAVE_TITLE,
            None if self.wants_folder => FOLDER_TITLE,
            None => TITLE,
        }
    }

    fn show_places(&self, width: f32) -> Node {
        let disk = self.disk();
        let mut nodes = vec![Node::nav_item(
            DOCUMENTS,
            "document",
            "Documenti",
            disk.is_none(),
        )];
        nodes.extend((0..).zip(&self.found).map(|(index, other)| {
            let is_open = disk == Some(other);
            Node::nav_item(DISK.item(index), "drive", other.name.as_str(), is_open)
        }));
        let nodes = Node::column(nodes).gap(base::SPACE_1).width(Length::Fill);
        Node::column([Node::scroll(SIDEBAR, "Posti", self.sidebar_scroll, nodes)])
            .padding(base::SPACE_3)
            .width(Length::Fixed(width))
            .surface(Surface::Sidebar)
    }

    fn show_content(&self, height: f32, scale: f32) -> Node {
        let up = Node::icon_button(UP, "arrow-up", "Cartella superiore");
        let search = Node::field(SEARCH, "Cerca qui", "Cerca qui", &self.search);
        let owner = &self.owner;
        let explanation = match self.draft {
            _ if self.wants_folder => format!(
                "«{owner}» può già usare i tuoi documenti: apri la cartella che deve usare, poi sceglila."
            ),
            _ if self.wants_path => match self.draft {
                Some(_) => format!(
                    "«{owner}» può già usare i tuoi documenti: scegli dove creerà il file e con che nome."
                ),
                None => format!(
                    "«{owner}» può già usare i tuoi documenti: scegli quale file deve aprire."
                ),
            },
            Some(_) => format!(
                "«{owner}» vuole salvare un file. Saprà che nome gli dai, non in quale cartella."
            ),
            None => format!(
                "Il file serve a «{owner}», che ne riceverà una copia: non vedrà gli altri, né la cartella."
            ),
        };
        let above = [
            Node::paragraph(explanation, TextRole::Body).width(Length::Fill),
            Node::row([
                up.disabled(self.parent().is_none()),
                search.leading_icon("search"),
            ])
            .gap(base::SPACE_1)
            .align(Align::Center)
            .width(Length::Fill),
            Node::text(self.path(), TextRole::Heading),
        ];
        let (label, is_ready, around) = match &self.draft {
            Some(draft) => (
                "Salva",
                !draft.name.text().trim().is_empty(),
                AROUND + FIELD,
            ),
            None => ("Scegli", self.wants_folder || self.chosen.is_some(), AROUND),
        };
        let field = self.draft.as_ref().map(|draft| {
            Node::field(NAME, "Nome del file", "Nome del file", &draft.name).width(Length::Fill)
        });
        let below = [
            Node::paragraph(self.state(), TextRole::Caption).width(Length::Fill),
            Node::row([
                Node::spacer().height(Length::Content),
                Node::button(CANCEL, "Annulla", ButtonStyle::Secondary),
                Node::button(CHOOSE, label, ButtonStyle::Primary).disabled(!is_ready),
            ])
            .gap(base::SPACE_2)
            .width(Length::Fill),
        ];
        let below = field.into_iter().chain(below);
        let rows = self.show_items();
        // Con il testo grande in una finestra piccola l'elenco non avrebbe più posto: allora scorre tutto insieme.
        let all = if height - around * scale < LOWEST {
            let nodes: Vec<_> = above.into_iter().chain([rows]).chain(below).collect();
            let column = Node::column(nodes).gap(base::SPACE_2).width(Length::Fill);
            vec![Node::scroll(CONTENT, self.title(), self.scroll, column)]
        } else {
            let list = Node::column([Node::scroll(LIST, self.path(), self.scroll, rows)])
                .width(Length::Fill)
                .height(Length::Fill);
            above.into_iter().chain([list]).chain(below).collect()
        };
        Node::column(all)
            .padding(base::SPACE_4)
            .gap(base::SPACE_2)
            .width(Length::Fill)
    }

    fn show_items(&self) -> Node {
        let items = (0..).zip(self.items.iter().take(MAX_SHOWN));
        let mut rows: Vec<_> = items
            .map(|(index, item)| {
                let detail = item.line(self.utc_quarters);
                Node::list_item(ITEM.item(index), item.icon(), item.name.as_str(), detail)
                    .selected(self.chosen.as_ref() == Some(&item.path))
                    // Chi salva li vede per non ripeterne il nome.
                    .disabled(self.draft.is_some() && !item.is_folder)
            })
            .collect();
        if self.items.len() > MAX_SHOWN {
            let rest = count(self.items.len() - MAX_SHOWN);
            let text = format!("Altri {rest}: usa la ricerca per trovarli.");
            rows.push(Node::paragraph(text, TextRole::Body));
        }
        Node::column(rows).width(Length::Fill).gap(base::SPACE_1)
    }

    /// Percorso dall'inizio del posto, con nomi per l'utente.
    fn path(&self) -> String {
        let (start, title) = match self.disk() {
            Some(disk) => (&disk.path, disk.name.as_str()),
            None => (&self.root, "Documenti"),
        };
        let mut path = String::from(title);
        for part in self.folder.strip_prefix(start).into_iter().flatten() {
            path += " / ";
            path += &name(part.as_ref());
        }
        path
    }

    /// Che cosa non è riuscito, o che cosa si vede.
    fn state(&self) -> String {
        if let Some(problem) = &self.problem {
            return problem.clone();
        }
        let shown = match (&self.finder, self.items.len()) {
            (Some(finder), items) if !finder.is_done() => {
                format!("Ricerca in corso: {}.", count(items))
            }
            (Some(finder), items) if finder.has_gaps => {
                format!(
                    "{}. La ricerca non è completa: prova con un nome più preciso.",
                    count(items)
                )
            }
            (Some(_), 0) => "Nessun elemento con questo nome.".into(),
            _ if self.wants_folder => format!("Sceglierai «{}».", self.path()),
            (None, 0) if self.hidden == 0 => "Questa cartella è vuota.".into(),
            (None, 0) => "Qui non c'è nessun file adatto.".into(),
            (_, items) => format!("{}.", count(items)),
        };
        let endings: Vec<_> = self
            .wanted
            .endings()
            .map(|ending| format!(".{ending}"))
            .collect();
        if endings.is_empty() {
            return shown;
        }
        let endings = endings.join(", ");
        match self.draft {
            Some(_) => format!("{shown} Il nome finirà con {endings}."),
            None => format!("{shown} Si vedono solo i file {endings}."),
        }
    }
}
