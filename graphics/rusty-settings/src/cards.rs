//! Pagina delle schede che si collegano a computer acceso: quelle da autorizzare, quelle in uso e quelle ricordate.

use nova_device_access_protocol::{Card, Failure, Function, Kind, Known, State, kinds};
use nova_ui::core::{Action, ButtonStyle, Length, Node, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::account::Role;
use crate::pages::{caption, group, heading};
use crate::{Page, Settings};

/// Con il numero della scelta: tre per ogni scheda.
const CHOICE: WidgetId = WidgetId::new("scelta-scheda");
const DECIDE: WidgetId = WidgetId::new("conferma-scheda");
const RECONSIDER: WidgetId = WidgetId::new("ripensa-scheda");
const REVOKE: WidgetId = WidgetId::new("revoca-scheda");
const FORGET: WidgetId = WidgetId::new("dimentica-scheda");
const CONFIRM: WidgetId = WidgetId::new("conferma-revoca");
const KEEP: WidgetId = WidgetId::new("tieni-scheda");
const STOP: WidgetId = WidgetId::new("ferma-scheda");

/// Schede collegate, dalla prima arrivata, e quelle con un'autorizzazione permanente.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardList {
    pub connected: Vec<Card>,
    pub known: Vec<Known>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardChange {
    Allow {
        card: u32,
        is_permanent: bool,
    },
    Refuse(u32),
    /// Toglie l'autorizzazione a una scheda collegata.
    Revoke(u32),
    /// Ferma una scheda che non finisce di chiudersi: si perde ciò che non ha ancora scritto.
    Stop(u32),
    /// Toglie l'autorizzazione a una scheda che non è collegata, dal numero di serie.
    Forget(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardError {
    Refused(Failure),
    /// Non vale più il permesso di un amministratore.
    Expired,
    Unavailable,
}

/// Che cosa fare di una scheda ferma.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Choice {
    #[default]
    Refuse,
    Once,
    Always,
}

const CHOICES: [(Choice, &str); 3] = [
    (Choice::Refuse, "Non autorizzare"),
    (Choice::Once, "Solo questa volta"),
    (Choice::Always, "Autorizza sempre"),
];

/// Autorizzazione che l'utente deve confermare di voler togliere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Removal {
    Card(u32),
    Serial(u64),
}

#[derive(Debug, Default)]
pub(crate) struct View {
    /// Assente se la sessione non può usare le schede.
    list: Option<CardList>,
    /// Scelte non ancora confermate, per numero della scheda. Senza una scelta vale la prima.
    choices: Vec<(u32, Choice)>,
    /// Scheda ferma per cui l'utente vuole cambiare idea.
    reconsidered: Option<u32>,
    removing: Option<Removal>,
}

impl View {
    fn choice(&self, card: u32) -> Choice {
        let mut choices = self.choices.iter();
        let choice = choices.find(|(id, _)| *id == card);
        choice.map(|(_, choice)| *choice).unwrap_or_default()
    }

    fn is_undecided(&self, card: &Card) -> bool {
        card.state == State::Waiting
            || (card.state == State::Refused && self.reconsidered == Some(card.id))
    }

    fn connected(&self) -> &[Card] {
        self.list.as_ref().map_or(&[], |list| &list.connected)
    }

    /// Schede ricordate che adesso non sono collegate.
    fn away(&self) -> Vec<Known> {
        let Some(list) = &self.list else {
            return Vec::new();
        };
        let mut away = list.known.clone();
        for card in list.connected.iter().filter(|card| card.is_known) {
            // Il numero di serie di una scheda collegata non si conosce, ma i suoi dispositivi sì.
            if let Some(index) = away
                .iter()
                .position(|known| known.functions == card.functions)
            {
                away.remove(index);
            }
        }
        away
    }
}

fn explain(error: CardError) -> &'static str {
    match error {
        CardError::Refused(Failure::NotFound) => "La scheda non c'è più.",
        CardError::Refused(Failure::Locked) => "Sblocca lo schermo e riprova.",
        CardError::Refused(Failure::NotIsolated) => {
            "Questo computer non può limitare la memoria che la scheda raggiungerebbe."
        }
        CardError::Refused(Failure::NoSerial) => {
            "La scheda non si può riconoscere: si può autorizzare solo per questa volta."
        }
        CardError::Refused(Failure::System) => "Contiene il disco del sistema.",
        CardError::Refused(Failure::NotSaved) => {
            "L'elenco delle schede ricordate non si può scrivere. Libera spazio sul disco, poi riprova."
        }
        CardError::Refused(Failure::State) => "Nel frattempo la scheda è cambiata: controlla.",
        CardError::Refused(Failure::Request | Failure::Denied | Failure::Limit)
        | CardError::Unavailable => "L'operazione non è riuscita. Riprova.",
        CardError::Expired => "Il permesso è scaduto: riscrivi la password",
    }
}

const fn ability(kind: Kind) -> &'static str {
    match kind {
        Kind::Disk => "I suoi file compariranno in RustyFiles.",
        Kind::Network => "Potrà collegare il computer a una rete.",
        Kind::Graphics => "Potrà mostrare immagini su uno schermo.",
        Kind::Sound => "Potrà riprodurre e registrare suoni.",
        Kind::Usb => "Funzionerà anche ciò che vi è collegato, comprese tastiere e chiavette.",
        Kind::Other => "NOVA OS non sa ancora usarlo.",
    }
}

type Functions = [Option<Function>; nova_device_access_protocol::MAX_FUNCTIONS];

/// Per esempio `Disco, porte USB`.
fn title(functions: &Functions) -> String {
    let names: Vec<_> = kinds(functions).map(Kind::name).collect();
    let mut title = names.join(", ");
    if let Some(first) = title.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    title
}

/// Ciò che la scheda dichiara di essere.
fn identity(functions: &Functions) -> String {
    let first = functions.iter().flatten().next();
    first.map_or_else(String::new, |function| {
        format!(
            "Produttore {:04x}, modello {:04x}",
            function.vendor, function.model
        )
    })
}

/// Nome, una riga di dettagli e un pulsante.
fn row(functions: &Functions, details: &str, button: Option<Node>) -> Node {
    let icon = Node::icon("card", 20.0);
    let text = Node::column([
        Node::paragraph(title(functions), TextRole::Body),
        Node::paragraph(
            format!("{}. {details}", identity(functions)),
            TextRole::Caption,
        )
        .secondary(),
    ])
    .width(Length::Fill);
    let mut nodes = vec![icon, text];
    nodes.extend(button);
    Node::row(nodes).gap(base::SPACE_2)
}

impl Settings {
    pub(crate) fn open_cards(&mut self) {
        self.cards = View::default();
        self.read_cards();
        // Serve a sapere se è un amministratore, e toglie le password scritte altrove.
        self.open_account();
    }

    fn read_cards(&mut self) -> bool {
        let list = self.services.cards();
        let is_new = list != self.cards.list;
        self.cards.list = list;
        let view = &mut self.cards;
        let connected = view.list.iter().flat_map(|list| &list.connected);
        let present: Vec<_> = connected.map(|card| (card.id, card.state)).collect();
        view.choices
            .retain(|(id, _)| present.iter().any(|(card, _)| card == id));
        // La scheda può essere stata tolta mentre l'utente decideva.
        if let Some(Removal::Card(id)) = view.removing
            && !present.contains(&(id, State::Allowed))
        {
            view.removing = None;
        }
        is_new
    }

    pub(crate) fn show_cards(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let mut nodes = vec![caption(
            "Una scheda collegata a computer acceso resta ferma finché un amministratore non la autorizza. Il nome lo \
             dichiara la scheda, e non è una prova: autorizza solo ciò che hai collegato tu.",
        )];
        let Some(list) = &self.cards.list else {
            let is_guest = self.account.user.as_ref().map(|user| user.role) == Some(Role::Guest);
            nodes.push(caption(if is_guest {
                "Un ospite non può autorizzare le schede."
            } else {
                "L'elenco delle schede non è disponibile."
            }));
            return nodes;
        };
        let away = self.cards.away();
        if list.connected.is_empty() && away.is_empty() {
            nodes.push(caption("Nessuna scheda collegata o ricordata."));
            return nodes;
        }
        let cards = (0..).zip(&list.connected);
        nodes.extend(
            cards
                .clone()
                .filter(|(_, card)| self.cards.is_undecided(card))
                .map(|(index, card)| self.show_undecided(index, card)),
        );
        // Una scheda che non si può isolare non ha niente da decidere.
        let is_changeable = |card: &Card| card.state != State::NotIsolated && !card.is_system;
        if !away.is_empty() || list.connected.iter().any(is_changeable) {
            nodes.extend(self.show_unlock(theme, "autorizzare una scheda o revocarla"));
        }
        let mut used = Vec::new();
        let mut stopped = Vec::new();
        for (index, card) in cards.filter(|(_, card)| !self.cards.is_undecided(card)) {
            match card.state {
                State::Allowed | State::Closing | State::Stuck => {
                    used.extend(self.show_used(index, card));
                }
                State::Refused => {
                    let button = Node::button(
                        RECONSIDER.item(index),
                        "Cambia scelta",
                        ButtonStyle::Secondary,
                    )
                    .disabled(!self.is_administrator());
                    stopped.push(row(&card.functions, "Non autorizzata", Some(button)));
                }
                State::NotIsolated | State::Waiting => {
                    let details = "Questo computer non può limitare la memoria che raggiungerebbe, quindi non si può \
                                   autorizzare. Controlla che nel firmware sia attivo VT-d o AMD-Vi.";
                    stopped.push(row(&card.functions, details, None));
                }
            }
        }
        for (title, mut rows) in [("In uso", used), ("Ferme", stopped)] {
            if !rows.is_empty() {
                rows.insert(0, heading(title));
                nodes.push(group(rows));
            }
        }
        if !away.is_empty() {
            let mut rows = vec![heading("Ricordate, non collegate")];
            for (index, known) in (0..).zip(&away) {
                rows.extend(self.show_away(index, known));
            }
            nodes.push(group(rows));
        }
        nodes
    }

    fn show_undecided(&self, index: u32, card: &Card) -> Node {
        let mut nodes = vec![
            heading("Scheda da autorizzare"),
            row(
                &card.functions,
                "Adesso è ferma e non raggiunge i tuoi dati.",
                None,
            ),
        ];
        nodes.extend(kinds(&card.functions).map(|kind| caption(ability(kind))));
        if !self.is_administrator() {
            return group(nodes);
        }
        let chosen = self.cards.choice(card.id);
        nodes.extend((0..).zip(CHOICES).map(|(number, (choice, name))| {
            Node::radio(
                CHOICE.item(index * CHOICES.len() as u32 + number),
                name,
                choice == chosen,
            )
            .disabled(choice == Choice::Always && !card.has_serial)
        }));
        if !card.has_serial {
            nodes.push(caption(
                "Non ha un numero di serie che la distingua, quindi non si può ricordare.",
            ));
        }
        let is_ready = chosen == Choice::Refuse || self.account.is_unlocked;
        nodes.push(Node::row([
            Node::button(DECIDE.item(index), "Conferma", ButtonStyle::Primary).disabled(!is_ready),
            Node::spacer().height(Length::Content),
        ]));
        group(nodes)
    }

    fn show_used(&self, index: u32, card: &Card) -> Vec<Node> {
        let details = match card.state {
            State::Closing => "Si sta chiudendo: non toglierla ancora.",
            State::Stuck => "Un disco non ha finito di scrivere. Se puoi, attendi.",
            _ if card.is_system => "Contiene il disco del sistema: non si può fermare.",
            _ if card.is_known => "Autorizzata sempre.",
            _ => "Autorizzata finché resta collegata.",
        };
        let can_revoke = card.state == State::Allowed && !card.is_system;
        let button = can_revoke.then(|| {
            Node::button(REVOKE.item(index), "Revoca", ButtonStyle::Secondary)
                .disabled(!self.account.is_unlocked)
        });
        let mut nodes = vec![row(&card.functions, details, button)];
        if card.state == State::Stuck {
            nodes.push(caption(
                "Se la fermi adesso, le modifiche non ancora scritte sul disco si perdono.",
            ));
            nodes.push(Node::row([
                Node::button(STOP.item(index), "Ferma lo stesso", ButtonStyle::Secondary)
                    .disabled(!self.is_administrator()),
                Node::spacer().height(Length::Content),
            ]));
        }
        if self.cards.removing == Some(Removal::Card(card.id)) {
            nodes.extend(confirmation(
                "Revocare l'autorizzazione? La scheda si ferma subito, e chi la sta usando riceve un errore. I suoi \
                 dischi vengono prima chiusi.",
            ));
        }
        nodes
    }

    fn show_away(&self, index: u32, known: &Known) -> Vec<Node> {
        let details = if known.added == 0 {
            "Autorizzata sempre.".into()
        } else {
            format!("Autorizzata il {}.", self.written_day(known.added))
        };
        let button = Node::button(FORGET.item(index), "Revoca", ButtonStyle::Secondary)
            .disabled(!self.account.is_unlocked);
        let mut nodes = vec![row(&known.functions, &details, Some(button))];
        if self.cards.removing == Some(Removal::Serial(known.serial)) {
            nodes.extend(confirmation(
                "Revocare l'autorizzazione? Quando la ricolleghi, resterà ferma finché non decidi di nuovo.",
            ));
        }
        nodes
    }

    /// Falso se l'azione non riguarda questa pagina.
    pub(crate) fn act_on_cards(&mut self, action: &Action) -> bool {
        let Action::Activate(id) = *action else {
            return false;
        };
        if self.page != Page::Cards {
            return false;
        }
        match id {
            KEEP => {
                self.cards.removing = None;
                return true;
            }
            CONFIRM => {
                match self.cards.removing.take() {
                    Some(Removal::Card(card)) => self.change_cards(CardChange::Revoke(card)),
                    Some(Removal::Serial(serial)) => self.change_cards(CardChange::Forget(serial)),
                    None => {}
                }
                return true;
            }
            _ => {}
        }
        let away = (0..).zip(self.cards.away());
        let forgotten = away
            .into_iter()
            .find(|(index, _)| id == FORGET.item(*index));
        if let Some((_, known)) = forgotten {
            self.cards.removing = Some(Removal::Serial(known.serial));
            return true;
        }
        let cards = (0..).zip(self.cards.connected().to_vec());
        for (index, card) in cards {
            let first = index * CHOICES.len() as u32;
            let choice = (first..)
                .zip(CHOICES)
                .find(|(number, _)| id == CHOICE.item(*number));
            if let Some((_, (choice, _))) = choice {
                self.cards.choices.retain(|(other, _)| *other != card.id);
                self.cards.choices.push((card.id, choice));
            } else if id == DECIDE.item(index) {
                self.decide(&card);
            } else if id == RECONSIDER.item(index) {
                self.cards.reconsidered = Some(card.id);
                self.scroll = 0.0;
            } else if id == REVOKE.item(index) {
                self.cards.removing = Some(Removal::Card(card.id));
            } else if id == STOP.item(index) {
                self.change_cards(CardChange::Stop(card.id));
            } else {
                continue;
            }
            return true;
        }
        false
    }

    fn decide(&mut self, card: &Card) {
        let is_permanent = match self.cards.choice(card.id) {
            // Resta ferma: non c'è niente da chiedere al sistema.
            Choice::Refuse if card.state == State::Refused => {
                self.cards.reconsidered = None;
                return;
            }
            Choice::Refuse => return self.change_cards(CardChange::Refuse(card.id)),
            Choice::Once => false,
            Choice::Always => true,
        };
        if self.account.is_unlocked {
            self.change_cards(CardChange::Allow {
                card: card.id,
                is_permanent,
            });
        }
    }

    fn change_cards(&mut self, change: CardChange) {
        self.problem = None;
        match self.services.change_cards(change) {
            Ok(()) => self.cards.reconsidered = None,
            Err(CardError::Expired) => self.lock_again(),
            Err(error) => self.problem = Some(explain(error).into()),
        }
        self.read_cards();
    }

    /// L'avviso di un cambiamento finisce con l'attesa: non si può chiedere se c'è stato, si rilegge l'elenco.
    pub(crate) fn work_on_cards(&mut self) -> bool {
        self.page == Page::Cards && self.read_cards()
    }
}

fn confirmation(question: &str) -> [Node; 2] {
    [
        Node::row([Node::paragraph(question, TextRole::Body)]),
        Node::row([
            Node::button(CONFIRM, "Revoca l'autorizzazione", ButtonStyle::Primary),
            Node::button(KEEP, "Annulla", ButtonStyle::Secondary),
            Node::spacer().height(Length::Content),
        ])
        .gap(base::SPACE_2),
    ]
}
