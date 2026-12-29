//! Ricerca: un pannello sopra a qualsiasi finestra che trova applicazioni, impostazioni e comandi.
//!
//! La tastiera resta nel campo: il risultato migliore è già scelto, Invio lo usa e le frecce ne scelgono un altro.

use nova_interaction::Operation;
use nova_settings_index::{Page, has_words};
use nova_ui::core::{Layer, Modality, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::fold;
use nova_ui::theme::{ResolvedTheme, base};

use crate::documents::Document;
use crate::installed::{FILES, SHOT};
use crate::launcher::LIST;
use crate::layers::{BORDER, MENU, with_icon};
use crate::{Command, End, Menu, State, search};

pub(crate) const QUERY: WidgetId = WidgetId::new("testo-cercato");
const RESULT: WidgetId = WidgetId::new("risultato");

const WIDTH: f32 = 640.0;
/// Applicazioni e impostazioni mostrate, al massimo: le altre si trovano scrivendo di più.
const MAX_APPLICATIONS: usize = 6;
const MAX_SETTINGS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Lock,
    Suspend,
    Screenshot,
    Quiet,
    End(End),
}

impl Act {
    const ALL: [Self; 7] = [
        Self::Lock,
        Self::Suspend,
        Self::Screenshot,
        Self::Quiet,
        Self::End(End::LogOut),
        Self::End(End::Restart),
        Self::End(End::ShutDown),
    ];

    /// Altre parole con cui lo si può cercare.
    fn words(self) -> &'static str {
        match self {
            Self::Lock => "blocco password",
            Self::Suspend => "sospensione riposo standby",
            Self::Screenshot => "immagine schermata screenshot foto",
            Self::Quiet => "notifiche avvisi silenzio",
            Self::End(End::LogOut) => "uscita sessione utente logout",
            Self::End(End::Restart) => "riavvio computer",
            Self::End(End::ShutDown) => "spegnimento arresta computer",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Suspend => "moon",
            Self::Screenshot => "image",
            Self::Quiet => "bell",
            Self::End(End::LogOut) => "user",
            Self::End(End::Restart) => "refresh",
            Self::End(End::ShutDown) => "power",
        }
    }
}

/// Un risultato. Le applicazioni hanno il nome: l'elenco di quelle installate può cambiare mentre si cerca.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    Application(String),
    Setting(&'static str, Page),
    Act(Act),
    Document(Document),
    /// Tutti i documenti trovati, in RustyFiles.
    AllDocuments,
}

impl Found {
    fn group(&self) -> &'static str {
        match self {
            Self::Application(_) => "Applicazioni",
            Self::Setting(..) => "Impostazioni",
            Self::Act(_) => "Comandi",
            Self::Document(_) | Self::AllDocuments => "Documenti",
        }
    }
}

impl State {
    /// Ciò che corrisponde al testo cercato, un gruppo dopo l'altro. Il risultato con il nome più vicino al testo è il
    /// primo, con il suo gruppo: Invio usa quello, quindi si deve sempre vedere. I documenti arrivano dopo, perciò stanno
    /// in fondo e non spostano gli altri.
    fn found(&self) -> Vec<Found> {
        let applications = search(&self.installed, self.search.text())
            .into_iter()
            .take(MAX_APPLICATIONS)
            .map(|index| Found::Application(self.installed[index].name.clone()));
        let settings = self
            .found_settings()
            .into_iter()
            .take(MAX_SETTINGS)
            .map(|(name, page)| Found::Setting(name, page));
        let text = fold(self.search.text());
        let words: Vec<&str> = text.split_whitespace().collect();
        let acts = Act::ALL
            .into_iter()
            .filter(|act| {
                let own = fold(&format!("{} {}", self.act_title(*act), act.words()));
                !words.is_empty() && self.offers(*act) && has_words(&own, &words)
            })
            .map(Found::Act);
        let mut found: Vec<Found> = applications.chain(settings).chain(acts).collect();
        let best = (0..found.len()).min_by_key(|index| self.distance(&found[*index], text.trim()));
        if let Some(best) = best {
            let group = found[best].group();
            let best = found.remove(best);
            found.insert(0, best);
            found.sort_by_key(|found| found.group() != group);
        }
        let documents = &self.documents;
        found.extend(documents.first.iter().cloned().map(Found::Document));
        if documents.count > documents.first.len() {
            found.push(Found::AllDocuments);
        }
        found
    }

    /// Quanto il nome è lontano dal testo. L'inizio non basta per ciò che chiude la sessione.
    fn distance(&self, found: &Found, text: &str) -> u8 {
        let title = fold(self.title_of(found));
        if title == text {
            0
        } else if title.starts_with(text) && !matches!(found, Found::Act(Act::End(_))) {
            1
        } else {
            2
        }
    }

    pub(crate) fn has_files(&self) -> bool {
        self.find(FILES).is_some()
    }

    fn offers(&self, act: Act) -> bool {
        match act {
            Act::Lock => self.can_lock,
            Act::Suspend => self.can_suspend,
            Act::Screenshot => self.find(SHOT).is_some(),
            Act::Quiet | Act::End(_) => true,
        }
    }

    fn act_title(&self, act: Act) -> &'static str {
        match act {
            Act::Lock => "Blocca lo schermo",
            Act::Suspend => "Sospendi il computer",
            Act::Screenshot => "Cattura lo schermo",
            Act::Quiet if self.notifications.is_quiet => "Disattiva Non disturbare",
            Act::Quiet => "Attiva Non disturbare",
            Act::End(End::LogOut) => "Esci",
            Act::End(End::Restart) => "Riavvia",
            Act::End(End::ShutDown) => "Spegni",
        }
    }

    fn title_of<'a>(&'a self, found: &'a Found) -> &'a str {
        match found {
            Found::Application(name) => self
                .find(name)
                .map_or(name, |index| &self.installed[index].title),
            Found::Setting(name, _) => name,
            Found::Act(act) => self.act_title(*act),
            Found::Document(document) => document.name(),
            Found::AllDocuments => "Mostra tutti",
        }
    }

    /// Posizione del risultato che Invio usa: quello scelto con le frecce, altrimenti il primo.
    fn chosen_index(&self, found: &[Found]) -> Option<usize> {
        let chosen = self.chosen.as_ref();
        let index = found.iter().position(|found| chosen == Some(found));
        index.or((!found.is_empty()).then_some(0))
    }

    pub(crate) fn chosen_result(&self) -> Option<Found> {
        let mut found = self.found();
        let index = self.chosen_index(&found)?;
        Some(found.swap_remove(index))
    }

    /// Sceglie il risultato seguente o precedente, ricominciando da capo alla fine.
    pub(crate) fn choose_result(&mut self, is_down: bool) -> Option<WidgetId> {
        let mut found = self.found();
        let index = self.chosen_index(&found)?;
        let step = if is_down { 1 } else { found.len() - 1 };
        let next = (index + step) % found.len();
        self.chosen = Some(found.swap_remove(next));
        Some(RESULT.item(next as u32))
    }

    /// Risultato mostrato da un componente.
    pub(crate) fn found_at(&self, id: WidgetId) -> Option<Found> {
        let mut found = (0..).zip(self.found());
        found.find_map(|(index, found)| (id == RESULT.item(index)).then_some(found))
    }

    pub(crate) fn open_found(&mut self, found: Found) {
        match found {
            Found::Application(name) => {
                if let Some(index) = self.find(&name) {
                    self.open_from_launcher(index);
                }
            }
            Found::Setting(_, page) => self.open_setting(page),
            Found::Document(document) => self.open_document(document),
            Found::AllDocuments => self.search_all_documents(),
            Found::Act(Act::End(end)) => self.open_menu(Menu::Confirm(end)),
            Found::Act(act) => {
                self.close_menu();
                match act {
                    Act::Lock => self.commands.push(Command::Lock),
                    Act::Suspend => self.commands.push(Command::Suspend),
                    Act::Screenshot => self.take_screenshot(),
                    Act::Quiet => self.toggle_quiet(),
                    Act::End(_) => {}
                }
            }
        }
    }

    fn row(&self, id: WidgetId, found: &Found) -> Node {
        let title = self.title_of(found);
        match found {
            Found::Application(name) => {
                let Some(index) = self.find(name) else {
                    return Node::row([]);
                };
                let installed = &self.installed[index];
                with_icon(installed, |icon| {
                    Node::list_item(id, icon, title, installed.description.as_str())
                })
            }
            Found::Setting(_, page) => {
                Node::list_item(id, page.icon(), title, page.title()).symbol()
            }
            Found::Act(act) => {
                let detail = match act {
                    Act::Lock => self.shortcut(Operation::LockScreen).unwrap_or_default(),
                    Act::Screenshot => self.shortcut(Operation::Screenshot).unwrap_or_default(),
                    Act::Quiet => "Notifiche".into(),
                    Act::Suspend => "Blocca anche lo schermo".into(),
                    Act::End(_) => "Chiede conferma".into(),
                };
                Node::list_item(id, act.icon(), title, detail).symbol()
            }
            Found::Document(document) => {
                Node::list_item(id, document.icon(), title, document.place())
            }
            Found::AllDocuments => {
                let detail = format!(
                    "{} documenti e cartelle, in RustyFiles",
                    self.documents.count
                );
                Node::list_item(id, "search", title, detail).symbol()
            }
        }
    }
}

/// `height` è quella della superficie. Senza, il pannello è alto quanto il suo contenuto.
pub(crate) fn layer(state: &State, theme: &ResolvedTheme, height: Option<f32>) -> Layer {
    let found = state.found();
    let chosen = state.chosen_index(&found);
    let mut field = Node::field(
        QUERY,
        "Cerca",
        if state.has_files() {
            "Cerca applicazioni, impostazioni, comandi e documenti"
        } else {
            "Cerca applicazioni, impostazioni e comandi"
        },
        &state.search,
    )
    .leading_icon("search");
    let mut rows = Vec::new();
    let mut group = "";
    for (index, result) in found.iter().enumerate() {
        if result.group() != group {
            group = result.group();
            rows.push(Node::text(group, TextRole::Label));
        }
        let is_chosen = chosen == Some(index);
        if is_chosen {
            field = field.hint(format!(
                "Invio per {}, {group}, {} di {}",
                state.title_of(result),
                index + 1,
                found.len()
            ));
        }
        rows.push(
            state
                .row(RESULT.item(index as u32), result)
                .selected(is_chosen),
        );
    }
    let text = state.search.text().trim();
    if found.is_empty() && !text.is_empty() {
        let text = if state.is_finding {
            "Cerco tra i documenti…".into()
        } else {
            format!("Nessun risultato per «{text}».")
        };
        field = field.hint(text.as_str());
        rows.push(Node::paragraph(text, TextRole::Body));
    }
    let mut content = vec![field];
    if !rows.is_empty() {
        let list = Node::column(rows).gap(base::SPACE_1);
        content.push(match height {
            Some(_) => Node::scroll(LIST, "Risultati", state.scroll, list),
            None => list,
        });
    }
    let root = Node::column(content)
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Panel);
    let free = (state.width - 2.0 * base::SPACE_4).max(1.0);
    let width = (WIDTH * theme.text_scale.factor()).min(free);
    let height = height.map_or(0.0, |height| (height - 2.0 * BORDER).max(0.0));
    let area = Rect::new(BORDER, BORDER, width, height);
    Layer::new(MENU, "Cerca", area, root).modality(Modality::Popup)
}
