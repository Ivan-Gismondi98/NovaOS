//! Aspetto della finestra.

use nova_app_manifest::Platform;
use nova_permissions::{Profile, Rule, rule};
use nova_repository::Entry;
use nova_ui::core::{
    Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextEdit, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};
use nova_ui::{fold, size};

use crate::archive::MAX_ARCHIVES;
use crate::store::{Contents, Job, Offer, Screen, Source, Status, Store, TITLE, Task};
use crate::text::{self, applications};

/// Ogni schermata ha un numero proprio: così un lettore dello schermo la annuncia.
const WINDOW: WidgetId = WidgetId::new("finestra");
pub(crate) const LIST: WidgetId = WidgetId::new("elenco");
pub(crate) const SEARCH: WidgetId = WidgetId::new("cerca");
pub(crate) const OFFER: WidgetId = WidgetId::new("applicazione");
pub(crate) const ARCHIVES: WidgetId = WidgetId::new("archivi");
pub(crate) const RELOAD: WidgetId = WidgetId::new("ricarica");
pub(crate) const UPDATE_ALL: WidgetId = WidgetId::new("aggiornamenti");
pub(crate) const BACK: WidgetId = WidgetId::new("indietro");
pub(crate) const PASSWORD: WidgetId = WidgetId::new("password");
pub(crate) const CONFIRM: WidgetId = WidgetId::new("installa");
pub(crate) const STOP: WidgetId = WidgetId::new("ferma");
pub(crate) const FORGET: WidgetId = WidgetId::new("togli-archivio");
pub(crate) const ADDRESS: WidgetId = WidgetId::new("indirizzo");
pub(crate) const KEY: WidgetId = WidgetId::new("chiave");
pub(crate) const ADD: WidgetId = WidgetId::new("aggiungi");

/// Larghezza del campo della password, con il testo al 100%.
const PASSWORD_WIDTH: f32 = 320.0;

fn title(text: &str) -> Node {
    Node::paragraph(text, TextRole::Title)
}

fn heading(text: &str) -> Node {
    Node::text(text, TextRole::Heading)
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

/// Nome e valore di qualcosa che non si può cambiare.
fn fact(name: &str, value: impl Into<String>) -> Node {
    Node::row([
        Node::text(name, TextRole::Body)
            .secondary()
            .width(Length::Fill),
        Node::paragraph(value, TextRole::Body).width(Length::Fill),
    ])
    .gap(base::SPACE_2)
}

impl Store {
    pub(crate) fn draw(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let factor = theme.text_scale.factor();
        let (number, mut nodes) = match &self.screen {
            Screen::Home => (0, self.show_home()),
            Screen::Details { source, name } => (1, self.show_details(*source, name, factor)),
            Screen::Updates => (2, self.show_updates(factor)),
            Screen::Archives => (3, self.show_archives()),
        };
        let results = self.results.iter().filter(|_| self.screen == Screen::Home);
        let news: Vec<_> = results.chain(&self.message).map(body).collect();
        if !news.is_empty() {
            nodes.insert(1, card(news));
        }
        let all = Node::column(nodes).gap(base::SPACE_3).width(Length::Fill);
        let root = Node::column([Node::scroll(LIST, TITLE, self.scroll, all)])
            .padding(base::SPACE_4)
            .align(Align::Stretch);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW.item(number), TITLE, area, root)]
    }

    fn show_home(&self) -> Vec<Node> {
        let mut nodes = vec![
            Node::row([
                title("Applicazioni").width(Length::Fill),
                Node::button(ARCHIVES, "Archivi", ButtonStyle::Secondary),
            ])
            .gap(base::SPACE_2),
        ];
        if self.installed.is_none() {
            nodes.push(body(
                "Il servizio delle applicazioni non risponde: per ora non si può installare nulla.",
            ));
        }
        if !self.tasks.is_empty() {
            nodes.extend(self.tasks.iter().map(show_task));
            nodes.push(caption(
                "Puoi installarne altre e continuare a usare il computer, ma non chiudere RustyStore.",
            ));
        }
        if self.sources.is_empty() {
            nodes.push(card([
                heading("Non hai ancora un archivio"),
                body(
                    "Un archivio è un elenco di applicazioni che qualcuno pubblica e firma. NOVA OS non ne propone uno \
                     proprio: aggiungi quello di qualcuno di cui ti fidi.",
                ),
            ]));
            return nodes;
        }
        let updates = self.updates();
        if !updates.is_empty() {
            let names: Vec<_> = updates
                .iter()
                .map(|offer| offer.entry.manifest.title.as_str())
                .collect();
            let count = match names.len() {
                1 => "C'è un aggiornamento".into(),
                count => format!("Ci sono {count} aggiornamenti"),
            };
            nodes.push(card([
                heading(&count),
                body(names.join(", ")),
                buttons([Node::button(
                    UPDATE_ALL,
                    "Vedi gli aggiornamenti",
                    ButtonStyle::Primary,
                )]),
            ]));
        }
        nodes.push(Node::field(SEARCH, "Cerca", "Cerca", &self.search).leading_icon("search"));
        for source in &self.sources {
            let name = text::name(&source.archive);
            match &source.contents {
                Contents::Loading => nodes.push(caption(format!("Leggo «{name}»…"))),
                Contents::Failed(problem) => {
                    nodes.push(body(format!("«{name}» non si riesce a leggere. {problem}")));
                    nodes.push(buttons([Node::button(
                        RELOAD,
                        "Riprova",
                        ButtonStyle::Secondary,
                    )]));
                }
                Contents::Ready(index) if index.entries.is_empty() => {
                    nodes.push(body(format!("«{name}» non ha ancora applicazioni.")));
                }
                Contents::Ready(_) => {}
            }
        }
        let offers = self.offers();
        let wanted = fold(self.search.text().trim());
        let shown: Vec<_> = (0..)
            .zip(&offers)
            .filter(|(_, offer)| matches(offer.entry, &wanted))
            .map(|(number, offer)| self.show_offer(number, offer))
            .collect();
        if shown.is_empty() && !offers.is_empty() {
            nodes.push(body("Nessuna applicazione trovata."));
        }
        nodes.push(group(shown));
        nodes
    }

    fn show_details(&self, source: u32, name: &str, factor: f32) -> Vec<Node> {
        let Some(offer) = self.offer(source, name) else {
            return vec![title("Applicazione non più disponibile"), back()];
        };
        let manifest = &offer.entry.manifest;
        let mut nodes = vec![title(&manifest.title)];
        if !manifest.description.is_empty() {
            nodes.push(body(manifest.description.as_str()));
        }
        let version = match offer.status {
            Status::Update(old) => format!("{}, al posto della {old}", manifest.version),
            _ => manifest.version.to_string(),
        };
        let mut facts = vec![
            fact("Versione", version),
            fact("Editore dichiarato", manifest.publisher.as_str()),
            fact("Firma", text::signature(&offer.entry.key)),
            fact("Archivio", text::name(&offer.source.archive)),
            fact("Da scaricare", size(offer.entry.length)),
        ];
        if manifest.platform == Platform::Linux {
            facts.push(fact("Tipo", "Programma per Linux"));
        }
        if let Some(memory) = manifest.memory {
            let most = size(u64::from(memory) << 20);
            facts.push(fact("Memoria", format!("Può usarne fino a {most}")));
        }
        if manifest.uses_engine {
            facts.push(fact(
                "Pagine web",
                "Contiene un motore isolato, senza rete né documenti",
            ));
        }
        nodes.push(card(facts));
        if let Some(task) = self.task(name) {
            nodes.push(show_task(task));
            nodes.push(back());
            return nodes;
        }
        match offer.status {
            Status::Installed => nodes.push(body(
                "È già installata. Si toglie dalle Impostazioni, in «Applicazioni e permessi».",
            )),
            Status::Foreign => nodes.push(body(
                "Su questo computer c'è già un'applicazione con questo nome, di un altro autore. Non si può installare.",
            )),
            Status::New | Status::Update(_) => match self.plan(&offer) {
                Err(problem) => nodes.push(body(problem)),
                Ok(jobs) => {
                    nodes.extend(show_others(&jobs, name));
                    nodes.push(self.show_requests(offer.entry));
                    nodes.extend(self.show_password("Installa", factor));
                    return nodes;
                }
            },
        }
        nodes.push(back());
        nodes
    }

    /// I permessi che l'applicazione chiederà.
    fn show_requests(&self, entry: &Entry) -> Node {
        let permissions = &entry.manifest.permissions;
        if permissions.is_empty() {
            return caption("Non chiede permessi.");
        }
        let is_automatic = |permission: &nova_app_manifest::Permission| {
            rule(Profile::Standard, permission.resource) == Rule::Automatic
        };
        let who = if permissions.iter().any(is_automatic) {
            "Decide chi la usa, tranne dove è scritto altro."
        } else {
            "Installarla non concede nulla: lo decide chi la usa."
        };
        let mut nodes = vec![heading("Che cosa chiederà"), caption(who)];
        for permission in permissions {
            nodes.push(body(permission.resource.title()));
            nodes.push(caption(if is_automatic(permission) {
                format!(
                    "{} Concesso dall'inizio: ognuno può toglierlo nelle Impostazioni.",
                    permission.reason
                )
            } else {
                permission.reason.clone()
            }));
        }
        group(nodes)
    }

    fn show_updates(&self, factor: f32) -> Vec<Node> {
        let mut nodes = vec![title("Aggiornamenti")];
        let updates = self.updates();
        if updates.is_empty() {
            nodes.push(body(if self.tasks.is_empty() {
                "Le tue applicazioni sono aggiornate."
            } else {
                "Non ce ne sono altri: quelli in arrivo sono nella schermata iniziale."
            }));
            nodes.push(back());
            return nodes;
        }
        let rows: Vec<_> = updates
            .iter()
            .map(|offer| {
                let manifest = &offer.entry.manifest;
                let old = match offer.status {
                    Status::Update(old) => format!("dalla {old} "),
                    _ => String::new(),
                };
                fact(
                    &manifest.title,
                    format!(
                        "{old}alla {}, {}",
                        manifest.version,
                        size(offer.entry.length)
                    ),
                )
            })
            .collect();
        nodes.push(card(rows));
        nodes.push(caption(
            "Vengono dagli stessi autori delle versioni installate. I dati delle applicazioni restano.",
        ));
        nodes.extend(self.show_password("Aggiorna tutto", factor));
        nodes
    }

    /// Password e pulsante per installare, o a chi spetta.
    fn show_password(&self, action: &str, factor: f32) -> Vec<Node> {
        if !self.is_administrator {
            return vec![
                caption("Solo un amministratore può installare applicazioni."),
                back(),
            ];
        }
        let is_asking = self.asking.is_some();
        let action = if is_asking { "Un momento…" } else { action };
        let mut nodes = vec![caption(if self.asks_password {
            "Vale per tutti gli utenti di questo computer: scrivi la tua password. Puoi togliere questa richiesta nelle \
             Impostazioni, in «Account»."
        } else {
            "Vale per tutti gli utenti di questo computer."
        })];
        if self.asks_password {
            let field = self.field(PASSWORD, "La tua password", &self.password);
            nodes.push(field.width(Length::Fixed(PASSWORD_WIDTH * factor)));
        }
        nodes.push(buttons([
            Node::button(CONFIRM, action, ButtonStyle::Primary).disabled(is_asking),
            Node::button(BACK, "Indietro", ButtonStyle::Secondary),
        ]));
        nodes
    }

    fn field(&self, id: WidgetId, label: &str, edit: &TextEdit) -> Node {
        let error = self.error.as_ref().filter(|(wrong, _)| *wrong == id);
        let error = error.map(|(_, problem)| problem.clone());
        Node::column([
            Node::text(label, TextRole::Label),
            Node::field(id, label, label, edit).error(error),
        ])
        .gap(base::SPACE_1)
        .width(Length::Fill)
    }

    fn show_archives(&self) -> Vec<Node> {
        let mut nodes = vec![title("Archivi")];
        nodes.extend(self.sources.iter().map(show_source));
        let is_full = self.sources.len() >= MAX_ARCHIVES;
        let label = if self.adding.is_some() {
            "Leggo l'elenco…"
        } else {
            "Aggiungi"
        };
        nodes.push(card([
            heading("Aggiungi un archivio"),
            caption(
                "Indirizzo e chiave li pubblica chi gestisce l'archivio. La chiave garantisce che l'elenco sia il suo: \
                 confrontala con quella che ti ha dato, non con quella scritta altrove.",
            ),
            self.field(ADDRESS, "Indirizzo", &self.address),
            self.field(KEY, "Chiave", &self.key),
            caption("Con http chi osserva la rete vede che cosa scarichi, ma non può cambiarlo. Con https non lo vede."),
            buttons([Node::button(ADD, label, ButtonStyle::Primary)
                .disabled(is_full || self.adding.is_some())]),
        ]));
        nodes.push(back());
        nodes
    }

    fn show_offer(&self, number: u32, offer: &Offer<'_>) -> Node {
        let manifest = &offer.entry.manifest;
        let state = self.task(&manifest.name).map(state);
        let detail = match offer.status {
            _ if state.is_some() => state.as_deref().unwrap_or_default(),
            Status::Installed => "Installata",
            Status::Update(_) => "Da aggiornare",
            Status::New if manifest.description.is_empty() => &manifest.publisher,
            Status::New => &manifest.description,
            Status::Foreign => "Di un altro autore",
        };
        Node::list_item(
            OFFER.item(number),
            "application",
            manifest.title.as_str(),
            detail,
        )
    }
}

/// A che punto è un'installazione.
fn state(task: &Task) -> String {
    if !task.is_running {
        return "In attesa".into();
    }
    let (done, total) = task.bytes();
    format!(
        "{}%, {} di {}",
        done * 100 / total.max(1),
        size(done),
        size(total)
    )
}

fn show_task(task: &Task) -> Node {
    let mut nodes = vec![heading(&task.title), body(state(task))];
    if task.is_running && task.jobs.len() > 1 {
        let current = task.progress.0.min(task.jobs.len() - 1);
        nodes.push(caption(format!(
            "Ora «{}», {} di {}",
            task.jobs[current].entry.manifest.title,
            current + 1,
            task.jobs.len()
        )));
    }
    nodes.push(buttons([Node::button(
        STOP.item(task.id),
        format!("Annulla {}", task.title),
        ButtonStyle::Secondary,
    )]));
    card(nodes)
}

fn back() -> Node {
    buttons([Node::button(BACK, "Indietro", ButtonStyle::Secondary)])
}

/// `wanted` è già senza accenti e maiuscole.
fn matches(entry: &Entry, wanted: &str) -> bool {
    let manifest = &entry.manifest;
    [
        &manifest.title,
        &manifest.name,
        &manifest.description,
        &manifest.publisher,
    ]
    .iter()
    .any(|text| fold(text).contains(wanted))
}

/// Le applicazioni che arrivano insieme a quella scelta.
fn show_others(jobs: &[Job], name: &str) -> Option<Node> {
    let others: Vec<_> = jobs
        .iter()
        .map(|job| &job.entry)
        .filter(|entry| entry.manifest.name != name)
        .map(|entry| {
            let manifest = &entry.manifest;
            fact(
                &format!("{} {}", manifest.title, manifest.version),
                format!("{}, {}", text::signature(&entry.key), size(entry.length)),
            )
        })
        .collect();
    if others.is_empty() {
        return None;
    }
    let mut nodes = vec![heading("Installa anche ciò che le serve")];
    nodes.extend(others);
    Some(card(nodes))
}

fn show_source(source: &Source) -> Node {
    let archive = &source.archive;
    let name = text::name(archive);
    let state = match &source.contents {
        Contents::Loading => "Lo leggo…".into(),
        Contents::Ready(index) => applications(index.entries.len()),
        Contents::Failed(problem) => problem.clone(),
    };
    card([
        heading(name),
        caption(archive.address.as_str()),
        caption(format!("Chiave {}…", text::signature(&archive.key))),
        body(state),
        buttons([Node::button(
            FORGET.item(source.id),
            format!("Togli {name}"),
            ButtonStyle::Secondary,
        )]),
    ])
}
