//! Aspetto della finestra.

use nova_password_archive::Entry;
use nova_ui::core::{Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::chooser::{Chooser, Screen};

pub const TITLE: &str = "Password di RustyVault";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (520, 430);
pub const MINIMUM: (u32, u32) = (380, 320);

const WINDOW: WidgetId = WidgetId::new("finestra");
pub(crate) const LIST: WidgetId = WidgetId::new("elenco");
pub(crate) const PASSWORD: WidgetId = WidgetId::new("password");
pub(crate) const OPEN: WidgetId = WidgetId::new("apri");
pub(crate) const USE: WidgetId = WidgetId::new("usa");
pub(crate) const CANCEL: WidgetId = WidgetId::new("annulla");

const PLAIN: &str = "La connessione con questo sito non è cifrata: chi si trova lungo la rete può leggere la password.";

fn body(text: impl Into<String>) -> Node {
    Node::paragraph(text, TextRole::Body)
}

fn caption(text: impl Into<String>) -> Node {
    Node::paragraph(text, TextRole::Caption).secondary()
}

fn card(nodes: impl Into<Vec<Node>>) -> Node {
    Node::column(nodes)
        .gap(base::SPACE_2)
        .padding(base::SPACE_3)
        .width(Length::Fill)
        .surface(Surface::Card)
}

/// I pulsanti in fondo, a destra.
fn buttons(mut nodes: Vec<Node>) -> Node {
    nodes.insert(0, Node::spacer().height(Length::Content));
    Node::row(nodes).gap(base::SPACE_2).width(Length::Fill)
}

fn cancel(label: &str) -> Node {
    Node::button(CANCEL, label, ButtonStyle::Secondary)
}

/// Con più voci un lettore dello schermo distingue i pulsanti dal nome utente.
fn show_entry(index: usize, entry: &Entry) -> Node {
    let label = if entry.user.is_empty() {
        "Usa la password".into()
    } else {
        format!("Usa «{}»", entry.user.as_str())
    };
    let button = Node::button(USE.item(index as u32), label, ButtonStyle::Primary);
    card([body(entry.title.as_str()), button.width(Length::Fill)])
}

impl Chooser {
    pub(crate) fn draw(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let site = self.origin.to_string();
        let mut nodes = vec![
            Node::paragraph(format!("Password per {site}"), TextRole::Heading),
            caption(format!(
                "{} riceverà solo il nome utente e la password che scegli, non l'archivio.",
                self.owner
            )),
        ];
        if !self.origin.is_secure() {
            nodes.push(card([body(PLAIN)]));
        }
        if let Some(problem) = &self.problem {
            nodes.push(card([body(problem.as_str())]));
        }
        let (number, last) = match &self.screen {
            Screen::Useless(reason) => {
                nodes.push(body(*reason));
                (0, vec![cancel("Chiudi")])
            }
            Screen::Locked => {
                let label = "Password principale";
                let error = self.error.map(Into::into);
                nodes.push(card([
                    Node::text(label, TextRole::Label),
                    Node::field(PASSWORD, label, label, &self.password).error(error),
                ]));
                let is_working = self.is_working();
                let open = if is_working { "Un momento…" } else { "Apri" };
                let open = Node::button(OPEN, open, ButtonStyle::Primary).disabled(is_working);
                (1, vec![cancel("Annulla"), open])
            }
            Screen::Open(entries) if entries.is_empty() => {
                nodes.push(body(format!(
                    "Nessuna voce per questo sito. Aggiungila in RustyVault scrivendo {site} come sito: un indirizzo \
                     che somiglia non basta."
                )));
                (2, vec![cancel("Chiudi")])
            }
            Screen::Open(entries) => {
                let entries = entries.iter().enumerate();
                nodes.extend(entries.map(|(index, entry)| show_entry(index, entry)));
                (3, vec![cancel("Annulla")])
            }
        };
        nodes.push(buttons(last));
        let all = Node::column(nodes).gap(base::SPACE_3).width(Length::Fill);
        let root = Node::column([Node::scroll(LIST, TITLE, self.scroll, all)])
            .padding(base::SPACE_4)
            .align(Align::Stretch);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW.item(number), TITLE, area, root)]
    }
}
