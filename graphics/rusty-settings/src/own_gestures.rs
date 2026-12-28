//! Gesti che in una sola applicazione fanno altro, nella pagina "Interazione e gesti".

use nova_interaction::Interaction;
use nova_preferences::Gestures;
use nova_ui::core::{ButtonStyle, Length, Node, WidgetId};

use crate::Settings;
use crate::gestures::{BACK, name};
use crate::pages::{caption, group, heading};

const CHOOSE: WidgetId = WidgetId::new("gesti-scegli-applicazione");
/// Applicazione che ha già gesti propri, dalla posizione in [`Gestures::applications`].
const CHANGED: WidgetId = WidgetId::new("gesti-in-applicazione");
/// Applicazione dalla posizione nell'elenco.
const LISTED: WidgetId = WidgetId::new("gesti-applicazione");
const GESTURE: WidgetId = WidgetId::new("gesto-in");
const CLEAR: WidgetId = WidgetId::new("gesti-come-altrove");

/// Che cosa si vede al posto della pagina.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum View {
    #[default]
    Closed,
    /// L'elenco delle applicazioni.
    Choosing,
    /// I gesti di questa applicazione, indicata dall'identificativo.
    Application(String),
}

impl Settings {
    /// Applicazione di cui si scelgono i gesti.
    pub(crate) fn own_application(&self) -> Option<&str> {
        match &self.own_gestures {
            View::Application(application) => Some(application),
            _ => None,
        }
    }

    /// Nome di un'applicazione per l'utente. Quella con gesti propri può non esserci più.
    pub(crate) fn title_of(&self, application: &str) -> String {
        let mut windowed = self.windowed.iter();
        let found = windowed.find(|(name, _)| name == application);
        found.map_or_else(
            || format!("{application}, non installata"),
            |(_, title)| title.clone(),
        )
    }

    /// La parte della pagina che porta alle altre.
    pub(crate) fn show_changed_applications(&self, gestures: &Gestures) -> Node {
        let is_disabled = gestures.assistance().simple_only;
        let changed = (0..).zip(gestures.applications());
        let buttons = changed.map(|(index, (application, count))| {
            let what = if count == 1 { "gesto" } else { "gesti" };
            let title = self.title_of(application);
            wide(CHANGED.item(index), format!("{title}: {count} {what}")).disabled(is_disabled)
        });
        let mut nodes = vec![
            heading("Gesti in una sola applicazione"),
            caption(
                "Con le dita sulla sua finestra un gesto può fare altro. Sul resto dello schermo valgono quelli qui sopra.",
            ),
        ];
        nodes.extend(buttons.map(|button| Node::row([button])));
        let choose = Node::button(CHOOSE, "Scegli un'applicazione…", ButtonStyle::Secondary);
        nodes.push(Node::row([choose.disabled(is_disabled)]));
        group(nodes)
    }

    /// `None` se si vede la pagina.
    pub(crate) fn show_own_gestures(&self, gestures: &Gestures) -> Option<Vec<Node>> {
        let back = |label| Node::row([Node::button(BACK, label, ButtonStyle::Primary)]);
        let application = match &self.own_gestures {
            View::Closed => return None,
            View::Choosing => {
                let entries = (0..).zip(&self.windowed);
                let buttons = entries.map(|(index, (_, title))| {
                    Node::row([wide(LISTED.item(index), title.clone())])
                });
                let mut nodes = vec![heading("In quale applicazione?")];
                nodes.extend(buttons);
                return Some(vec![group(nodes), back("Indietro")]);
            }
            View::Application(application) => application,
        };
        let mut nodes = vec![heading(&format!("Gesti in {}", self.title_of(application)))];
        nodes.extend((0..).zip(Gestures::swipes()).map(|(index, gesture)| {
            let does = gestures
                .own_operation(application, gesture)
                .map_or_else(|| as_elsewhere(gestures, gesture), |own| own.label().into());
            let label = format!("{}: {does}", name(gesture));
            Node::row([wide(GESTURE.item(index), label)])
        }));
        let mut changed = gestures.applications().into_iter();
        if changed.any(|(name, _)| name == application) {
            nodes.push(Node::row([Node::button(
                CLEAR,
                "Tutti come altrove",
                ButtonStyle::Secondary,
            )]));
        }
        Some(vec![
            group(nodes),
            caption("Le applicazioni ricevono comunque i gesti con una o due dita."),
            back("Fatto"),
        ])
    }

    /// Falso se l'azione non riguarda questa parte.
    pub(crate) fn act_on_own_gestures(&mut self, id: WidgetId) -> bool {
        let applications = self.gestures.as_ref().map(|gestures| {
            let names = gestures.applications().into_iter();
            names.map(|(name, _)| String::from(name)).collect()
        });
        let applications: Vec<String> = applications.unwrap_or_default();
        let position =
            |list: WidgetId, count: usize| (0..count).find(|index| id == list.item(*index as u32));
        let next = if id == CHOOSE {
            self.windowed = self.services.windowed();
            View::Choosing
        } else if let Some(index) = position(CHANGED, applications.len()) {
            View::Application(applications[index].clone())
        } else if self.own_gestures == View::Choosing
            && let Some(index) = position(LISTED, self.windowed.len())
        {
            View::Application(self.windowed[index].0.clone())
        } else if let Some(application) = self.own_application() {
            let gesture = (0..)
                .zip(Gestures::swipes())
                .find(|(index, _)| id == GESTURE.item(*index));
            if let Some((_, gesture)) = gesture {
                self.assigning = Some(gesture);
                self.scroll = 0.0;
            } else if id == CLEAR {
                let lines =
                    Gestures::swipes().map(|gesture| choice(application, gesture, "come-altrove"));
                let text: String = lines.collect();
                self.change_gestures(&text);
            } else {
                return false;
            }
            return true;
        } else {
            return false;
        };
        self.own_gestures = next;
        self.scroll = 0.0;
        true
    }
}

/// Una riga per cambiare un gesto in un'applicazione.
pub(crate) fn choice(application: &str, gesture: Interaction, operation: &str) -> String {
    format!("gesto-in = {application} {gesture} {operation}\n")
}

/// Che cosa fa un gesto in un'applicazione che non ne ha uno proprio.
pub(crate) fn as_elsewhere(gestures: &Gestures, gesture: Interaction) -> String {
    format!("come altrove ({})", gestures.operation(gesture).label())
}

fn wide(id: WidgetId, label: String) -> Node {
    Node::button(id, label, ButtonStyle::Secondary).width(Length::Fill)
}
