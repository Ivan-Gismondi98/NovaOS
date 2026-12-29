//! Pagina "Data e ora", in mezzo: l'ora presa dalla rete, spenta finché un amministratore non sceglie un server.

use std::time::{Duration, Instant};

use nova_clock_protocol::network::{Failure, MAX_SERVERS, MAX_TEXT, State, read_servers};
use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, TextEdit, TextRole, WidgetId};
use nova_ui::theme::base;

use crate::account::{Refusal, field};
use crate::pages::{caption, fact, group, heading};
use crate::{Page, Settings};

pub const SERVERS: WidgetId = WidgetId::new("server-ora");
pub const FOLLOW: WidgetId = WidgetId::new("segui-server");
pub const LEAVE: WidgetId = WidgetId::new("lascia-server");
/// Ogni quanto si rilegge l'esito mentre la pagina è aperta.
const REFRESH: Duration = Duration::from_secs(2);

#[derive(Debug, Default)]
pub(crate) struct View {
    /// Assente se il servizio non risponde, o finché la pagina non è stata aperta.
    state: Option<State>,
    servers: TextEdit,
    read_at: Option<Instant>,
}

fn explain(outcome: Option<Result<(), Failure>>) -> &'static str {
    match outcome {
        None => "Sto chiedendo l'ora.",
        Some(Ok(())) => "La data in uso è quella del server.",
        Some(Err(failure)) => match failure {
            Failure::Network => {
                "Il server non risponde. Il computer continua con la propria data e riprova da solo."
            }
            Failure::Certificate => {
                "Chi risponde non dimostra di essere il server scelto. La sua ora non è stata usata."
            }
            Failure::Date => {
                "La data del computer è troppo lontana da quella vera per riconoscere il server. Regolala a mano, poi \
                 ci penserà la rete."
            }
            Failure::Forged => {
                "Qualcuno ha cambiato la risposta lungo il percorso. L'ora non è stata usata."
            }
            Failure::Server => "Il server non conosce l'ora, o non sa firmarla. Scegline un altro.",
            Failure::Disagreement => "I server non dicono la stessa ora. Nessuna è stata usata.",
            Failure::TooFar => {
                "L'ora del server è lontana più di un giorno da quella del computer, e non è stata usata. Se è \
                 giusta, regola la data a mano."
            }
        },
    }
}

impl Settings {
    pub(crate) fn open_network_time(&mut self) {
        self.network_time = View::default();
        self.read_network_time();
        if let Some(state) = &self.network_time.state {
            self.network_time.servers = TextEdit::with_text(&state.servers);
        }
    }

    fn read_network_time(&mut self) -> bool {
        let state = self.services.network_time();
        let view = &mut self.network_time;
        view.read_at = Some(Instant::now());
        let is_new = state != view.state;
        view.state = state;
        is_new
    }

    pub(crate) fn show_network_time(&self, is_unlocked: bool, scale: f32) -> Option<Node> {
        let view = &self.network_time;
        let state = view.state.as_ref()?;
        let is_on = !state.servers.is_empty();
        let mut nodes = vec![heading("Data e ora dalla rete")];
        if is_on {
            nodes.push(fact("Server", &state.servers.replace(' ', ", ")));
            nodes.push(Node::paragraph(explain(state.outcome), TextRole::Body));
        } else {
            nodes.push(fact("Stato", "Spenta: nessun server viene contattato"));
        }
        if is_unlocked {
            nodes.extend([
                field(
                    SERVERS,
                    "Server, come ora.esempio.it",
                    &view.servers,
                    self.account.error(SERVERS),
                    scale,
                ),
                Node::row([
                    Node::button(
                        FOLLOW,
                        if is_on { "Usa questo server" } else { "Accendi" },
                        ButtonStyle::Secondary,
                    ),
                    Node::button(LEAVE, "Spegni", ButtonStyle::Secondary).disabled(!is_on),
                    Node::spacer().height(Length::Content),
                ])
                .gap(base::SPACE_2),
                caption(
                    "Il server vede l'indirizzo di questo computer, ogni volta che si accende e poi ogni quattro ore. \
                     Deve saper firmare le risposte con NTS, così nessuno può cambiarle. Con tre server, uno può \
                     sbagliare.",
                ),
            ]);
        }
        Some(group(nodes))
    }

    /// Falso se l'azione non riguarda l'ora dalla rete.
    pub(crate) fn act_on_network_time(&mut self, action: &Action) -> bool {
        if self.page != Page::Time {
            return false;
        }
        match *action {
            Action::Edit(SERVERS, command) => {
                let edit = &mut self.network_time.servers;
                let is_full = edit.text().len() >= MAX_TEXT;
                if !(matches!(command, EditCommand::Insert(_)) && is_full) {
                    edit.apply(command);
                }
                self.account.edited();
            }
            Action::Submit(SERVERS) | Action::Activate(FOLLOW) => {
                match read_servers(self.network_time.servers.text()) {
                    Some(servers) if !servers.is_empty() => self.follow(&servers),
                    _ => self.account.refuse(
                        SERVERS,
                        format!(
                            "Scrivi il nome completo di un server, o di {MAX_SERVERS} al massimo"
                        ),
                    ),
                }
            }
            Action::Activate(LEAVE) => self.follow(""),
            _ => return false,
        }
        true
    }

    fn follow(&mut self, servers: &str) {
        self.problem = None;
        match self.services.set_time_servers(servers) {
            Ok(()) => {
                self.network_time.servers = TextEdit::with_text(servers);
                self.account.edited();
            }
            Err(Refusal::Expired) => self.lock_again(),
            Err(_) => self.problem = Some("Il server non è cambiato. Riprova.".into()),
        }
        self.read_network_time();
        self.read_correction();
    }

    /// Quanto manca alla prossima lettura, se la pagina è aperta e c'è qualcosa da seguire.
    pub(crate) fn network_time_pause(&self) -> Option<Duration> {
        let view = &self.network_time;
        let is_on = view
            .state
            .as_ref()
            .is_some_and(|state| !state.servers.is_empty());
        let read_at = view.read_at.filter(|_| is_on && self.page == Page::Time)?;
        Some(REFRESH.saturating_sub(read_at.elapsed()))
    }

    pub(crate) fn work_on_network_time(&mut self) -> bool {
        let is_due = self
            .network_time_pause()
            .is_some_and(|pause| pause.is_zero());
        if !is_due {
            return false;
        }
        let is_new = self.read_network_time();
        // Una correzione nuova può arrivare anche con lo stesso esito.
        self.read_correction() || is_new
    }
}
