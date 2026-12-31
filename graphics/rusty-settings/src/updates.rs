//! Pagina "Aggiornamenti": la versione in uso, quella pronta e l'installazione di una nuova da un file.

use std::time::{Duration, Instant};

use nova_ui::core::{Action, ButtonStyle, Length, Node, TextRole, WidgetId};
use nova_ui::size;
use nova_ui::theme::{ResolvedTheme, base};
use nova_update_protocol::{Refusal, Versions};

use crate::pages::{caption, fact, group, heading};
use crate::{Page, Settings};

const CHOOSE: WidgetId = WidgetId::new("scegli-versione");
const INSTALL: WidgetId = WidgetId::new("installa-versione");
const CANCEL: WidgetId = WidgetId::new("annulla-versione");
const STOP: WidgetId = WidgetId::new("ferma-installazione");
/// Ogni quanto si aggiorna l'avanzamento.
pub(crate) const REFRESH: Duration = Duration::from_millis(500);

/// Numero di una versione del sistema.
pub type Version = [u32; 3];

/// File scelto dall'utente. Ciò che dichiara non è ancora controllato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateFile {
    pub name: String,
    pub length: u64,
    pub version: Version,
}

/// Perché un file non si installa. `R` è il motivo del servizio che lo riceve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallError<R> {
    Refused(R),
    /// Il file non contiene ciò che serve.
    Format,
    /// Il file non si legge più, per esempio perché il disco è stato tolto.
    Unreadable,
    /// Non vale più il permesso di un amministratore.
    Expired,
    /// Il servizio non risponde.
    Unavailable,
    /// L'ha fermata l'utente.
    Stopped,
}

pub type UpdateError = InstallError<Refusal>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installation<E = UpdateError> {
    /// Byte copiati.
    Running(u64),
    Ended(Result<(), E>),
}

#[derive(Debug, Default)]
pub(crate) struct View {
    /// Assenti se il computer non può avere due versioni, o se il servizio non risponde.
    versions: Option<Versions>,
    /// L'utente sta scegliendo un file.
    pub(crate) is_choosing: bool,
    file: Option<UpdateFile>,
    /// Byte copiati, mentre l'installazione è in corso.
    copied: Option<u64>,
    read_at: Option<Instant>,
}

pub(crate) fn number([major, minor, patch]: Version) -> String {
    format!("{major}.{minor}.{patch}")
}

fn explain(error: UpdateError) -> String {
    match error {
        UpdateError::Format | UpdateError::Refused(Refusal::Image) => {
            "Questo file non va bene: non è una versione di NOVA OS, o è rovinato."
        }
        UpdateError::Refused(Refusal::Signature) => {
            "Questo file non va bene: non è firmato da chi prepara NOVA OS. Non è stato installato."
        }
        UpdateError::Refused(Refusal::Older(version)) => {
            return format!(
                "Questa versione non è più recente della {}, già in uso.",
                number(version)
            );
        }
        UpdateError::Refused(Refusal::Processor) => {
            "Questa versione è per i computer con un altro tipo di processore. Non è stata installata."
        }
        UpdateError::Refused(Refusal::Size) => {
            "Questa versione è troppo grande per lo spazio riservato al sistema."
        }
        UpdateError::Refused(Refusal::Trial) => {
            "La versione in uso è ancora in prova. Riprova tra qualche minuto."
        }
        UpdateError::Refused(Refusal::Busy) => {
            "Un altro amministratore sta installando una versione."
        }
        UpdateError::Unreadable => {
            "Il file non si legge più: il disco può essere stato tolto. L'installazione è annullata."
        }
        UpdateError::Expired => "Il permesso è scaduto: riscrivi la password",
        UpdateError::Stopped => "Installazione annullata. Il computer continua con la versione in uso.",
        UpdateError::Refused(Refusal::Denied | Refusal::Request | Refusal::Unavailable)
        | UpdateError::Unavailable => {
            "L'installazione non è riuscita. Il computer continua con la versione in uso."
        }
    }
    .into()
}

fn show_versions(versions: &Versions) -> Node {
    let active = number(versions.active);
    let mut nodes = vec![heading("Versione di NOVA OS"), fact("In uso", &active)];
    if let Some(ready) = versions.ready {
        let ready = number(ready);
        nodes.push(fact("Pronta", &ready));
        nodes.push(caption(format!(
            "La {ready} si userà dal prossimo riavvio, che scegli tu dal menu dell'utente. Se non parte, il computer \
             torna da solo alla {active}. I tuoi documenti non cambiano."
        )));
    }
    if let Some(failed) = versions.failed {
        nodes.push(caption(format!(
            "La {} non si è avviata: il computer è tornato alla {active}. I tuoi documenti non sono cambiati.",
            number(failed)
        )));
    }
    group(nodes)
}

impl Settings {
    pub(crate) fn open_updates(&mut self) {
        self.read_versions();
        self.read_search();
        // Serve a sapere se è un amministratore, e toglie le password scritte altrove.
        self.open_account();
    }

    pub(crate) fn read_versions(&mut self) {
        self.updates.versions = self.services.versions();
    }

    /// Lascia il file scelto. Un'installazione in corso continua anche a pagina chiusa.
    pub(crate) fn leave_update(&mut self) {
        if self.updates.copied.is_none() && self.updates.file.take().is_some() {
            self.services.forget_update();
        }
    }

    pub(crate) fn show_updates(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let Some(versions) = &self.updates.versions else {
            return vec![caption(
                "Qui non si possono installare nuove versioni: questo disco non è diviso per contenerne due, o il \
                 servizio degli aggiornamenti non risponde.",
            )];
        };
        let mut nodes = vec![show_versions(versions)];
        match (&self.updates.file, self.updates.copied) {
            (Some(file), Some(copied)) => {
                let name = format!("la {}", number(file.version));
                nodes.push(show_installation(&name, copied, file.length, STOP));
            }
            (Some(file), None) => nodes.extend(self.show_file(file, versions, theme)),
            (None, _) => {
                nodes.extend(self.show_search(theme));
                if !self.is_downloading() {
                    nodes.push(self.show_source());
                }
            }
        }
        nodes
    }

    fn show_source(&self) -> Node {
        let mut nodes = vec![
            heading("Installa una versione da un file"),
            caption(
                "Il file ha un nome che finisce in .nova e può stare su una chiavetta. Si accetta solo se è firmato da \
                 chi prepara NOVA OS.",
            ),
        ];
        if self.is_administrator() {
            nodes.push(Node::row([Node::button(
                CHOOSE,
                "Scegli il file",
                ButtonStyle::Secondary,
            )
            .disabled(self.updates.is_choosing)]));
        } else {
            nodes.push(caption(
                "Solo un amministratore può installare una versione.",
            ));
        }
        group(nodes)
    }

    fn show_file(
        &self,
        file: &UpdateFile,
        versions: &Versions,
        theme: &ResolvedTheme,
    ) -> Vec<Node> {
        let is_newer = file.version > versions.active;
        let mut nodes = vec![
            heading("Controlla prima di installare"),
            fact("File", &file.name),
            fact("Versione", &number(file.version)),
            fact("Grandezza", &size(file.length)),
        ];
        nodes.push(caption(if is_newer {
            "Si copia accanto a quella in uso, che resta com'è. Puoi continuare a usare il computer, ma non chiudere le \
             Impostazioni e non togliere il disco del file."
                .into()
        } else {
            explain(UpdateError::Refused(Refusal::Older(versions.active)))
        }));
        let mut nodes = vec![group(nodes)];
        if is_newer {
            nodes.extend(self.show_unlock(theme, "installare una versione"));
        }
        nodes.push(
            Node::row([
                Node::button(INSTALL, "Installa", ButtonStyle::Primary)
                    .disabled(!is_newer || !self.account.is_unlocked),
                Node::button(CANCEL, "Annulla", ButtonStyle::Secondary),
                Node::spacer().height(Length::Content),
            ])
            .gap(base::SPACE_2),
        );
        nodes
    }

    /// Falso se l'azione non riguarda questa pagina.
    pub(crate) fn act_on_updates(&mut self, action: &Action) -> bool {
        let (Page::Updates, Action::Activate(id)) = (self.page, action) else {
            return false;
        };
        match *id {
            CHOOSE => {
                self.problem = self.services.choose_update().err();
                self.updates.is_choosing = self.problem.is_none();
            }
            CANCEL => {
                self.leave_update();
                self.problem = None;
            }
            INSTALL => self.install_update(),
            STOP => self.services.stop_update(),
            _ => return false,
        }
        true
    }

    fn install_update(&mut self) {
        if !self.account.is_unlocked || self.updates.copied.is_some() {
            return;
        }
        self.problem = None;
        match self.services.install_update() {
            Ok(()) => {
                self.scroll = 0.0;
                self.updates.copied = Some(0);
                self.updates.read_at = Some(Instant::now());
            }
            Err(UpdateError::Expired) => self.lock_again(),
            Err(error) => self.end_update(Err(error)),
        }
    }

    fn end_update(&mut self, result: Result<(), UpdateError>) {
        self.updates.copied = None;
        self.leave_update();
        self.read_versions();
        self.problem = result.err().map(explain);
    }

    /// Il file appena scelto. Restituisce vero se l'utente ha deciso.
    fn work_on_chosen_update(&mut self) -> bool {
        if !self.updates.is_choosing {
            return false;
        }
        let Some(chosen) = self.services.chosen_update() else {
            return false;
        };
        self.updates.is_choosing = false;
        // Nel frattempo l'utente può aver cambiato pagina.
        if self.page == Page::Updates {
            match chosen {
                Ok(file) => self.updates.file = file,
                Err(error) => self.problem = Some(explain(error)),
            }
        } else {
            self.services.forget_update();
        }
        true
    }

    /// Quanto manca alla prossima lettura dell'avanzamento, anche con un'altra pagina aperta.
    pub(crate) fn updates_pause(&self) -> Option<Duration> {
        self.updates.copied?;
        Some(REFRESH.saturating_sub(self.updates.read_at?.elapsed()))
    }

    pub(crate) fn work_on_updates(&mut self) -> bool {
        let is_chosen = self.work_on_chosen_update();
        if !self.updates_pause().is_some_and(|pause| pause.is_zero()) {
            return is_chosen;
        }
        self.updates.read_at = Some(Instant::now());
        match self.services.installation() {
            Installation::Running(copied) => self.updates.copied = Some(copied),
            Installation::Ended(result) => self.end_update(result),
        }
        true
    }
}

/// A che punto è la copia di un file.
pub(crate) fn show_installation(name: &str, copied: u64, length: u64, stop: WidgetId) -> Node {
    let percent = copied.min(length) * 100 / length.max(1);
    group([
        Node::row([
            Node::icon("refresh", 20.0),
            Node::paragraph(format!("Installo {name}: {percent}%"), TextRole::Body),
        ])
        .gap(base::SPACE_2),
        caption(
            "Puoi continuare a usare il computer, ma non chiudere le Impostazioni e non togliere il disco del file.",
        ),
        Node::row([Node::button(stop, "Annulla", ButtonStyle::Secondary)]),
    ])
}
