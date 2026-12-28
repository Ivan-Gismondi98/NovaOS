//! Nuove versioni di NOVA OS: la domanda sulla ricerca giornaliera, una volta sola, e l'avviso quando ce n'è una.
//!
//! Si installano nelle Impostazioni, dove un amministratore scrive la password.

use std::time::Duration;

use nova_ui::core::{Layer, Modality, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};
use nova_update_search_control::{Choice, State as SearchState};

use crate::installed::SETTINGS;
use crate::layers::{BORDER, MENU};
use crate::notifications::free_width;
use crate::{Command, Menu, State};

const LATER: WidgetId = WidgetId::new("decidi-dopo");
const NEVER: WidgetId = WidgetId::new("non-cercare");
const DAILY: WidgetId = WidgetId::new("cerca-ogni-giorno");

/// Una risposta più rapida non si accetta: la domanda compare da sola, e l'utente poteva stare scrivendo.
const DELAY: Duration = Duration::from_millis(500);
const WIDTH: f32 = 380.0;
const TITLE: &str = "Vuoi che NOVA OS cerchi le nuove versioni?";

#[derive(Debug, Default)]
pub(crate) struct Search {
    state: Option<SearchState>,
    /// Quando è comparsa la domanda. In una sessione non si ripete.
    asked: Option<Duration>,
    /// Numero della notifica sulla versione trovata.
    notice: Option<u32>,
}

impl State {
    /// La ricerca delle nuove versioni è cambiata.
    pub fn search_read(&mut self, state: SearchState) {
        self.updates.state = Some(state);
        self.ask_about_search();
        self.announce_version();
    }

    /// La scelta non si è potuta conservare.
    pub fn search_refused(&mut self) {
        self.notice(
            "La scelta non si può conservare: NOVA OS la chiederà di nuovo al prossimo accesso.",
        );
    }

    /// Chiede appena nessun menu è aperto.
    pub(crate) fn ask_about_search(&mut self) {
        let is_wanted = self
            .updates
            .state
            .is_some_and(|state| state.is_configured && state.choice == Choice::Unasked);
        if is_wanted && self.updates.asked.is_none() && self.menu.is_none() {
            self.updates.asked = Some(self.now);
            self.open_menu(Menu::Updates);
        }
    }

    fn announce_version(&mut self) {
        let Some(state) = self.updates.state else {
            return;
        };
        let Some(found) = state.found else {
            // Installata, o ritirata.
            if let Some(number) = self.updates.notice.take() {
                self.received.remove(number);
            }
            return;
        };
        let is_known = self.notifications.announced == Some(found.version);
        if state.choice != Choice::Daily || is_known {
            return;
        }
        let [major, minor, patch] = found.version;
        let number = self.warn_with(
            format!("C'è NOVA OS {major}.{minor}.{patch}"),
            "La installa un amministratore dalle Impostazioni, quando vuole.",
            Some(SETTINGS.into()),
            // Chi la cerca dalle Impostazioni la vede già lì.
            (!self.is_using_settings()).then_some("aggiornamenti.disponibile"),
        );
        self.updates.notice = Some(number);
        self.notifications.announced = Some(found.version);
        self.commands.push(Command::SaveNotifications);
    }

    fn is_using_settings(&self) -> bool {
        let mut windows = self.windows.iter();
        let window = windows.find(|window| Some(window.number) == self.current);
        window.is_some_and(|window| {
            let mut running = self.running.iter();
            running.any(|(id, name)| *id == window.application && name == SETTINGS)
        })
    }

    pub(crate) fn is_about_version(&self, number: u32) -> bool {
        self.updates.notice == Some(number)
    }

    /// Vero se `id` risponde alla domanda.
    pub(crate) fn answer_about_search(&mut self, id: WidgetId) -> bool {
        let choice = match id {
            LATER => None,
            NEVER => Some(false),
            DAILY => Some(true),
            _ => return false,
        };
        let asked = self.updates.asked.unwrap_or_default();
        if self.menu == Some(Menu::Updates) && self.now >= asked + DELAY {
            self.close_menu();
            self.commands.extend(choice.map(Command::SearchDaily));
        }
        true
    }
}

pub(crate) fn layer(state: &State, theme: &ResolvedTheme) -> Layer {
    let details = Node::column([
        Node::paragraph(TITLE, TextRole::Heading),
        Node::paragraph(
            "Una volta al giorno il computer si collega a GitHub, che distribuisce NOVA OS. GitHub ne vede l'indirizzo \
             di rete, ma non riceve il tuo nome né altri dati.",
            TextRole::Body,
        ),
        Node::paragraph(
            "Nulla si installa da solo. Puoi cambiare la scelta nelle Impostazioni.",
            TextRole::Body,
        ),
    ])
    .gap(base::SPACE_2)
    .padding(base::SPACE_2);
    // La prima riceve il focus: Invio non decide nulla.
    let root = Node::column([
        details,
        Node::menu_item(LATER, "Decidi più tardi", None),
        Node::menu_item(NEVER, "Non cercare", None),
        Node::menu_item(DAILY, "Cerca una volta al giorno", None),
    ])
    .padding(6.0)
    .surface(Surface::Panel);
    let area = Rect::new(BORDER, BORDER, free_width(state, theme, WIDTH), 0.0);
    Layer::new(MENU, TITLE, area, root).modality(Modality::Popup)
}
