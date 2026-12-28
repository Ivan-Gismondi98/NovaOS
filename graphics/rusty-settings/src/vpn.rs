//! Pagina delle VPN: quelle conservate, il collegamento in corso e l'aggiunta da un file.

use std::hint::black_box;
use std::time::{Duration, Instant};

use nova_file_choice::{Chosen, Wanted};
use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, TextEdit, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};
use nova_vpn_protocol::{
    Failure, MAX_CONFIGURATION, MAX_NAME, Phase, State, Summary, is_valid_name,
};

use crate::account::{Role, field};
use crate::pages::{caption, fact, group, heading};
use crate::{Page, Settings};

const CHOOSE: WidgetId = WidgetId::new("scegli-vpn");
/// Nome della VPN da aggiungere.
pub const VPN_NAME: WidgetId = WidgetId::new("nome-vpn");
const SAVE: WidgetId = WidgetId::new("aggiungi-vpn");
const CANCEL: WidgetId = WidgetId::new("annulla-vpn");
const CONNECT: WidgetId = WidgetId::new("collega-vpn");
const DISCONNECT: WidgetId = WidgetId::new("scollega-vpn");
const REMOVE: WidgetId = WidgetId::new("elimina-vpn");
const CONFIRM: WidgetId = WidgetId::new("conferma-elimina-vpn");
const KEEP: WidgetId = WidgetId::new("tieni-vpn");
/// Ogni quanto si rilegge lo stato mentre la pagina è aperta.
const REFRESH: Duration = Duration::from_secs(2);
/// Lo stesso mentre il collegamento sta iniziando.
const BUSY_REFRESH: Duration = Duration::from_millis(500);
/// Voci di un elenco del file che si mostrano.
const SHOWN: usize = 4;

/// Una VPN conservata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedVpn {
    pub id: u32,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vpns {
    pub entries: Vec<SavedVpn>,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VpnChange {
    /// Inizia il collegamento.
    Connect(u32),
    Disconnect,
    /// Con le sue chiavi.
    Remove(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VpnError {
    Refused(Failure),
    /// Il file è errato, alla riga indicata se riguarda una sola.
    Invalid(Option<u32>),
    /// Non vale più il permesso di un amministratore.
    Expired,
    /// Il servizio non risponde.
    Unavailable,
}

/// File già letto dal servizio, che attende un nome e la conferma.
#[derive(Debug)]
struct Draft {
    summary: Summary,
    name: TextEdit,
    error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct View {
    /// Assente se nella sessione non ci sono VPN.
    vpns: Option<Vpns>,
    /// Riassunto di ogni VPN conservata, nello stesso ordine.
    summaries: Vec<Option<Summary>>,
    read_at: Option<Instant>,
    draft: Option<Draft>,
    /// L'utente sta scegliendo un file.
    pub(crate) is_choosing: bool,
    /// VPN che l'utente deve confermare di voler eliminare.
    removing: Option<u32>,
}

fn reason(failure: Failure) -> &'static str {
    match failure {
        Failure::ServerName => "Il nome del server non si trova. Controlla la rete e riprova.",
        Failure::NoNetwork => "La rete non permette di raggiungere il server.",
        Failure::Port => "La porta indicata dal file è già in uso.",
        Failure::Configuration => "La rete non accetta gli indirizzi di questa VPN.",
        Failure::Locked => "Le chiavi non si possono leggere. Esci e accedi di nuovo.",
        Failure::Name => "Questo nome è già usato, o non è valido",
        Failure::Limit => "Non c'è più spazio: elimina prima un'altra VPN.",
        Failure::NotFound => "Questa VPN non c'è più.",
        Failure::Request => "Adesso non è possibile. Scollega la VPN in uso e riprova.",
        Failure::Denied | Failure::Unavailable => "L'operazione non è riuscita. Riprova.",
    }
}

fn explain(error: VpnError) -> String {
    match error {
        VpnError::Refused(failure) => reason(failure).into(),
        VpnError::Invalid(Some(line)) => {
            format!("Questo file non va bene: c'è un errore alla riga {line}.")
        }
        VpnError::Invalid(None) => {
            "Questo file non va bene: non è una configurazione WireGuard completa.".into()
        }
        VpnError::Expired => "Il permesso è scaduto: riscrivi la password".into(),
        VpnError::Unavailable => "Il servizio della VPN non risponde. Riprova tra poco.".into(),
    }
}

/// Nome proposto, da quello del file.
fn proposed(file: &str) -> String {
    let name = file.rsplit_once('.').map_or(file, |(name, _)| name);
    let mut name = name.replace(char::is_control, "");
    name.truncate(name.floor_char_boundary(MAX_NAME));
    let name = name.trim();
    if is_valid_name(name) {
        name.into()
    } else {
        "VPN".into()
    }
}

/// I primi elementi, e quanti ne mancano.
fn list(values: &[String]) -> String {
    let shown = values.len().min(SHOWN);
    let mut text = values[..shown].join(", ");
    if values.len() > shown {
        text += &format!(" e altri {}", values.len() - shown);
    }
    text
}

fn describe(summary: &Summary) -> Vec<Node> {
    let mut nodes = vec![fact("Server", &summary.server)];
    nodes.push(fact("Indirizzi nella VPN", &list(&summary.addresses)));
    nodes.push(fact(
        "Che cosa passa dalla VPN",
        &if summary.is_exclusive {
            "Tutto il traffico".into()
        } else {
            list(&summary.networks)
        },
    ));
    if !summary.name_servers.is_empty() {
        nodes.push(fact("Server dei nomi", &list(&summary.name_servers)));
    }
    if let Some(seconds) = summary.keepalive {
        let text = format!("Uno ogni {seconds} secondi");
        nodes.push(fact("Messaggi al server", &text));
    }
    if !summary.ignored.is_empty() {
        nodes.push(caption(format!(
            "Il file contiene voci che NOVA OS non applica: {}. Nessun comando viene eseguito.",
            list(&summary.ignored)
        )));
    }
    nodes
}

/// Lo stato e che cosa significa per l'utente.
fn show_state(state: &State, name: Option<&str>) -> Node {
    let name = name.unwrap_or("VPN");
    let (text, details) = match state.phase {
        Phase::Idle => ("Nessuna in uso".into(), None),
        Phase::Searching => (format!("{name}: cerco il server"), None),
        Phase::Connecting => (
            format!("{name}: collegamento in corso"),
            Some("Il traffico della VPN è fermo finché il server non risponde."),
        ),
        Phase::Connected if state.is_exclusive => (
            format!("{name}: collegata"),
            Some("Tutto il traffico passa dalla VPN. Se si interrompe, la rete si ferma."),
        ),
        Phase::Connected => (
            format!("{name}: collegata"),
            Some("Solo le reti di questa VPN passano da qui. Il resto usa la rete normale."),
        ),
        Phase::Silent => (
            format!("{name}: il server non risponde"),
            Some(
                "Il traffico della VPN è fermo, così nulla esce senza protezione. Per usare la rete normale scollegati.",
            ),
        ),
        Phase::Blocked => (
            "Interrotta".into(),
            Some(
                "Il traffico della VPN è fermo, così nulla esce senza protezione. Per usare la rete normale scollegati.",
            ),
        ),
    };
    let mut nodes = vec![heading("VPN in uso"), fact("Stato", &text)];
    if let (Phase::Idle, Some(failure)) = (state.phase, state.failure) {
        nodes.push(Node::row([Node::paragraph(
            format!("{name} non si è collegata. {}", reason(failure)),
            TextRole::Body,
        )]));
    }
    nodes.extend(details.map(caption));
    if state.phase != Phase::Idle {
        nodes.push(Node::row([Node::button(
            DISCONNECT,
            "Scollega",
            ButtonStyle::Primary,
        )]));
    }
    group(nodes)
}

impl Settings {
    pub(crate) fn open_vpn(&mut self) {
        // Una configurazione lasciata a metà non si riprende.
        let is_choosing = self.vpn.is_choosing;
        self.vpn = View {
            is_choosing,
            ..View::default()
        };
        self.read_vpns();
        // Serve a sapere se è un amministratore, e toglie le password scritte altrove.
        self.open_account();
    }

    fn read_vpns(&mut self) -> bool {
        let vpns = self.services.vpns();
        let entries = |vpns: &Option<Vpns>| vpns.as_ref().map(|vpns| vpns.entries.clone());
        if entries(&vpns) != entries(&self.vpn.vpns) {
            let saved = vpns.iter().flat_map(|vpns| &vpns.entries);
            self.vpn.summaries = saved
                .map(|vpn| self.services.describe_vpn(vpn.id))
                .collect();
        }
        let is_new = vpns != self.vpn.vpns;
        self.vpn.vpns = vpns;
        self.vpn.read_at = Some(Instant::now());
        is_new
    }

    fn vpn_name(&self, id: u32) -> Option<&str> {
        let mut entries = self.vpn.vpns.iter().flat_map(|vpns| &vpns.entries);
        let vpn = entries.find(|vpn| vpn.id == id)?;
        Some(&vpn.name)
    }

    pub(crate) fn show_vpn(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let Some(vpns) = &self.vpn.vpns else {
            let is_guest = self.account.user.as_ref().map(|user| user.role) == Some(Role::Guest);
            return vec![caption(if is_guest {
                "Un ospite non può usare le VPN."
            } else {
                "Le VPN non sono disponibili: manca la rete, o il loro servizio non risponde."
            })];
        };
        if let Some(draft) = &self.vpn.draft {
            return self.show_draft(draft, theme);
        }
        let active = vpns.state.active.and_then(|id| self.vpn_name(id));
        let mut nodes = vec![show_state(&vpns.state, active)];
        if !vpns.entries.is_empty() {
            nodes.push(self.show_saved(vpns));
        }
        let mut add = vec![
            heading("Aggiungi una VPN"),
            caption(
                "Serve il file di configurazione WireGuard, con nome che finisce in .conf, che dà il fornitore della \
                 VPN o chi gestisce la rete. Contiene una chiave segreta: qui si conserva cifrata.",
            ),
        ];
        if self.is_administrator() {
            add.push(Node::row([Node::button(
                CHOOSE,
                "Scegli il file",
                ButtonStyle::Secondary,
            )
            .disabled(self.vpn.is_choosing)]));
        } else {
            add.push(caption("Solo un amministratore può aggiungere una VPN."));
        }
        nodes.push(group(add));
        nodes
    }

    pub(crate) fn is_administrator(&self) -> bool {
        let user = self.account.user.as_ref();
        user.is_some_and(|user| user.role == Role::Administrator)
    }

    fn show_saved(&self, vpns: &Vpns) -> Node {
        let mut nodes = vec![heading("Le tue VPN")];
        let is_idle = vpns.state.phase == Phase::Idle;
        // Dopo un'interruzione il servizio non sa quale fosse, ma un nuovo collegamento la riprende.
        let can_connect = is_idle || vpns.state.phase == Phase::Blocked;
        for (index, vpn) in (0..).zip(&vpns.entries) {
            let summary = self.vpn.summaries.get(index as usize);
            let details = match summary.and_then(Option::as_ref) {
                Some(summary) if summary.is_exclusive => {
                    format!("{}, tutto il traffico", summary.server)
                }
                Some(summary) => format!("{}, solo {}", summary.server, list(&summary.networks)),
                None => "Le sue informazioni non si leggono".into(),
            };
            let is_active = !is_idle && vpns.state.active == Some(vpn.id);
            nodes.push(
                Node::row([
                    Node::column([
                        Node::paragraph(vpn.name.as_str(), TextRole::Body),
                        Node::paragraph(details, TextRole::Caption).secondary(),
                    ])
                    .width(Length::Fill),
                    Node::button(CONNECT.item(index), "Collega", ButtonStyle::Secondary)
                        .disabled(!can_connect),
                    Node::button(REMOVE.item(index), "Elimina", ButtonStyle::Secondary)
                        .disabled(is_active),
                ])
                .gap(base::SPACE_2),
            );
            if self.vpn.removing == Some(vpn.id) {
                nodes.push(Node::row([Node::paragraph(
                    format!(
                        "Eliminare {} e le sue chiavi? Per usarla di nuovo servirà il file.",
                        vpn.name
                    ),
                    TextRole::Body,
                )]));
                nodes.push(
                    Node::row([
                        Node::button(CONFIRM, "Elimina la VPN", ButtonStyle::Primary),
                        Node::button(KEEP, "Annulla", ButtonStyle::Secondary),
                        Node::spacer().height(Length::Content),
                    ])
                    .gap(base::SPACE_2),
                );
            }
        }
        group(nodes)
    }

    fn show_draft(&self, draft: &Draft, theme: &ResolvedTheme) -> Vec<Node> {
        let mut nodes = vec![heading("Controlla prima di aggiungere")];
        nodes.extend(describe(&draft.summary));
        nodes.push(caption(if draft.summary.is_exclusive {
            "Chi gestisce il server vedrà con chi comunichi. Aggiungila solo se ti fidi. Nessun collegamento parte da solo."
        } else {
            "Aggiungila solo se ti fidi di chi gestisce il server. Nessun collegamento parte da solo."
        }));
        let name = field(
            VPN_NAME,
            "Nome",
            &draft.name,
            draft.error.clone(),
            theme.text_scale.factor(),
        );
        let mut nodes = vec![group(nodes), name];
        nodes.extend(self.show_unlock(theme, "aggiungere una VPN"));
        nodes.push(
            Node::row([
                Node::button(SAVE, "Aggiungi", ButtonStyle::Primary)
                    .disabled(!self.account.is_unlocked),
                Node::button(CANCEL, "Annulla", ButtonStyle::Secondary),
                Node::spacer().height(Length::Content),
            ])
            .gap(base::SPACE_2),
        );
        nodes
    }

    /// Falso se l'azione non riguarda questa pagina.
    pub(crate) fn act_on_vpn(&mut self, action: &Action) -> bool {
        if self.page != Page::Vpn {
            return false;
        }
        match *action {
            Action::Edit(VPN_NAME, command) => {
                if let Some(draft) = &mut self.vpn.draft
                    && !(matches!(command, EditCommand::Insert(_))
                        && draft.name.text().len() >= MAX_NAME)
                {
                    draft.name.apply(command);
                    draft.error = None;
                }
            }
            Action::Submit(VPN_NAME) | Action::Activate(SAVE) => self.save_vpn(),
            Action::Activate(id) => return self.activate_vpn(id),
            _ => return false,
        }
        true
    }

    fn activate_vpn(&mut self, id: WidgetId) -> bool {
        match id {
            CHOOSE => self.choose_vpn(),
            CANCEL => self.vpn.draft = None,
            DISCONNECT => self.change_vpn(VpnChange::Disconnect),
            KEEP => self.vpn.removing = None,
            CONFIRM => {
                if let Some(id) = self.vpn.removing.take() {
                    self.change_vpn(VpnChange::Remove(id));
                }
            }
            _ => {
                let entries = self.vpn.vpns.iter().flat_map(|vpns| &vpns.entries);
                let mut entries = (0..).zip(entries);
                let found = entries.find_map(|(index, vpn)| {
                    let is_removal = id == REMOVE.item(index);
                    (is_removal || id == CONNECT.item(index)).then_some((is_removal, vpn.id))
                });
                match found {
                    Some((true, id)) => self.vpn.removing = Some(id),
                    Some((false, id)) => self.change_vpn(VpnChange::Connect(id)),
                    None => return false,
                }
            }
        }
        true
    }

    fn change_vpn(&mut self, change: VpnChange) {
        self.vpn.removing = None;
        self.problem = self.services.change_vpn(change).err().map(explain);
        self.read_vpns();
    }

    fn choose_vpn(&mut self) {
        self.problem = None;
        let Some(wanted) = Wanted::new(&["conf"], MAX_CONFIGURATION as u32) else {
            return;
        };
        match self.services.choose_file(&wanted) {
            Ok(()) => self.vpn.is_choosing = true,
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Fa leggere al servizio il file appena scelto. Restituisce vero se l'utente ha deciso.
    fn work_on_chosen_vpn(&mut self) -> bool {
        if !self.vpn.is_choosing {
            return false;
        }
        let Some(chosen) = self.services.chosen_file() else {
            return false;
        };
        self.vpn.is_choosing = false;
        let Some(Chosen { name, mut content }) = chosen else {
            return true;
        };
        // Nel frattempo l'utente può aver cambiato pagina.
        if self.page == Page::Vpn {
            match self.services.prepare_vpn(&content) {
                Ok(summary) => {
                    self.scroll = 0.0;
                    self.vpn.draft = Some(Draft {
                        summary,
                        name: TextEdit::with_text(proposed(&name)),
                        error: None,
                    });
                }
                Err(error) => self.problem = Some(explain(error)),
            }
        }
        // Contiene la chiave segreta.
        content.fill(0);
        black_box(&content);
        true
    }

    fn save_vpn(&mut self) {
        let Some(draft) = &mut self.vpn.draft else {
            return;
        };
        if !self.account.is_unlocked {
            return;
        }
        let name = draft.name.text().trim().to_owned();
        if !is_valid_name(&name) {
            draft.error = Some("Scrivi un nome, di 64 caratteri al massimo".into());
            return;
        }
        match self.services.add_vpn(&name) {
            Ok(()) => {
                self.vpn.draft = None;
                self.problem = None;
                self.scroll = 0.0;
                self.read_vpns();
            }
            Err(VpnError::Refused(Failure::Name)) => {
                draft.error = Some(reason(Failure::Name).into());
            }
            Err(VpnError::Expired) => self.lock_again(),
            // Il servizio è ripartito, e non ha più ciò che aveva letto.
            Err(VpnError::Unavailable | VpnError::Refused(Failure::Request)) => {
                self.vpn.draft = None;
                self.problem = Some("La VPN non è stata aggiunta. Scegli di nuovo il file.".into());
            }
            Err(error) => self.problem = Some(explain(error)),
        }
    }

    /// Quanto manca alla prossima lettura, se la pagina è aperta.
    pub(crate) fn vpn_pause(&self) -> Option<Duration> {
        let read_at = self.vpn.read_at?;
        let phase = self.vpn.vpns.as_ref().map(|vpns| vpns.state.phase);
        let refresh = match phase {
            Some(Phase::Searching | Phase::Connecting) => BUSY_REFRESH,
            _ => REFRESH,
        };
        (self.page == Page::Vpn).then(|| refresh.saturating_sub(read_at.elapsed()))
    }

    pub(crate) fn work_on_vpn(&mut self) -> bool {
        let is_chosen = self.work_on_chosen_vpn();
        let is_due = self.vpn_pause().is_some_and(|pause| pause.is_zero());
        (is_due && self.read_vpns()) || is_chosen
    }
}
