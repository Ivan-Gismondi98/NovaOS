//! Pagina "Aggiornamenti", ricerca in rete: la scelta dell'utente, ciò che si è trovato e l'installazione.

use std::time::{Duration, Instant};

use nova_ui::core::{Action, ButtonStyle, Length, Node, TextRole, WidgetId};
use nova_ui::size;
use nova_ui::theme::{ResolvedTheme, base};
use nova_update_search_control::{Activity, Choice, Failure, Found, Outcome, State};

use crate::pages::{caption, fact, group, heading};
use crate::updates::{REFRESH, number};
use crate::{Page, Settings};

const DAILY: WidgetId = WidgetId::new("cerca-ogni-giorno");
const SEARCH: WidgetId = WidgetId::new("cerca-versioni");
const INSTALL: WidgetId = WidgetId::new("scarica-versione");
const STOP: WidgetId = WidgetId::new("ferma-scaricamento");
/// Ogni quanto si rilegge lo stato quando non succede nulla: la ricerca giornaliera può cominciare da sola.
const IDLE_REFRESH: Duration = Duration::from_secs(5);

/// Che cosa si chiede al programma che cerca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchChange {
    SetDaily(bool),
    Search,
    /// Scarica e installa la versione trovata, dopo una risposta positiva a [`Question::Administer`].
    ///
    /// [`Question::Administer`]: crate::Question::Administer
    Install,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchError {
    /// Non vale più il permesso di un amministratore.
    Expired,
    /// Sta già facendo altro.
    Busy,
    /// La scelta non si può conservare, o non c'è più nulla da installare.
    Refused,
    Unavailable,
}

#[derive(Debug, Default)]
pub(crate) struct View {
    /// Assente se il programma che cerca non risponde.
    state: Option<State>,
    read_at: Option<Instant>,
}

fn explain(failure: Failure) -> &'static str {
    match failure {
        Failure::Network => {
            "Il server non si raggiunge. Controlla la rete e riprova: ciò che è già arrivato va scaricato di nuovo."
        }
        Failure::Server => "Il server non ha risposto come previsto. Riprova più tardi.",
        Failure::Expired => {
            "Le notizie del server sono troppo vecchie. Controlla che data e ora del computer siano giuste."
        }
        Failure::Untrusted => {
            "Ciò che è arrivato non è firmato da chi prepara NOVA OS, o è rovinato. Non è stato installato."
        }
        Failure::Denied => "Il permesso è scaduto: riscrivi la password",
        Failure::Busy => {
            "Un'altra versione si sta installando, o quella in uso è ancora in prova. Riprova tra qualche minuto."
        }
        Failure::System => {
            "L'installazione non è riuscita. Il computer continua con la versione in uso."
        }
        Failure::Cancelled => {
            "Scaricamento annullato. Il computer continua con la versione in uso."
        }
    }
}

/// Come è finita l'ultima operazione, se c'è altro da dire oltre alla versione trovata o pronta.
fn show_outcome(outcome: Outcome) -> Option<Node> {
    Some(caption(match outcome {
        Outcome::Latest => "Il computer ha già la versione più recente.".into(),
        Outcome::Unusable(version) => format!(
            "La {} è già stata provata su questo computer e non si è avviata, quindi non si propone di nuovo.",
            number(version)
        ),
        Outcome::Failed(failure) => explain(failure).into(),
        Outcome::Found | Outcome::Installed(_) => return None,
    }))
}

impl Settings {
    /// Vero se qualcosa è cambiato.
    pub(crate) fn read_search(&mut self) -> bool {
        let state = self.services.search();
        self.online.read_at = Some(Instant::now());
        let old = std::mem::replace(&mut self.online.state, state);
        if state == old {
            return false;
        }
        let activity = |state: Option<State>| state.map(|state| state.activity);
        let has_ended = activity(old).is_some_and(|activity| activity != Activity::Idle)
            && activity(state) == Some(Activity::Idle);
        if has_ended {
            // Può esserci una versione pronta.
            self.read_versions();
            let outcome = state.and_then(|state| state.outcome);
            if outcome == Some(Outcome::Failed(Failure::Denied)) {
                self.lock_again();
            }
        }
        true
    }

    pub(crate) fn search_pause(&self) -> Option<Duration> {
        let read_at = self.online.read_at.filter(|_| self.page == Page::Updates)?;
        let state = self.online.state.filter(|state| state.is_configured)?;
        let refresh = if state.activity == Activity::Idle {
            IDLE_REFRESH
        } else {
            REFRESH
        };
        Some(refresh.saturating_sub(read_at.elapsed()))
    }

    pub(crate) fn work_on_search(&mut self) -> bool {
        self.search_pause().is_some_and(|pause| pause.is_zero()) && self.read_search()
    }

    /// Una versione arriva dalla rete: nel frattempo non se ne può scegliere un'altra.
    pub(crate) fn is_downloading(&self) -> bool {
        let state = self.online.state;
        state.is_some_and(|state| matches!(state.activity, Activity::Installing { .. }))
    }

    pub(crate) fn show_search(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let title = heading("Cerca in rete");
        let Some(state) = self.online.state else {
            return vec![group([
                title,
                caption(
                    "La ricerca delle nuove versioni non risponde. Esci e accedi di nuovo per ricollegarla.",
                ),
            ])];
        };
        if !state.is_configured {
            return vec![group([
                title,
                caption(
                    "Questa copia di NOVA OS non sa ancora da dove scaricare le nuove versioni: il computer non le \
                     cerca.",
                ),
            ])];
        }
        if let Activity::Installing { done, total } = state.activity {
            let percent = (done.min(total) * 100).checked_div(total).unwrap_or(0);
            let text = format!("Scarico e installo la nuova versione: {percent}%");
            return vec![group([
                Node::row([
                    Node::icon("refresh", 20.0),
                    Node::paragraph(text, TextRole::Body),
                ])
                .gap(base::SPACE_2),
                caption(
                    "Puoi continuare a usare il computer e chiudere le Impostazioni. Se esci, lo scaricamento si ferma.",
                ),
                Node::row([Node::button(STOP, "Annulla", ButtonStyle::Secondary)]),
            ])];
        }
        let mut nodes = Vec::new();
        if let Some(found) = state.found {
            nodes.extend(self.show_found(found, theme));
        }
        nodes.push(self.show_choice(&state, title));
        nodes
    }

    fn show_choice(&self, state: &State, title: Node) -> Node {
        let is_searching = state.activity == Activity::Searching;
        let label = if is_searching {
            "Sto cercando"
        } else {
            "Cerca adesso"
        };
        let mut nodes = vec![
            title,
            Node::switch(
                DAILY,
                "Cerca una volta al giorno",
                state.choice == Choice::Daily,
            ),
            caption(
                "Il computer si collega al server che distribuisce NOVA OS, che ne vede l'indirizzo di rete ma non \
                 riceve il tuo nome né altri dati. La scelta vale solo per te. Nulla si installa da solo.",
            ),
        ];
        if let Some(last) = state.last_search {
            nodes.push(fact("Ultima ricerca", &self.written_day(last)));
        }
        nodes.extend(
            state
                .outcome
                .filter(|_| !is_searching)
                .and_then(show_outcome),
        );
        nodes.push(Node::row([Node::button(
            SEARCH,
            label,
            ButtonStyle::Secondary,
        )
        .disabled(is_searching)]));
        group(nodes)
    }

    fn show_found(&self, found: Found, theme: &ResolvedTheme) -> Vec<Node> {
        let mut nodes = vec![group([
            heading("C'è una nuova versione"),
            fact("Versione", &number(found.version)),
            fact("Da scaricare", &size(found.length)),
            caption(
                "Si scarica e si controlla la firma, poi si copia accanto a quella in uso, che resta com'è. Il \
                 riavvio lo scegli tu.",
            ),
        ])];
        nodes.extend(self.show_unlock(theme, "installare la nuova versione"));
        if self.is_administrator() {
            nodes.push(Node::row([
                Node::button(INSTALL, "Scarica e installa", ButtonStyle::Primary)
                    .disabled(!self.account.is_unlocked),
                Node::spacer().height(Length::Content),
            ]));
        }
        nodes
    }

    /// Falso se l'azione non riguarda la ricerca.
    pub(crate) fn act_on_search(&mut self, action: &Action) -> bool {
        let (Page::Updates, Action::Activate(id), Some(state)) =
            (self.page, action, self.online.state)
        else {
            return false;
        };
        let change = match *id {
            DAILY => SearchChange::SetDaily(state.choice != Choice::Daily),
            SEARCH => SearchChange::Search,
            INSTALL if self.account.is_unlocked => SearchChange::Install,
            INSTALL => return true,
            STOP => SearchChange::Stop,
            _ => return false,
        };
        self.problem = None;
        match self.services.change_search(change) {
            Ok(()) => {
                if change == SearchChange::Install {
                    self.scroll = 0.0;
                }
            }
            Err(SearchError::Expired) => self.lock_again(),
            Err(SearchError::Busy) => {
                self.problem = Some("Una ricerca è già in corso. Riprova tra poco.".into());
            }
            Err(SearchError::Refused) if matches!(change, SearchChange::SetDaily(_)) => {
                self.problem =
                    Some("La scelta non si può conservare, quindi non è cambiata.".into());
            }
            Err(SearchError::Refused) => {
                self.problem =
                    Some("Questa versione non è più disponibile. Cerca di nuovo.".into());
            }
            Err(SearchError::Unavailable) => {
                self.problem = Some("La ricerca delle nuove versioni non risponde.".into());
            }
        }
        self.read_search();
        true
    }
}
