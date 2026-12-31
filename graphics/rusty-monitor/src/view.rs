//! Aspetto della finestra.

use std::collections::VecDeque;

use nova_advisor::{About, Advice};
use nova_app_protocol::MemoryLevel;
use nova_ui::core::{Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::size;
use nova_ui::theme::{ResolvedTheme, base};

use crate::chart;
use crate::monitor::{Monitor, Order, TITLE};
use crate::reading::{Owner, Row};

const WINDOW: WidgetId = WidgetId::new("finestra");
pub(crate) const LIST: WidgetId = WidgetId::new("elenco");
pub(crate) const ROW: WidgetId = WidgetId::new("riga");
pub(crate) const ORDER: WidgetId = WidgetId::new("ordine");
/// Passa dall'elenco ai consigli e torna indietro.
pub(crate) const ADVICE: WidgetId = WidgetId::new("consigli");
/// Mostra l'applicazione di cui parla un consiglio.
pub(crate) const SHOW: WidgetId = WidgetId::new("mostra");
pub(crate) const STOP: WidgetId = WidgetId::new("ferma");
const DIALOG: WidgetId = WidgetId::new("domanda");
pub(crate) const CONFIRM: WidgetId = WidgetId::new("conferma");
pub(crate) const CANCEL: WidgetId = WidgetId::new("annulla");

/// Altezza di un grafico, in punti.
const CHART: f32 = 48.0;
/// Ciò che sta sopra e sotto all'elenco, con il testo al 100%.
const FIXED: f32 = 332.0;
/// Elenco più basso che valga la pena di far scorrere da solo.
const SHORTEST_LIST: f32 = 150.0;

/// Icone delle applicazioni del sistema, le sole che ne abbiano una propria.
const ICONS: [(&str, &str); 12] = [
    ("nova-assistant", "assistant"),
    ("nova-browser", "browser"),
    ("impostazioni", "settings"),
    ("rustydisks", "disks"),
    ("rustyfiles", "files"),
    ("rustymonitor", "system-monitor"),
    ("rustyphotos", "photos"),
    ("rustysecurity", "security"),
    ("rustyshot", "screenshot"),
    ("rustystore", "store"),
    ("rustyterminal", "terminal"),
    ("rustyvault", "vault"),
];

fn icon(row: &Row) -> &'static str {
    match row.owner {
        Owner::System | Owner::Desktop => "computer",
        Owner::Application(_) => {
            let known = ICONS.iter().find(|(name, _)| *name == row.name);
            known.map_or("application", |(_, icon)| icon)
        }
    }
}

/// Per esempio «3,4%».
fn percent(share: Option<f32>) -> String {
    let Some(share) = share else {
        return "…".into();
    };
    let tenths = (share * 1000.0).round() as u32;
    format!("{},{}%", tenths / 10, tenths % 10)
}

impl Monitor {
    pub(crate) fn show(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let inside = width - 2.0 * base::SPACE_4;
        let above = [
            self.show_charts(theme, inside),
            self.show_level(),
            self.show_order(),
        ];
        let below = self.show_state();
        let is_short = height - FIXED * theme.text_scale.factor() < SHORTEST_LIST;
        let root = if is_short {
            // Non resterebbe posto per l'elenco: scorre tutto insieme.
            let mut nodes = Vec::from(above);
            nodes.extend([self.show_content(), below]);
            let all = Node::column(nodes).gap(base::SPACE_3).width(Length::Fill);
            Node::column([Node::scroll(LIST, TITLE, self.scroll, all)])
        } else {
            let name = if self.is_advising {
                "Consigli"
            } else {
                "Applicazioni aperte"
            };
            let list = Node::scroll(LIST, name, self.scroll, self.show_content());
            let list = Node::column([list])
                .width(Length::Fill)
                .height(Length::Fill);
            let mut nodes = Vec::from(above);
            nodes.extend([list, below]);
            Node::column(nodes).gap(base::SPACE_3)
        };
        let area = Rect::new(0.0, 0.0, width, height);
        let root = root.padding(base::SPACE_4).align(Align::Stretch);
        let mut layers = vec![Layer::new(WINDOW, TITLE, area, root)];
        if let Some((_, title)) = &self.question {
            let width = (400.0 * theme.text_scale.factor()).min(inside);
            layers.push(ask_to_stop(title, width));
        }
        layers
    }

    fn show_charts(&self, theme: &ResolvedTheme, width: f32) -> Node {
        let count = self.summary.processors;
        let processors = match count {
            1 => "1 processore".into(),
            count => format!("{count} processori insieme"),
        };
        let memory = match self.summary.memory {
            Some((used, total)) => format!("{} di {}", size(used), size(total)),
            None => "Il sistema non risponde".into(),
        };
        let width = (width - base::SPACE_3) / 2.0;
        let chart = |name, now: Option<f32>, values, detail| {
            show_chart(theme, width, (name, now, values, detail))
        };
        let used = self.memory.back().copied();
        Node::row([
            chart(
                "Processore",
                self.summary.processor,
                &self.processor,
                processors,
            ),
            chart("Memoria", used, &self.memory, memory),
        ])
        .gap(base::SPACE_3)
        .width(Length::Fill)
    }

    /// Il grafico riguarda tutto il computer: qui conta ciò che resta alle applicazioni.
    fn show_level(&self) -> Node {
        let text = match self.summary.level {
            None => "Memoria per le applicazioni: il sistema non risponde.",
            Some(MemoryLevel::Normal) => "Memoria per le applicazioni: normale.",
            Some(MemoryLevel::Scarce) => {
                "Memoria per le applicazioni: scarsa. Quelle nascoste liberano ciò che possono."
            }
            Some(MemoryLevel::AlmostFull) => {
                "Memoria per le applicazioni: quasi piena. Salva e chiudi ciò che non ti serve."
            }
        };
        let button = match (self.is_advising, self.advice.len()) {
            (true, _) => "Torna all'elenco".into(),
            (false, 0) => "Consigli".into(),
            (false, count) => format!("Consigli: {count}"),
        };
        Node::row([
            Node::paragraph(text, TextRole::Body).width(Length::Fill),
            Node::button(ADVICE, button, ButtonStyle::Secondary),
        ])
        .gap(base::SPACE_3)
        .align(Align::Center)
        .width(Length::Fill)
    }

    fn show_content(&self) -> Node {
        if self.is_advising {
            self.show_advice()
        } else {
            self.show_rows()
        }
    }

    fn show_advice(&self) -> Node {
        let mut nodes: Vec<_> = (0..).zip(&self.advice).map(show_one).collect();
        if nodes.is_empty() {
            nodes.push(Node::paragraph("Niente da segnalare.", TextRole::Body));
        }
        nodes.push(Node::paragraph(
            "Vengono dalle misure degli ultimi due minuti, con questa finestra aperta. Sono regole fisse, senza intelligenza artificiale, e non cambiano nulla da sole.",
            TextRole::Caption,
        ));
        Node::column(nodes).gap(base::SPACE_3).width(Length::Fill)
    }

    fn show_order(&self) -> Node {
        let mut nodes = vec![Node::text("Ordina per", TextRole::Body)];
        nodes.extend((0..).zip(Order::ALL).map(|(index, (order, name))| {
            Node::radio(ORDER.item(index), name, self.order == order).width(Length::Fill)
        }));
        Node::row(nodes)
            .gap(base::SPACE_2)
            .align(Align::Center)
            .width(Length::Fill)
    }

    fn show_rows(&self) -> Node {
        let rows = (0..).zip(&self.summary.rows).map(|(index, row)| {
            let detail = format!(
                "Processore {}, memoria {}",
                percent(row.processor),
                size(row.memory)
            );
            Node::list_item(ROW.item(index), icon(row), row.title.as_str(), detail)
                .selected(self.selected == Some(row.owner))
        });
        let rows: Vec<_> = rows.collect();
        Node::column(rows).gap(base::SPACE_1).width(Length::Fill)
    }

    /// Esito dell'ultima azione, oppure che cos'è ciò che si è scelto.
    fn show_state(&self) -> Node {
        let text = match (&self.message, self.selected) {
            (Some(message), _) => message.as_str(),
            (None, None) => "Scegli un'applicazione che non risponde per fermarla.",
            (None, Some(Owner::System)) => {
                "Servizi, driver e kernel: tutto ciò che non è un'applicazione."
            }
            (None, Some(Owner::Desktop)) => "Barra, dock, menu e notifiche.",
            (None, Some(Owner::Application(_))) if self.stoppable().is_none() => {
                "È questa finestra."
            }
            (None, Some(Owner::Application(_))) => {
                "Prima prova a chiuderla dalla sua finestra: così può salvare."
            }
        };
        let stop = Node::button(STOP, "Ferma…", ButtonStyle::Secondary);
        Node::row([
            Node::paragraph(text, TextRole::Body).width(Length::Fill),
            stop.disabled(self.stoppable().is_none()),
        ])
        .gap(base::SPACE_3)
        .align(Align::Center)
        .width(Length::Fill)
    }
}

fn show_one((index, advice): (u32, &Advice)) -> Node {
    let mut nodes = vec![
        Node::paragraph(advice.title.as_str(), TextRole::Heading),
        Node::paragraph(advice.text.as_str(), TextRole::Body),
        Node::paragraph(advice.reason.as_str(), TextRole::Caption),
    ];
    if let About::Application(_) = advice.about {
        nodes.push(Node::row([
            Node::button(
                SHOW.item(index),
                "Mostra l'applicazione",
                ButtonStyle::Secondary,
            ),
            Node::spacer().height(Length::Content),
        ]));
    }
    Node::column(nodes)
        .padding(base::SPACE_3)
        .gap(base::SPACE_2)
        .width(Length::Fill)
        .surface(Surface::Card)
}

fn show_chart(
    theme: &ResolvedTheme,
    width: f32,
    (name, now, values, detail): (&'static str, Option<f32>, &VecDeque<f32>, String),
) -> Node {
    let now = now.map_or("…".into(), |share| format!("{:.0}%", share * 100.0));
    let mut nodes = vec![
        Node::row([
            Node::text(name, TextRole::Label),
            Node::spacer().height(Length::Content),
            Node::text(now.as_str(), TextRole::Heading),
        ])
        .align(Align::Center)
        .width(Length::Fill),
    ];
    let inside = width - 2.0 * base::SPACE_3;
    let colors = &theme.theme.colors;
    // Il doppio dei punti, per gli schermi ad alta densità.
    let pixels = ((inside * 2.0) as u16, (CHART * 2.0) as u16);
    let track = colors.control_border;
    if let Some(chart) = chart::draw(values.iter().copied(), pixels, colors.accent, track) {
        let label = format!("{name} negli ultimi due minuti: ora {now}");
        nodes.push(Node::image(chart, label, (inside, CHART)));
    }
    nodes.push(Node::paragraph(detail, TextRole::Caption));
    Node::column(nodes)
        .padding(base::SPACE_3)
        .gap(base::SPACE_2)
        .width(Length::Fill)
        .surface(Surface::Card)
}

fn ask_to_stop(title: &str, width: f32) -> Layer {
    let title = format!("Fermare «{title}»?");
    let text = "Si chiude subito: ciò che non hai salvato va perso.";
    let root = Node::column([
        Node::paragraph(title.as_str(), TextRole::Heading),
        Node::paragraph(text, TextRole::Body),
        Node::row([
            Node::spacer().height(Length::Content),
            // La prima riceve il focus: Invio non deve fermare nulla.
            Node::button(CANCEL, "Annulla", ButtonStyle::Primary),
            Node::button(CONFIRM, "Ferma", ButtonStyle::Secondary),
        ])
        .gap(base::SPACE_2)
        .width(Length::Fill),
    ])
    .padding(base::SPACE_4)
    .gap(base::SPACE_3)
    .surface(Surface::Panel);
    Layer::dialog(DIALOG, title, width, root)
}
