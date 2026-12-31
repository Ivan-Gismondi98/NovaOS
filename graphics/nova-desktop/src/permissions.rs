//! Domande sui permessi, prima di avviare un'applicazione che li dichiara.

use std::time::Duration;

use nova_permissions::{Evaluation, Resource};
use nova_ui::core::{Layer, Modality, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::layers::{BORDER, MENU};
use crate::{Command, Menu, State};

pub(crate) const DENY: WidgetId = WidgetId::new("non-consentire");
pub(crate) const ALLOW_NOW: WidgetId = WidgetId::new("consenti-sessione");
pub(crate) const ALLOW: WidgetId = WidgetId::new("consenti");

/// Una risposta più rapida non si accetta: chi fa doppio clic risponderebbe anche alla domanda seguente, e chi stava
/// scrivendo a una domanda che non ha letto.
const DELAY: Duration = Duration::from_millis(500);

const WIDTH: f32 = 340.0;

/// Risorse che il sistema oggi consegna davvero. Per le altre una domanda sarebbe inutile: restano senza risposta e
/// l'applicazione non le riceve.
const AVAILABLE: [Resource; 8] = [
    Resource::Documents,
    Resource::DocumentChanges,
    Resource::Network,
    Resource::LocalNetwork,
    Resource::Listening,
    Resource::Microphone,
    Resource::Screen,
    Resource::Clipboard,
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Question {
    resource: Resource,
    reason: String,
    /// Si può consentire al massimo fino all'uscita.
    is_session_only: bool,
}

/// Applicazione che attende le risposte dell'utente.
#[derive(Clone, Debug)]
pub(crate) struct Asking {
    name: String,
    title: String,
    /// Vuoto finché non si sa che cosa manca.
    questions: Vec<Question>,
    answered: usize,
    /// Quando è comparsa la domanda.
    shown: Duration,
}

/// Che cosa vuole fare l'applicazione.
fn wish(resource: Resource) -> &'static str {
    match resource {
        Resource::Documents => "leggere i tuoi documenti",
        Resource::DocumentChanges => "modificare ed eliminare i tuoi documenti",
        Resource::Network => "usare la rete",
        Resource::LocalNetwork => "raggiungere i dispositivi vicini, come router e stampanti",
        Resource::Listening => "farsi raggiungere da altri computer",
        Resource::Microphone => "ascoltare dal microfono",
        Resource::Screen => "leggere ciò che c'è sullo schermo",
        Resource::Clipboard => "leggere ciò che copi in altre applicazioni",
        Resource::RemovableStorage => "usare dischi e chiavette",
        Resource::Camera => "usare la fotocamera",
        Resource::Location => "conoscere la tua posizione",
        Resource::Devices => "usare i dispositivi USB",
        Resource::Gpu => "usare la scheda grafica",
        Resource::Credentials => "usare le credenziali salvate",
        Resource::Notifications => "inviarti notifiche",
        Resource::Intelligence => "fare domande all'intelligenza artificiale di questo computer",
        Resource::Background => "restare attiva senza finestre",
    }
}

impl State {
    /// Avvia un'applicazione. Se dichiara dei permessi chiede prima quali mancano.
    pub(crate) fn start(&mut self, index: usize) {
        let installed = &self.installed[index];
        let name = installed.name.clone();
        if installed.permissions.is_empty() {
            self.launch(name);
            return;
        }
        self.asking = Some(Asking {
            name: name.clone(),
            title: installed.title.clone(),
            questions: Vec::new(),
            answered: 0,
            shown: self.now,
        });
        self.commands.push(Command::Evaluate(name));
    }

    pub(crate) fn is_asking(&self, name: &str) -> bool {
        self.asking
            .as_ref()
            .is_some_and(|asking| asking.name == name)
    }

    /// Ciò che un'applicazione può usare e ciò che va chiesto. Risponde a [`Command::Evaluate`].
    pub fn evaluated(&mut self, name: &str, evaluation: &Evaluation) {
        // L'utente può aver avviato altro nel frattempo.
        let Some(asking) = self.asking.as_mut().filter(|asking| asking.name == name) else {
            return;
        };
        let mut installed = self.installed.iter();
        let permissions = installed
            .find(|installed| installed.name == name)
            .map_or(&[][..], |installed| &installed.permissions);
        let questions = permissions.iter().filter(|(resource, _)| {
            AVAILABLE.contains(resource) && evaluation.ask.contains(*resource)
        });
        asking.questions = questions
            .map(|(resource, reason)| Question {
                resource: *resource,
                reason: reason.clone(),
                is_session_only: evaluation.session_only.contains(*resource),
            })
            .collect();
        if asking.questions.is_empty() {
            self.asking = None;
            self.launch(name.into());
        } else {
            asking.shown = self.now;
            self.open_menu(Menu::Permission);
        }
    }

    /// Non si sa che cosa può usare un'applicazione, quindi non si avvia.
    pub fn not_evaluated(&mut self, name: &str, reason: &str) {
        if self.is_asking(name) {
            self.asking = None;
            self.notice(reason);
        }
    }

    /// Chi lascia la domanda senza rispondere non avvia l'applicazione, e la ritroverà la prossima volta.
    pub(crate) fn leave_question(&mut self) {
        if self.menu == Some(Menu::Permission) {
            self.asking = None;
        }
    }

    /// Vero se `id` è una risposta.
    pub(crate) fn answer(&mut self, id: WidgetId) -> bool {
        let Some(asking) = &mut self.asking else {
            return false;
        };
        let Some(question) = asking.questions.get(asking.answered) else {
            return false;
        };
        let answers = [
            (DENY, (false, false)),
            (ALLOW_NOW, (true, true)),
            (ALLOW, (true, false)),
        ];
        let number = asking.answered as u32;
        let answer = answers
            .into_iter()
            .find(|(answer, _)| id == answer.item(number));
        let Some((_, (is_allowed, is_brief))) = answer else {
            return false;
        };
        if self.now < asking.shown + DELAY {
            return true;
        }
        asking.shown = self.now;
        self.commands.push(Command::Choose {
            name: asking.name.clone(),
            resource: question.resource,
            is_allowed,
            is_permanent: !is_brief && !question.is_session_only,
        });
        asking.answered += 1;
        if asking.answered == asking.questions.len() {
            let name = asking.name.clone();
            self.asking = None;
            self.close_menu();
            self.launch(name);
        }
        true
    }
}

pub(crate) fn layer(state: &State, theme: &ResolvedTheme) -> Option<Layer> {
    let asking = state.asking.as_ref()?;
    let question = asking.questions.get(asking.answered)?;
    let text = format!("«{}» chiede di {}.", asking.title, wish(question.resource));
    let mut details = vec![
        Node::paragraph(text.as_str(), TextRole::Heading),
        Node::paragraph(format!("Motivo: {}", question.reason), TextRole::Body),
    ];
    let count = asking.questions.len();
    if count > 1 {
        let text = format!("Domanda {} di {count}", asking.answered + 1);
        details.push(Node::paragraph(text, TextRole::Caption).secondary());
    }
    // La prima riceve il focus: Invio non deve concedere nulla. Ogni domanda ha componenti propri, così il focus vi
    // torna anche dopo una risposta.
    let number = asking.answered as u32;
    let mut items = vec![
        Node::column(details)
            .gap(base::SPACE_2)
            .padding(base::SPACE_2),
        Node::menu_item(DENY.item(number), "Non consentire", None),
        Node::menu_item(ALLOW_NOW.item(number), "Consenti fino all'uscita", None),
    ];
    if !question.is_session_only {
        items.push(Node::menu_item(ALLOW.item(number), "Consenti sempre", None));
    }
    let root = Node::column(items).padding(6.0).surface(Surface::Panel);
    let area = Rect::new(BORDER, BORDER, WIDTH * theme.text_scale.factor(), 0.0);
    Some(Layer::new(MENU, text, area, root).modality(Modality::Popup))
}
