//! Aspetto dell'installazione: un pannello al centro dello schermo.

use nova_install_plan::Mode;
use nova_ui::core::{
    Align, ButtonStyle, Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId,
};
use nova_ui::size;
use nova_ui::theme::{ResolvedTheme, base};

use crate::setup::{BORDER, Drive, Failure, Screen, Setup};
use crate::text;

/// Ogni passo ha un numero proprio: così un lettore dello schermo legge anche i testi.
const PANEL: WidgetId = WidgetId::new("installazione");
pub(crate) const CONTINUE: WidgetId = WidgetId::new("continua");
pub(crate) const REPAIR: WidgetId = WidgetId::new("ripara");
pub(crate) const BACK: WidgetId = WidgetId::new("indietro");
pub(crate) const KEYBOARD: WidgetId = WidgetId::new("tastiera");
pub(crate) const DISK: WidgetId = WidgetId::new("disco");
pub(crate) const WHOLE: WidgetId = WidgetId::new("tutto-il-disco");
pub(crate) const BESIDE: WidgetId = WidgetId::new("spazio-libero");
pub(crate) const LIST: WidgetId = WidgetId::new("elenco");
pub(crate) const AGREE: WidgetId = WidgetId::new("accetto-la-perdita");
pub(crate) const ENCRYPT: WidgetId = WidgetId::new("cifra");
pub(crate) const INSTALL: WidgetId = WidgetId::new("installa");
pub(crate) const RETRY: WidgetId = WidgetId::new("riprova");
pub(crate) const RESTART: WidgetId = WidgetId::new("riavvia");
pub(crate) const SHUT_DOWN: WidgetId = WidgetId::new("spegni");

const WIDTH: f32 = 560.0;
const LOGO_SIZE: f32 = 56.0;
pub(crate) const RING_SIZE: f32 = 96.0;
/// Altezza dell'elenco quando non entra: il pannello deve stare anche in uno schermo piccolo.
const LIST_HEIGHT: f32 = 230.0;
/// Righe che entrano senza scorrere.
pub(crate) const MAX_LINES: usize = 6;
const MAX_DISKS: usize = 3;

pub(crate) fn body(text: impl Into<String>) -> Node {
    Node::paragraph(text, TextRole::Body)
}

pub(crate) fn centered(node: Node) -> Node {
    let side = || Node::spacer().height(Length::Content);
    Node::row([side(), node, side()]).width(Length::Fill)
}

/// Pulsanti in fondo: a sinistra quello che torna indietro.
pub(crate) fn buttons(first: Option<Node>, others: impl IntoIterator<Item = Node>) -> Node {
    let mut nodes: Vec<_> = first.into_iter().collect();
    nodes.push(Node::spacer().height(Length::Content));
    nodes.extend(others);
    Node::row(nodes).gap(base::SPACE_2).width(Length::Fill)
}

pub(crate) fn button(id: WidgetId, label: &str, style: ButtonStyle) -> Node {
    Node::button(id, label, style)
}

impl Setup {
    pub(crate) fn view(&self, theme: &ResolvedTheme) -> Layer {
        let (number, name, rows) = match self.screen {
            Screen::Welcome => (0, "Installazione e riparazione di NOVA OS", self.welcome()),
            Screen::Disks => (1, "Scelta del disco", self.disks(theme)),
            Screen::Summary => (2, "Riepilogo", self.summary(theme)),
            Screen::Working { share } => (3, "Installazione in corso", working(share)),
            Screen::Installed(version) => (4, "Installazione finita", installed(version)),
            Screen::Failed(failure) => (5, "Installazione non riuscita", failed(failure)),
            Screen::Broken => (6, "Scelta del disco da riparare", self.broken(theme)),
            Screen::Health => (7, "Riparazione di NOVA OS", self.health()),
            Screen::Unlock => (18, "Frase dei documenti", self.unlock_view()),
            Screen::Unlocking => (19, "Controllo della frase", crate::unlock::unlocking()),
            Screen::Checking => (8, "Controllo dei documenti", crate::repair::checking()),
            Screen::Checked => (9, "Esito del controllo", self.checked(theme)),
            Screen::Confirm(fix) => (10, "Conferma della riparazione", self.confirm(fix)),
            Screen::Fixing(fix, share) => (
                11,
                "Riparazione in corso",
                crate::repair::fixing(fix, share),
            ),
            Screen::Places => (12, "Scelta del disco USB", self.places(theme)),
            Screen::Saving => (13, "Copia dei documenti in corso", self.saving()),
            Screen::Saved => (14, "Esito della copia", self.saved()),
            Screen::Phrase => (15, "Frase del disco", self.phrase_view()),
            Screen::Recovery => (16, "Chiave di recupero", self.recovery_view()),
            Screen::Copy => (17, "Controllo della chiave di recupero", self.copy_view()),
        };
        let root = Node::column(rows)
            .gap(base::SPACE_3)
            .padding(base::SPACE_6)
            .align(Align::Stretch)
            .surface(Surface::Panel);
        let border = f32::from(BORDER);
        let area = Rect::new(border, border, WIDTH * theme.text_scale.factor(), 0.0);
        Layer::new(PANEL.item(number), name, area, root).modality(Modality::Dialog)
    }

    fn welcome(&self) -> Vec<Node> {
        let mut rows = vec![
            centered(Node::picture("simbolo", LOGO_SIZE)),
            centered(Node::text("NOVA OS", TextRole::Title)),
            body(
                "Per installare scegli un disco e leggi che cosa cambierà. Finché non confermi, su questo computer non viene scritto nulla.",
            )
            .secondary(),
            body("Prima di continuare salva altrove una copia dei documenti importanti.")
                .secondary(),
            centered(
                Node::row([
                    button(REPAIR, "Ripara", ButtonStyle::Secondary),
                    button(CONTINUE, "Installa", ButtonStyle::Primary),
                ])
                .gap(base::SPACE_2),
            ),
        ];
        rows.extend(self.keyboard_button());
        rows.push(buttons(
            None,
            [
                button(RESTART, "Riavvia", ButtonStyle::Plain),
                button(SHUT_DOWN, "Spegni", ButtonStyle::Plain),
            ],
        ));
        rows
    }

    /// Una frase non si vede mentre si scrive: da qui si capisce su quali tasti sono i caratteri.
    pub(crate) fn keyboard_button(&self) -> Option<Node> {
        self.keyboard.map(|keyboard| {
            let label = format!("Tastiera: {}", keyboard.label());
            centered(button(KEYBOARD, &label, ButtonStyle::Plain))
        })
    }

    fn disks(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let mut rows = vec![Node::paragraph("Dove installare?", TextRole::Title)];
        rows.push(self.disk_list(Drive::is_usable, text::describe, theme));
        if let Some(drive) = self.drive() {
            let is = |mode| self.mode == mode;
            let radio = |id, label: &str, mode| {
                Node::radio(id, label, is(mode)).disabled(drive.plan(mode).is_err())
            };
            // Su un disco vuoto le due scelte sarebbero uguali.
            let is_blank = drive.beside == Err(nova_install_plan::Refusal::Table)
                && text::describe(drive) == "vuoto";
            if !is_blank {
                let beside = "Accanto a ciò che c'è, nello spazio libero";
                rows.push(radio(BESIDE, beside, Mode::FreeSpace));
                if let Err(refusal) = drive.beside {
                    let text = text::explain(refusal);
                    rows.push(Node::paragraph(text, TextRole::Caption).secondary());
                }
                let whole = "Su tutto il disco, cancellando ciò che contiene";
                rows.push(radio(WHOLE, whole, Mode::WholeDisk));
            }
        }
        let next = button(CONTINUE, "Continua", ButtonStyle::Primary);
        rows.push(buttons(
            Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
            [next.disabled(self.plan().is_none())],
        ));
        rows
    }

    /// Dischi trovati. Quelli che non vanno bene si vedono, ma non si possono scegliere.
    pub(crate) fn disk_list(
        &self,
        is_suitable: impl Fn(&Drive) -> bool,
        describe: impl Fn(&Drive) -> String,
        theme: &ResolvedTheme,
    ) -> Node {
        let drives = match self.drives.as_deref() {
            None => return body("Esame dei dischi in corso.").secondary(),
            Some([]) => {
                return body(
                    "Nessun disco interno. Quelli collegati alle porte USB qui non si usano.",
                );
            }
            Some(drives) => drives,
        };
        let items: Vec<_> = (0..)
            .zip(drives)
            .map(|(index, drive)| {
                let label = format!("Disco {}, {}", index + 1, size(drive.bytes));
                Node::list_item(DISK.item(index), "disks", label, describe(drive))
                    .selected(self.chosen == Some(index as usize))
                    .disabled(!is_suitable(drive))
            })
            .collect();
        self.list("Dischi", items, drives.len() > MAX_DISKS, theme)
    }

    /// Elenco che scorre se ha più righe del previsto.
    pub(crate) fn list(
        &self,
        name: &str,
        lines: Vec<Node>,
        is_long: bool,
        theme: &ResolvedTheme,
    ) -> Node {
        let all = Node::column(lines).gap(base::SPACE_2).width(Length::Fill);
        if !is_long {
            return all;
        }
        let height = LIST_HEIGHT * theme.text_scale.factor();
        Node::scroll(LIST, name, self.scroll, all).height(Length::Fixed(height))
    }

    fn summary(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let (Some(drive), Some(plan)) = (self.drive(), self.plan()) else {
            return Vec::new();
        };
        let summary = text::summarize(plan);
        let number = self.chosen.unwrap_or_default() + 1;
        let mut lines = Vec::new();
        let mut count = 0;
        for (title, texts) in [
            ("Verrà cancellato", summary.erased),
            ("Resta com'è", summary.kept),
            ("Verrà creato", summary.created),
        ] {
            if !texts.is_empty() {
                count += texts.len();
                let mut group = vec![Node::text(title, TextRole::Label)];
                group.extend(texts.into_iter().map(|text| body(text).secondary()));
                lines.push(Node::column(group).gap(base::SPACE_1).width(Length::Fill));
            }
        }
        let is_destructive = self.is_destructive();
        let mut rows = vec![
            Node::paragraph(
                format!("Disco {number}, {}", size(drive.bytes)),
                TextRole::Title,
            ),
            self.list("Che cosa cambia", lines, count > MAX_LINES, theme),
        ];
        if drive.has_nova && is_destructive {
            rows.push(body(
                "Su questo disco c'è già NOVA OS: installando da capo si perdono anche i suoi utenti e i loro documenti.",
            ));
        }
        if is_destructive {
            let label = "Ho capito: ciò che è elencato andrà perso";
            rows.push(Node::switch(AGREE, label, self.has_agreed));
        }
        let label = "Cifra documenti e applicazioni (sperimentale)";
        rows.push(Node::switch(ENCRYPT, label, self.choice.is_wanted));
        let label = if self.choice.is_wanted {
            "Continua"
        } else if is_destructive {
            "Cancella e installa"
        } else {
            "Installa"
        };
        let install = button(INSTALL, label, ButtonStyle::Primary);
        rows.push(buttons(
            Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
            [install.disabled(is_destructive && !self.has_agreed)],
        ));
        rows
    }
}

fn working(share: f32) -> Vec<Node> {
    // Le parti che seguono la copia non si misurano.
    let percent = (share * 100.0).floor().min(99.0);
    vec![
        centered(Node::ring(share, RING_SIZE)),
        centered(Node::text(format!("{percent}%"), TextRole::Heading)),
        centered(Node::text("Installazione in corso", TextRole::Title)),
        body("Non spegnere il computer e non togliere il supporto.").secondary(),
    ]
}

fn installed([major, minor, patch]: nova_boot_slots::Version) -> Vec<Node> {
    vec![
        centered(Node::picture("simbolo", LOGO_SIZE)),
        centered(Node::text("NOVA OS è installato", TextRole::Title)),
        body(format!(
            "Versione {major}.{minor}.{patch}. Togli il supporto e riavvia: al primo avvio creerai il tuo utente."
        ))
        .secondary(),
        buttons(
            Some(button(SHUT_DOWN, "Spegni", ButtonStyle::Secondary)),
            [button(RESTART, "Riavvia", ButtonStyle::Primary)],
        ),
    ]
}

fn failed(failure: Failure) -> Vec<Node> {
    let (title, text) = text::failed(failure);
    let retry = button(RETRY, "Scegli un disco", ButtonStyle::Primary);
    let has_retry = failure != Failure::Medium;
    vec![
        Node::paragraph(title, TextRole::Title),
        body(text),
        buttons(
            Some(button(RESTART, "Riavvia", ButtonStyle::Secondary)),
            [
                Some(button(SHUT_DOWN, "Spegni", ButtonStyle::Secondary)),
                has_retry.then_some(retry),
            ]
            .into_iter()
            .flatten(),
        ),
    ]
}
