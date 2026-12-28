//! Aspetto della finestra.

use nova_password_archive::{Entry, MIN_PASSWORD};
use nova_ui::core::{
    Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextEdit, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};

use crate::text;
use crate::vault::{Screen, TITLE, Vault};

/// Ogni schermata ha un numero proprio: così un lettore dello schermo la annuncia.
const WINDOW: WidgetId = WidgetId::new("finestra");
pub(crate) const LIST: WidgetId = WidgetId::new("elenco");
pub(crate) const SEARCH: WidgetId = WidgetId::new("cerca");
pub(crate) const ENTRY: WidgetId = WidgetId::new("voce");
pub(crate) const DRAFT: WidgetId = WidgetId::new("campo");
pub(crate) const CURRENT: WidgetId = WidgetId::new("attuale");
pub(crate) const PASSWORD: WidgetId = WidgetId::new("password");
pub(crate) const AGAIN: WidgetId = WidgetId::new("ripeti");
pub(crate) const RECOVERY: WidgetId = WidgetId::new("recupero");
pub(crate) const CREATE: WidgetId = WidgetId::new("crea");
pub(crate) const OPEN: WidgetId = WidgetId::new("apri");
pub(crate) const FORGOTTEN: WidgetId = WidgetId::new("dimenticata");
pub(crate) const RESTORE: WidgetId = WidgetId::new("recupera");
pub(crate) const CHANGE: WidgetId = WidgetId::new("cambia");
pub(crate) const WRITTEN: WidgetId = WidgetId::new("scritta");
pub(crate) const LOCK: WidgetId = WidgetId::new("chiudi");
pub(crate) const KEYS: WidgetId = WidgetId::new("chiavi");
pub(crate) const NEW: WidgetId = WidgetId::new("nuova");
pub(crate) const EDIT: WidgetId = WidgetId::new("modifica");
pub(crate) const SAVE: WidgetId = WidgetId::new("salva");
pub(crate) const GENERATE: WidgetId = WidgetId::new("genera");
pub(crate) const SHOW: WidgetId = WidgetId::new("mostra");
pub(crate) const COPY_USER: WidgetId = WidgetId::new("copia-utente");
pub(crate) const COPY_PASSWORD: WidgetId = WidgetId::new("copia-password");
pub(crate) const DELETE: WidgetId = WidgetId::new("elimina");
pub(crate) const CANCEL: WidgetId = WidgetId::new("annulla");
pub(crate) const COPY: WidgetId = WidgetId::new("copia");
pub(crate) const BACK: WidgetId = WidgetId::new("indietro");

/// Campi di una voce, nell'ordine di [`Vault::draft`].
const FIELDS: [&str; 5] = [
    "Nome",
    "Sito, come https://esempio.it",
    "Nome utente",
    "Password",
    "Note",
];
/// La cifratura non è ancora stata rivista da un esperto, come chiede la specifica: chi la usa deve saperlo.
const NOTICE: &str = "Versione di prova: la cifratura attende il controllo di un esperto. Non affidarle ancora l'unica \
                      copia di una password importante.";

fn title(text: &str) -> Node {
    Node::paragraph(text, TextRole::Title)
}

fn body(text: impl Into<String>) -> Node {
    Node::paragraph(text, TextRole::Body)
}

fn caption(text: impl Into<String>) -> Node {
    Node::paragraph(text, TextRole::Caption).secondary()
}

fn group(nodes: impl Into<Vec<Node>>) -> Node {
    Node::column(nodes).gap(base::SPACE_1).width(Length::Fill)
}

fn card(nodes: impl Into<Vec<Node>>) -> Node {
    Node::column(nodes)
        .gap(base::SPACE_2)
        .padding(base::SPACE_3)
        .width(Length::Fill)
        .surface(Surface::Card)
}

fn buttons(nodes: impl Into<Vec<Node>>) -> Node {
    let mut nodes = nodes.into();
    nodes.push(Node::spacer().height(Length::Content));
    Node::row(nodes).gap(base::SPACE_2).width(Length::Fill)
}

fn primary(id: WidgetId, label: &str) -> Node {
    Node::button(id, label, ButtonStyle::Primary)
}

fn secondary(id: WidgetId, label: &str) -> Node {
    Node::button(id, label, ButtonStyle::Secondary)
}

/// Nome e valore di una voce, che non si può cambiare qui.
fn fact(name: &str, value: &str) -> Node {
    Node::row([
        Node::text(name, TextRole::Body)
            .secondary()
            .width(Length::Fill),
        Node::paragraph(value, TextRole::Body).width(Length::Fill),
    ])
    .gap(base::SPACE_2)
}

impl Vault {
    pub(crate) fn draw(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let (number, mut nodes) = match self.screen {
            Screen::Unreadable => (0, show_unreadable()),
            Screen::Create => (1, self.show_creation()),
            Screen::Locked => (2, self.show_lock()),
            Screen::Forgotten => (3, self.show_restoration()),
            Screen::Recovery => (4, self.show_recovery()),
            Screen::Home => (5, self.show_home()),
            Screen::Entry(position) => (6, self.show_entry(position)),
            Screen::Edit(position) => (7, self.show_draft(position.is_none())),
            Screen::Keys => (8, self.show_keys()),
        };
        if let Some(message) = &self.message {
            nodes.insert(1, card([body(message.as_str())]));
        }
        let all = Node::column(nodes).gap(base::SPACE_3).width(Length::Fill);
        let root = Node::column([Node::scroll(LIST, TITLE, self.scroll, all)])
            .padding(base::SPACE_4)
            .align(Align::Stretch);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW.item(number), TITLE, area, root)]
    }

    fn field(&self, id: WidgetId, label: &str, edit: &TextEdit) -> Node {
        let error = self.error.as_ref().filter(|(wrong, _)| *wrong == id);
        let error = error.map(|(_, problem)| problem.clone());
        group([
            Node::text(label, TextRole::Label),
            Node::field(id, label, label, edit).error(error),
        ])
    }

    /// Pulsante che avvia un calcolo lento.
    fn slow(&self, id: WidgetId, label: &str) -> Node {
        let label = if self.is_working() {
            "Un momento…"
        } else {
            label
        };
        primary(id, label).disabled(self.is_working())
    }

    fn show_new_password(&self) -> Node {
        group([
            self.field(PASSWORD, "Nuova password principale", &self.password),
            self.field(AGAIN, "Ripetila", &self.again),
            caption(format!(
                "Almeno {MIN_PASSWORD} caratteri. Una frase di più parole è facile da ricordare e difficile da \
                 indovinare."
            )),
        ])
    }

    fn show_creation(&self) -> Vec<Node> {
        vec![
            title("Le tue password, in un posto solo"),
            body(
                "Restano su questo computer, cifrate. Scegli una password principale, diversa da quella con cui accedi: \
                 è l'unica che dovrai ricordare.",
            ),
            card([
                self.show_new_password(),
                buttons([
                    self.slow(CREATE, "Crea l'archivio"),
                    self.chooser("Ho già una copia…"),
                ]),
            ]),
            caption(NOTICE),
        ]
    }

    /// Pulsante che apre una finestra di sistema.
    fn chooser(&self, label: &str) -> Node {
        secondary(COPY, label).disabled(self.is_working() || self.is_asking())
    }

    fn show_lock(&self) -> Vec<Node> {
        let is_copy = self.is_copy();
        let mut nodes = vec![
            title(if is_copy {
                "Apri la copia"
            } else {
                "RustyVault è chiuso"
            }),
            card([
                self.field(PASSWORD, "Password principale", &self.password),
                buttons([
                    self.slow(OPEN, "Apri"),
                    secondary(FORGOTTEN, "L'ho dimenticata"),
                ]),
            ]),
        ];
        if is_copy {
            nodes.push(caption(
                "Serve la password principale che avevi quando l'hai salvata. Una volta aperta diventa l'archivio di \
                 questo computer.",
            ));
            nodes.push(buttons([secondary(BACK, "Indietro")]));
        } else if self.is_damaged {
            nodes.push(buttons([self.chooser("Usa una copia…")]));
        }
        nodes
    }

    fn show_restoration(&self) -> Vec<Node> {
        vec![
            title("Usa la chiave di recupero"),
            body(
                "È quella che hai scritto quando hai creato l'archivio. Dopo averla usata ne riceverai una nuova. Senza \
                 password e senza chiave nessuno può aprire l'archivio, nemmeno un amministratore.",
            ),
            card([
                self.field(RECOVERY, "Chiave di recupero", &self.recovery_field),
                self.show_new_password(),
                buttons([self.slow(RESTORE, "Recupera"), secondary(BACK, "Indietro")]),
            ]),
        ]
    }

    fn show_recovery(&self) -> Vec<Node> {
        let key = self.recovery.as_ref().map_or("", |key| key.as_str());
        vec![
            title("Scrivi la chiave di recupero"),
            body(
                "Apre l'archivio se dimentichi la password principale. Si vede solo adesso: scrivila su carta e \
                 conservala lontano dal computer.",
            ),
            card([Node::paragraph(key, TextRole::Heading)]),
            caption(
                "Finché non confermi non cambia nulla. Le chiavi precedenti aprono solo le copie vecchie.",
            ),
            buttons([primary(WRITTEN, "L'ho scritta")]),
        ]
    }

    fn show_home(&self) -> Vec<Node> {
        let mut nodes = vec![
            Node::row([
                title("Password").width(Length::Fill),
                primary(NEW, "Nuova"),
                secondary(LOCK, "Chiudi l'archivio"),
            ])
            .gap(base::SPACE_2),
        ];
        let entries = self.entries();
        if entries.is_empty() {
            nodes.push(body("Non c'è ancora nessuna password."));
        } else {
            nodes.push(Node::field(SEARCH, "Cerca", "Cerca", &self.search).leading_icon("search"));
            let repeated = text::repeated(entries);
            let rows: Vec<_> = self
                .found()
                .into_iter()
                .map(|(position, entry)| show_row(position, entry, repeated[position]))
                .collect();
            if rows.is_empty() {
                nodes.push(body("Nessuna password trovata."));
            }
            nodes.push(group(rows));
        }
        nodes.push(caption(NOTICE));
        nodes.push(buttons([self.chooser("Salva una copia…")]));
        nodes.push(buttons([secondary(KEYS, "Cambia la password principale")]));
        nodes
    }

    fn show_entry(&self, position: usize) -> Vec<Node> {
        let entries = self.entries();
        let Some(entry) = entries.get(position) else {
            return vec![
                title("Voce non trovata"),
                buttons([secondary(BACK, "Indietro")]),
            ];
        };
        let mut nodes = vec![title(&entry.title)];
        let mut facts = Vec::new();
        if !entry.site.is_empty() {
            facts.push(fact("Sito", &entry.site));
        }
        if !entry.user.is_empty() {
            facts.push(fact("Nome utente", &entry.user));
        }
        if !entry.password.is_empty() {
            let shown = if self.is_shown {
                entry.password.as_str()
            } else {
                // Sempre uguale: nemmeno la lunghezza deve vedersi.
                "••••••••••••"
            };
            facts.push(fact("Password", shown));
        }
        if !entry.notes.is_empty() {
            facts.push(fact("Note", &entry.notes));
        }
        nodes.push(card(facts));
        if !entry.password.is_empty() {
            let label = if self.is_shown { "Nascondi" } else { "Mostra" };
            nodes.push(buttons([
                primary(COPY_PASSWORD, "Copia la password"),
                secondary(SHOW, label),
            ]));
        }
        if !entry.user.is_empty() {
            nodes.push(buttons([secondary(COPY_USER, "Copia il nome utente")]));
        }
        let mut warnings = text::warnings(entry);
        if text::repeated(entries)[position] {
            warnings
                .push("La usi anche altrove: chi la scopre in un posto può entrare negli altri.");
        }
        if !warnings.is_empty() {
            let texts: Vec<_> = warnings.into_iter().map(caption).collect();
            nodes.push(card([
                body("Conviene cambiare questa password"),
                group(texts),
            ]));
        }
        nodes.push(if self.is_deleting {
            card([
                body("Eliminare questa voce? Non si può annullare."),
                buttons([
                    Node::button(DELETE, "Elimina", ButtonStyle::Primary),
                    secondary(CANCEL, "Annulla"),
                ]),
            ])
        } else {
            buttons([
                secondary(EDIT, "Modifica"),
                secondary(DELETE, "Elimina…"),
                secondary(BACK, "Indietro"),
            ])
        });
        nodes
    }

    fn show_draft(&self, is_new: bool) -> Vec<Node> {
        let mut fields: Vec<_> = (0..)
            .zip(FIELDS)
            .zip(&self.draft)
            .map(|((number, label), edit)| self.field(DRAFT.item(number), label, edit))
            .collect();
        let label = if self.is_shown { "Nascondi" } else { "Mostra" };
        fields.insert(
            4,
            buttons([
                secondary(GENERATE, "Creane una sicura"),
                secondary(SHOW, label),
            ]),
        );
        vec![
            title(if is_new { "Nuova password" } else { "Modifica" }),
            card(fields),
            buttons([primary(SAVE, "Salva"), secondary(BACK, "Annulla")]),
        ]
    }

    fn show_keys(&self) -> Vec<Node> {
        vec![
            title("Cambia la password principale"),
            body("Cambia anche la chiave di recupero: quella di prima non aprirà più l'archivio."),
            card([
                self.field(CURRENT, "Password principale attuale", &self.current),
                self.show_new_password(),
                buttons([self.slow(CHANGE, "Cambia"), secondary(BACK, "Indietro")]),
            ]),
        ]
    }
}

fn show_unreadable() -> Vec<Node> {
    vec![
        title("L'archivio non si riesce a leggere"),
        body(
            "C'è, ma il disco dà un errore. RustyVault non lo sostituisce con uno vuoto. Controlla il disco e riapri la \
             finestra.",
        ),
    ]
}

fn show_row(position: usize, entry: &Entry, is_repeated: bool) -> Node {
    let detail = if is_repeated || !text::warnings(entry).is_empty() {
        "Conviene cambiarla"
    } else if entry.user.is_empty() {
        &entry.site
    } else {
        &entry.user
    };
    let number = u32::try_from(position).unwrap_or(u32::MAX);
    Node::list_item(ENTRY.item(number), "vault", entry.title.as_str(), detail)
}
