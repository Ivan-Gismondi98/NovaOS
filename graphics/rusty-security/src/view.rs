//! Aspetto della finestra.

use nova_advisor::{About, Advice, Weight};
use nova_ui::core::{Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::Outcome;
use crate::protections::{self, Protection};
use crate::security::{Entry, Filter, Log, Section, Security, TITLE, Viewer};
use crate::text;

const WINDOW: WidgetId = WidgetId::new("finestra");
pub(crate) const SECTION: WidgetId = WidgetId::new("sezione");
pub(crate) const CONTENT: WidgetId = WidgetId::new("contenuto");
pub(crate) const PASSWORD: WidgetId = WidgetId::new("password");
pub(crate) const UNLOCK: WidgetId = WidgetId::new("apri");
/// Mostra nel registro ciò di cui parla un consiglio.
pub(crate) const SHOW: WidgetId = WidgetId::new("mostra");
pub(crate) const FILTER: WidgetId = WidgetId::new("filtro");
pub(crate) const SEARCH: WidgetId = WidgetId::new("cerca");
pub(crate) const REFRESH: WidgetId = WidgetId::new("aggiorna");
pub(crate) const MORE: WidgetId = WidgetId::new("altre");
pub(crate) const ROW: WidgetId = WidgetId::new("riga");

const SEARCH_LABEL: &str = "Cerca nel registro, poi Invio";
/// Larghezza del campo della password, con il testo al 100%.
const FIELD: f32 = 320.0;

impl Security {
    pub(crate) fn show(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let sections = (0..).zip(Section::ALL).map(|(index, (section, name))| {
            Node::radio(SECTION.item(index), name, self.section == section).width(Length::Fill)
        });
        let sections = Node::row(sections.collect::<Vec<_>>())
            .gap(base::SPACE_2)
            .width(Length::Fill);
        let (name, content) = match (self.section, &self.log) {
            (Section::Protections, _) => ("Protezioni", self.show_protections()),
            (Section::Advice, _) => ("Consigli", self.show_advice()),
            (Section::Log, Some(log)) => ("Registro", self.show_log(log)),
            (Section::Log, None) => ("Registro", self.show_unlock(theme)),
        };
        let content = Node::column(content).gap(base::SPACE_3).width(Length::Fill);
        let content = Node::column([Node::scroll(CONTENT, name, self.scroll, content)])
            .width(Length::Fill)
            .height(Length::Fill);
        let root = Node::column([sections, content])
            .gap(base::SPACE_3)
            .padding(base::SPACE_4)
            .align(Align::Stretch);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, TITLE, area, root)]
    }

    fn show_protections(&self) -> Vec<Node> {
        let list = protections::list(&self.facts);
        list.into_iter().map(show_protection).collect()
    }

    fn show_advice(&self) -> Vec<Node> {
        let advice = (0..).zip(&self.advice);
        let mut nodes: Vec<_> = advice.map(|advice| self.show_one(advice)).collect();
        if nodes.is_empty() {
            nodes.push(Node::paragraph("Niente da segnalare.", TextRole::Body));
        }
        let source = match (&self.log, self.viewer) {
            (Some(_), _) => {
                "Vengono dalle protezioni e dagli ultimi sette giorni del registro. Sono regole fisse, senza intelligenza artificiale, e non cambiano nulla da sole."
            }
            (None, Some(Viewer::Other)) => {
                "Vengono dalle protezioni. Accessi e servizi interrotti li può controllare solo un amministratore, con il registro."
            }
            (None, _) => {
                "Vengono dalle protezioni. Apri il registro per controllare anche accessi e servizi interrotti."
            }
        };
        nodes.push(Node::paragraph(source, TextRole::Caption));
        nodes
    }

    fn show_one(&self, (index, advice): (u32, &Advice)) -> Node {
        let reason = match advice.date {
            Some(_) => {
                let date = text::date(advice.date, self.utc_quarters);
                format!("{} L'ultima volta: {date}.", advice.reason)
            }
            None => advice.reason.clone(),
        };
        let mut nodes = vec![
            Node::paragraph(advice.title.as_str(), TextRole::Heading),
            Node::paragraph(advice.text.as_str(), TextRole::Body),
            Node::paragraph(reason, TextRole::Caption),
        ];
        if advice.about == About::Log {
            nodes.push(Node::row([
                Node::button(
                    SHOW.item(index),
                    "Mostra nel registro",
                    ButtonStyle::Secondary,
                ),
                Node::spacer().height(Length::Content),
            ]));
        }
        let icon = match advice.weight {
            Weight::Now => "shield",
            Weight::Useful | Weight::Known => "info",
        };
        Node::row([
            Node::icon(icon, 24.0),
            Node::column(nodes).gap(base::SPACE_2).width(Length::Fill),
        ])
        .gap(base::SPACE_3)
        .padding(base::SPACE_3)
        .width(Length::Fill)
        .surface(Surface::Card)
    }

    fn show_unlock(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let mut nodes = vec![Node::paragraph(
            "Il registro conserva accessi, modifiche agli utenti e altre operazioni importanti per la sicurezza. Resta su questo computer.",
            TextRole::Body,
        )];
        match self.viewer {
            Some(Viewer::Administrator) => {}
            Some(Viewer::Other) => {
                nodes.push(Node::paragraph(
                    "Contiene i nomi di tutti gli utenti: solo un amministratore può leggerlo.",
                    TextRole::Body,
                ));
                return nodes;
            }
            None => {
                nodes.push(Node::paragraph(
                    "Il servizio degli utenti non risponde. Riapri questa finestra.",
                    TextRole::Body,
                ));
                return nodes;
            }
        }
        let label = "La tua password";
        let button = if self.is_waiting {
            "Un momento"
        } else {
            "Apri il registro"
        };
        let field = Node::field(PASSWORD, label, label, &self.password).error(self.error.clone());
        nodes.extend([
            Node::column([Node::text(label, TextRole::Label), field])
                .gap(base::SPACE_1)
                .width(Length::Fixed(FIELD * theme.text_scale.factor())),
            Node::row([
                Node::button(UNLOCK, button, ButtonStyle::Primary).disabled(self.is_busy()),
                Node::spacer().height(Length::Content),
            ]),
            Node::paragraph(
                "Anche questa lettura verrà registrata. Il registro resta aperto finché non chiudi la finestra.",
                TextRole::Caption,
            ),
        ]);
        nodes
    }

    fn show_log(&self, log: &Log) -> Vec<Node> {
        let filters = (0..).zip(Filter::ALL).map(|(index, (filter, name))| {
            Node::radio(FILTER.item(index), name, log.filter == filter).width(Length::Fill)
        });
        let mut nodes = vec![
            Node::row(filters.collect::<Vec<_>>())
                .gap(base::SPACE_2)
                .width(Length::Fill),
            Node::row([
                Node::field(SEARCH, SEARCH_LABEL, SEARCH_LABEL, &log.search)
                    .leading_icon("search")
                    .width(Length::Fill),
                Node::button(REFRESH, "Aggiorna", ButtonStyle::Secondary),
            ])
            .gap(base::SPACE_3)
            .align(Align::Center)
            .width(Length::Fill),
            Node::paragraph(
                "Dalla più recente. Scegli un'operazione per sapere com'è scritta.",
                TextRole::Caption,
            ),
        ];
        let rows = (0..).zip(&log.entries).map(|(index, entry)| {
            let is_selected = log.selected == Some(entry.number);
            let row = Node::list_item(
                ROW.item(index),
                icon(entry),
                text::title(entry),
                text::detail(entry, self.utc_quarters),
            );
            let mut nodes = vec![row.symbol().selected(is_selected)];
            if is_selected {
                nodes.push(show_original(entry));
            }
            Node::column(nodes).width(Length::Fill)
        });
        nodes.push(
            Node::column(rows.collect::<Vec<_>>())
                .gap(base::SPACE_1)
                .width(Length::Fill),
        );
        if !log.is_complete {
            if log.entries.is_empty() {
                let text = "Niente tra le operazioni più recenti. Si può cercare più indietro.";
                nodes.push(Node::paragraph(text, TextRole::Body));
            }
            nodes.push(Node::row([
                Node::button(MORE, "Mostra altre", ButtonStyle::Secondary),
                Node::spacer().height(Length::Content),
            ]));
        } else if log.entries.is_empty() {
            nodes.push(Node::paragraph("Niente da mostrare.", TextRole::Body));
        } else {
            let end = "Non ce ne sono di più vecchie.";
            nodes.push(Node::paragraph(end, TextRole::Caption));
        }
        nodes
    }
}

fn show_protection(protection: Protection) -> Node {
    let icon = if protection.is_active {
        "shield-check"
    } else {
        "shield"
    };
    let title = Node::row([
        Node::text(protection.title, TextRole::Heading),
        Node::spacer().height(Length::Content),
        Node::text(protection.state, TextRole::Label),
    ])
    .align(Align::Center)
    .width(Length::Fill);
    let text = Node::paragraph(protection.text, TextRole::Body);
    Node::row([
        Node::icon(icon, 24.0),
        Node::column([title, text])
            .gap(base::SPACE_1)
            .width(Length::Fill),
    ])
    .gap(base::SPACE_3)
    .padding(base::SPACE_3)
    .width(Length::Fill)
    .surface(Surface::Card)
}

fn icon(entry: &Entry) -> &'static str {
    match (entry.result, text::subject(&entry.action)) {
        (Outcome::Success, text::Subject::People) => "user",
        (Outcome::Success, text::Subject::Computer) => "info",
        _ => "shield",
    }
}

/// Le parole del registro, per chi deve cercarle nel file o nella documentazione.
fn show_original(entry: &Entry) -> Node {
    let text = format!(
        "Numero {}, segnalata da {}: {} {} {}.",
        entry.number,
        entry.origin,
        entry.action,
        entry.subject,
        entry.result.text()
    );
    Node::column([Node::paragraph(text, TextRole::Caption)])
        .padding(base::SPACE_2)
        .width(Length::Fill)
}
