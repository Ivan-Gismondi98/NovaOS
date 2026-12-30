//! Pagina del Wi-Fi: rete in uso, reti vicine, scelta con la password e reti conservate.

use std::time::{Duration, Instant};

use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, TextEdit, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};
use nova_wifi_protocol::{Failure, MAX_PASSPHRASE, MAX_SSID, Name, Phase, Security};

use crate::account::{Role, field};
use crate::pages::{caption, fact, group, heading};
use crate::{Page, Settings};

const SEARCH: WidgetId = WidgetId::new("cerca-wifi");
const DISCONNECT: WidgetId = WidgetId::new("scollega-wifi");
const CONNECT: WidgetId = WidgetId::new("collega-wifi");
const OTHER: WidgetId = WidgetId::new("altra-wifi");
const FORGET: WidgetId = WidgetId::new("dimentica-wifi");
/// Presentarsi a una rete conservata con l'indirizzo della scheda.
const CARD_ADDRESS: WidgetId = WidgetId::new("indirizzo-wifi");
/// Nome di una rete nascosta.
const WIFI_NAME: WidgetId = WidgetId::new("nome-wifi");
const WIFI_PASSWORD: WidgetId = WidgetId::new("password-wifi");
const JOIN: WidgetId = WidgetId::new("entra-wifi");
const CANCEL: WidgetId = WidgetId::new("annulla-wifi");
/// Ogni quanto si rilegge lo stato mentre la pagina è aperta.
const REFRESH: Duration = Duration::from_secs(2);
/// Lo stesso durante una ricerca o un collegamento.
const BUSY_REFRESH: Duration = Duration::from_millis(300);
/// Segnale in dBm da cui una rete è vicina, o abbastanza vicina.
const STRONG: i8 = -60;
const FAIR: i8 = -75;
/// Caratteri che ogni password di una rete deve avere, almeno.
const MIN_PASSWORD: usize = 8;

/// Una rete trovata nell'ultima ricerca.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NearNetwork {
    /// Vuoto se la rete è nascosta. Può non essere testo.
    pub ssid: Vec<u8>,
    pub signal: i8,
    pub security: Security,
}

/// Una rete con una password conservata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedNetwork {
    pub ssid: Vec<u8>,
    /// Indirizzo con cui il computer si presenta, se è già stato scelto e la scheda c'è.
    pub address: Option<[u8; 6]>,
    /// È quello della scheda, uguale in tutte le reti che lo usano.
    pub is_card: bool,
}

/// Ciò che si sa del Wi-Fi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wifi {
    pub phase: Phase,
    /// Perché l'ultimo collegamento non è riuscito, o perché non c'è altro da mostrare.
    pub failure: Option<Failure>,
    pub is_searching: bool,
    /// Rete scelta; vuoto se non c'è.
    pub ssid: Vec<u8>,
    /// Dal segnale più forte.
    pub networks: Vec<NearNetwork>,
    pub saved: Vec<SavedNetwork>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WifiChange<'a> {
    /// Cerca le reti vicine.
    Search,
    Connect {
        ssid: &'a [u8],
        /// Assente se la rete è aperta.
        password: Option<&'a str>,
        is_hidden: bool,
    },
    /// Con la password conservata.
    ConnectSaved(&'a [u8]),
    Disconnect,
    /// Elimina la password conservata.
    Forget(&'a [u8]),
    /// Si presenta a una rete conservata con l'indirizzo della scheda, o con uno solo per lei.
    ChooseAddress {
        ssid: &'a [u8],
        is_card: bool,
    },
}

/// La rete che l'utente sta scegliendo.
#[derive(Debug)]
struct Draft {
    /// Vuoto se è nascosta: il nome lo scrive l'utente.
    ssid: Vec<u8>,
    name: TextEdit,
    password: TextEdit,
    is_open: bool,
    error: Option<(WidgetId, &'static str)>,
}

#[derive(Debug, Default)]
pub(crate) struct View {
    /// Assente se la sessione non può usare il Wi-Fi.
    wifi: Option<Wifi>,
    read_at: Option<Instant>,
    draft: Option<Draft>,
    /// L'ultima rete scelta: se non funziona il servizio non dice più quale fosse.
    last: Vec<u8>,
}

fn show(ssid: &[u8]) -> String {
    Name(ssid).to_string()
}

/// Come lo scrivono i router.
fn show_address(address: [u8; 6]) -> String {
    address.map(|byte| format!("{byte:02X}")).join(":")
}

fn reason(failure: Failure) -> &'static str {
    match failure {
        Failure::NotFound => "La rete non è nelle vicinanze.",
        Failure::Security => "La rete usa una protezione diversa da quella attesa.",
        Failure::Passphrase => "La password di una rete ha da 8 a 63 caratteri.",
        Failure::WrongPassphrase => "La password non è quella giusta.",
        Failure::Silence => "La rete non risponde. Avvicinati e riprova.",
        Failure::Rejected | Failure::Closed => "La rete non accetta questo computer.",
        Failure::Tampered => {
            "Gli annunci della rete sono stati alterati: qualcuno potrebbe imitarla."
        }
        Failure::NotSaved => "La password conservata non si legge. Scrivila di nuovo.",
        Failure::NoRadio => "La scheda Wi-Fi non è pronta.",
        Failure::Request | Failure::Denied => "L'operazione non è riuscita. Riprova.",
    }
}

fn protection(security: Security) -> &'static str {
    match security {
        Security::Open => "Aperta, senza password",
        Security::Wpa2 => "Protetta con WPA2",
        Security::Wpa3 => "Protetta con WPA3",
        Security::Obsolete => "Protezione superata: non si può usare",
        Security::Enterprise => "Chiede un nome utente: non si può ancora usare",
        Security::Unknown => "Protezione sconosciuta: non si può usare",
    }
}

fn strength(signal: i8) -> &'static str {
    match signal {
        STRONG.. => "segnale forte",
        FAIR.. => "segnale medio",
        _ => "segnale debole",
    }
}

fn line(name: &str, details: String, button: Option<Node>) -> Node {
    let text = Node::column([
        Node::paragraph(name, TextRole::Body),
        Node::paragraph(details, TextRole::Caption).secondary(),
    ]);
    let mut nodes = vec![text.width(Length::Fill)];
    nodes.extend(button);
    Node::row(nodes).gap(base::SPACE_2)
}

impl Wifi {
    fn is_busy(&self) -> bool {
        self.is_searching || matches!(self.phase, Phase::Searching | Phase::Joining)
    }

    fn is_saved(&self, ssid: &[u8]) -> bool {
        self.saved.iter().any(|saved| saved.ssid == ssid)
    }

    fn show_state(&self, last: &[u8]) -> Node {
        let name = show(&self.ssid);
        let (text, details) = match self.phase {
            Phase::Idle => ("Nessuna rete in uso".into(), None),
            Phase::Searching => (format!("{name}: cerco la rete"), None),
            Phase::Joining => (format!("{name}: collegamento in corso"), None),
            Phase::Connected => (format!("{name}: collegata"), None),
            Phase::Waiting => (
                format!("{name}: la rete non si sente"),
                Some("Il computer la cerca da solo e si ricollega appena torna."),
            ),
        };
        let mut nodes = vec![heading("Rete in uso"), fact("Stato", &text)];
        if let (Phase::Idle, Some(failure)) = (self.phase, self.failure) {
            let text = if last.is_empty() {
                reason(failure).into()
            } else {
                format!(
                    "{}: collegamento non riuscito. {}",
                    show(last),
                    reason(failure)
                )
            };
            nodes.push(Node::row([Node::paragraph(text, TextRole::Body)]));
        }
        nodes.extend(details.map(caption));
        if self.phase != Phase::Idle {
            nodes.push(Node::row([Node::button(
                DISCONNECT,
                "Scollega",
                ButtonStyle::Secondary,
            )]));
        }
        group(nodes)
    }

    fn show_near(&self) -> Node {
        let mut nodes = vec![heading("Reti vicine")];
        let mut hidden = 0;
        for (index, network) in (0..).zip(&self.networks) {
            if network.ssid.is_empty() {
                hidden += 1;
                continue;
            }
            let can_join = matches!(
                network.security,
                Security::Open | Security::Wpa2 | Security::Wpa3
            );
            let is_used = self.phase != Phase::Idle && self.ssid == network.ssid;
            let details = format!(
                "{}, {}",
                protection(network.security),
                strength(network.signal)
            );
            let button = Node::button(CONNECT.item(index), "Collega", ButtonStyle::Secondary);
            let button = can_join.then(|| button.disabled(is_used));
            nodes.push(line(&show(&network.ssid), details, button));
        }
        if self.networks.len() == hidden {
            nodes.push(caption(if self.is_searching {
                "Cerco le reti…"
            } else {
                "Non si sente nessuna rete."
            }));
        }
        nodes.extend(match hidden {
            0 => None,
            1 => Some(caption("C'è anche una rete che nasconde il proprio nome.")),
            _ => Some(caption(format!(
                "Ci sono anche {hidden} reti che nascondono il proprio nome."
            ))),
        });
        let label = if self.is_searching {
            "Ricerca in corso"
        } else {
            "Cerca di nuovo"
        };
        nodes.push(
            Node::row([
                Node::button(SEARCH, label, ButtonStyle::Secondary).disabled(self.is_searching),
                Node::button(OTHER, "Rete nascosta", ButtonStyle::Secondary),
                Node::spacer().height(Length::Content),
            ])
            .gap(base::SPACE_2),
        );
        group(nodes)
    }

    fn show_saved(&self) -> Option<Node> {
        if self.saved.is_empty() {
            return None;
        }
        let mut nodes = vec![
            heading("Reti conservate"),
            caption(
                "Dopo il tuo accesso il computer si collega da solo a queste reti. Le password sono cifrate, e solo tu \
                 puoi usarle.",
            ),
            caption(
                "In ogni rete il computer usa un indirizzo diverso, così chi ne gestisce più d'una non lo riconosce. \
                 Se una rete ammette solo i computer in un elenco, aggiungi l'indirizzo che vedi qui, oppure usa \
                 quello della scheda.",
            ),
        ];
        for (index, saved) in (0..).zip(&self.saved) {
            let name = show(&saved.ssid);
            let details = match saved.address {
                Some(address) => format!("Indirizzo {}", show_address(address)),
                None => "Indirizzo non ancora scelto".into(),
            };
            let forget = Node::button(FORGET.item(index), "Dimentica", ButtonStyle::Secondary);
            nodes.push(line(&name, details, Some(forget)));
            let label = format!("Usa l'indirizzo della scheda per {name}");
            nodes.push(Node::switch(CARD_ADDRESS.item(index), label, saved.is_card));
        }
        Some(group(nodes))
    }
}

impl Draft {
    fn new(ssid: Vec<u8>, is_open: bool) -> Self {
        Self {
            ssid,
            name: TextEdit::default(),
            password: TextEdit::secret(),
            is_open,
            error: None,
        }
    }

    fn error(&self, id: WidgetId) -> Option<String> {
        let (wrong, text) = self.error?;
        (wrong == id).then(|| text.into())
    }

    fn show(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let scale = theme.text_scale.factor();
        let mut nodes = Vec::new();
        if self.ssid.is_empty() {
            nodes.push(heading("Collega a una rete nascosta"));
            nodes.push(caption(
                "Per trovarla il computer la chiama per nome, e chi è vicino può accorgersene.",
            ));
            nodes.push(field(
                WIFI_NAME,
                "Nome della rete",
                &self.name,
                self.error(WIFI_NAME),
                scale,
            ));
        } else {
            nodes.push(heading(&format!("Collega a {}", show(&self.ssid))));
        }
        if self.is_open {
            nodes.push(caption(
                "Questa rete non ha una password: chi è vicino può leggere ciò che non è cifrato in altro modo, e \
                 imitarla. Il computer non vi tornerà da solo.",
            ));
        } else {
            nodes.push(field(
                WIFI_PASSWORD,
                "Password della rete",
                &self.password,
                self.error(WIFI_PASSWORD),
                scale,
            ));
            nodes.push(caption(
                "Se la rete la accetta, la password si conserva cifrata.",
            ));
        }
        nodes.push(
            Node::row([
                Node::button(JOIN, "Collega", ButtonStyle::Primary),
                Node::button(CANCEL, "Annulla", ButtonStyle::Secondary),
                Node::spacer().height(Length::Content),
            ])
            .gap(base::SPACE_2),
        );
        vec![group(nodes)]
    }
}

impl Settings {
    pub(crate) fn open_wifi(&mut self) {
        self.wifi = View::default();
        // Serve a sapere se è un ospite, e toglie le password scritte altrove.
        self.open_account();
        self.read_wifi();
        if self
            .wifi
            .wifi
            .as_ref()
            .is_some_and(|it| it.failure != Some(Failure::NoRadio))
        {
            self.change_wifi(WifiChange::Search);
        }
    }

    fn read_wifi(&mut self) -> bool {
        let wifi = self.services.wifi();
        let is_new = wifi != self.wifi.wifi;
        if let Some(wifi) = wifi.as_ref().filter(|wifi| !wifi.ssid.is_empty()) {
            self.wifi.last.clone_from(&wifi.ssid);
        }
        self.wifi.wifi = wifi;
        self.wifi.read_at = Some(Instant::now());
        is_new
    }

    pub(crate) fn show_wifi(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let Some(wifi) = &self.wifi.wifi else {
            let is_guest = self.account.user.as_ref().map(|user| user.role) == Some(Role::Guest);
            return vec![caption(if is_guest {
                "Un ospite non può scegliere la rete Wi-Fi: vale per tutto il computer."
            } else {
                "Non c'è una scheda Wi-Fi utilizzabile."
            })];
        };
        if let Some(draft) = &self.wifi.draft {
            return draft.show(theme);
        }
        let mut nodes = if wifi.failure == Some(Failure::NoRadio) {
            vec![caption(reason(Failure::NoRadio))]
        } else {
            vec![wifi.show_state(&self.wifi.last), wifi.show_near()]
        };
        nodes.extend(wifi.show_saved());
        nodes
    }

    /// Falso se l'azione non riguarda questa pagina.
    pub(crate) fn act_on_wifi(&mut self, action: &Action) -> bool {
        if self.page != Page::Wifi {
            return false;
        }
        match *action {
            Action::Edit(id @ (WIFI_NAME | WIFI_PASSWORD), command) => {
                if let Some(draft) = &mut self.wifi.draft {
                    let (edit, limit) = if id == WIFI_NAME {
                        (&mut draft.name, MAX_SSID)
                    } else {
                        (&mut draft.password, MAX_PASSPHRASE)
                    };
                    if !(matches!(command, EditCommand::Insert(_)) && edit.text().len() >= limit) {
                        edit.apply(command);
                        draft.error = None;
                    }
                }
            }
            Action::Submit(WIFI_NAME | WIFI_PASSWORD) | Action::Activate(JOIN) => self.join(),
            Action::Activate(id) => return self.activate_wifi(id),
            _ => return false,
        }
        true
    }

    fn activate_wifi(&mut self, id: WidgetId) -> bool {
        match id {
            SEARCH => self.change_wifi(WifiChange::Search),
            DISCONNECT => self.change_wifi(WifiChange::Disconnect),
            OTHER => self.wifi.draft = Some(Draft::new(Vec::new(), false)),
            CANCEL => self.wifi.draft = None,
            _ => {
                let Some(wifi) = &self.wifi.wifi else {
                    return false;
                };
                let mut near = (0..).zip(&wifi.networks);
                let mut saved = (0..).zip(&wifi.saved);
                if let Some((_, network)) = near.find(|(index, _)| id == CONNECT.item(*index)) {
                    let ssid = network.ssid.clone();
                    // Con lo stesso nome di una conservata, una rete aperta è un'altra.
                    if network.security != Security::Open && wifi.is_saved(&ssid) {
                        self.change_wifi(WifiChange::ConnectSaved(&ssid));
                    } else {
                        self.problem = None;
                        let is_open = network.security == Security::Open;
                        self.wifi.draft = Some(Draft::new(ssid, is_open));
                        self.scroll = 0.0;
                    }
                } else if let Some((index, network)) = saved.find(|(index, _)| {
                    [FORGET, CARD_ADDRESS]
                        .map(|it| it.item(*index))
                        .contains(&id)
                }) {
                    let network = network.clone();
                    let ssid = &network.ssid;
                    self.change_wifi(if id == FORGET.item(index) {
                        WifiChange::Forget(ssid)
                    } else {
                        WifiChange::ChooseAddress {
                            ssid,
                            is_card: !network.is_card,
                        }
                    });
                } else {
                    return false;
                }
            }
        }
        true
    }

    fn change_wifi(&mut self, change: WifiChange<'_>) {
        if let WifiChange::ConnectSaved(ssid) | WifiChange::Connect { ssid, .. } = change {
            self.wifi.last = ssid.into();
        }
        let result = self.services.change_wifi(change);
        self.problem = result.err().map(|failure| reason(failure).into());
        self.read_wifi();
    }

    fn join(&mut self) {
        let Some(draft) = &mut self.wifi.draft else {
            return;
        };
        let is_hidden = draft.ssid.is_empty();
        let ssid = if is_hidden {
            draft.name.text().as_bytes().to_vec()
        } else {
            draft.ssid.clone()
        };
        if !(1..=MAX_SSID).contains(&ssid.len()) {
            draft.error = Some((WIFI_NAME, "Scrivi il nome della rete"));
            return;
        }
        let length = draft.password.text().len();
        if !draft.is_open && !(MIN_PASSWORD..=MAX_PASSPHRASE).contains(&length) {
            draft.error = Some((WIFI_PASSWORD, reason(Failure::Passphrase)));
            return;
        }
        let Some(draft) = self.wifi.draft.take() else {
            return;
        };
        self.scroll = 0.0;
        self.change_wifi(WifiChange::Connect {
            ssid: &ssid,
            password: (!draft.is_open).then(|| draft.password.text()),
            is_hidden,
        });
    }

    /// Quanto manca alla prossima lettura, se la pagina è aperta.
    pub(crate) fn wifi_pause(&self) -> Option<Duration> {
        let read_at = self.wifi.read_at?;
        let is_busy = self.wifi.wifi.as_ref().is_some_and(Wifi::is_busy);
        let refresh = if is_busy { BUSY_REFRESH } else { REFRESH };
        (self.page == Page::Wifi).then(|| refresh.saturating_sub(read_at.elapsed()))
    }

    pub(crate) fn work_on_wifi(&mut self) -> bool {
        let is_due = self.wifi_pause().is_some_and(|pause| pause.is_zero());
        is_due && self.read_wifi()
    }
}
