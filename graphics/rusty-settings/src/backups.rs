//! Pagina "Copie di sicurezza": scegliere il disco, conservare la chiave di recupero, copiare e ripristinare.

use std::time::{Duration, Instant};

use nova_backup_control::{
    Activity, Content, Disk, DiskId, Failure, Outcome, Request, Saved, State,
};
use nova_preferences::TimeZone;
use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, TextEdit, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};
use nova_ui::{calendar, short_date, size};

use crate::account::{done, field};
use crate::copy_contents::{Contents, open_button};
use crate::pages::{caption, fact, group, heading};
use crate::{Page, Settings};

/// Pulsanti dei dischi e delle copie, dalla loro posizione.
const DISK: WidgetId = WidgetId::new("disco-delle-copie");
const COPY: WidgetId = WidgetId::new("ripristina-copia");
pub const NOW: WidgetId = WidgetId::new("copia-adesso");
pub const WRITTEN: WidgetId = WidgetId::new("chiave-scritta");
pub const RECOVERY_KEY: WidgetId = WidgetId::new("chiave-di-recupero");
pub const CONFIRM_DISK: WidgetId = WidgetId::new("conferma-disco");
const CANCEL_DISK: WidgetId = WidgetId::new("annulla-disco");
const ALL_COPIES: WidgetId = WidgetId::new("tutte-le-copie");

/// Copie mostrate prima che l'utente le chieda tutte. Se ne conserva una al giorno per novanta giorni.
const FEW: usize = 6;
/// Una chiave di recupero ha 44 lettere: c'è posto per qualche spazio in più.
const MAX_KEY: usize = 60;
const IDLE_REFRESH: Duration = Duration::from_secs(2);
const BUSY_REFRESH: Duration = Duration::from_millis(500);
const NOT_STARTED: &str = "L'operazione non è cominciata. Riprova tra poco.";

/// Identifica il pulsante di un disco, dalla sua posizione nell'elenco.
#[must_use]
pub fn disk_id(index: u32) -> WidgetId {
    DISK.item(index)
}

/// Identifica il pulsante di una copia, dalla più recente.
#[must_use]
pub fn copy_id(index: u32) -> WidgetId {
    COPY.item(index)
}

/// Ciò che cambia insieme a [`State::revision`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupContents {
    pub disks: Vec<Disk>,
    /// Dalla più recente. Vuoto se il disco delle copie non è collegato.
    pub copies: Vec<Saved>,
    pub recovery_key: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Backups {
    /// Assente se il servizio non risponde, o finché la pagina non è stata aperta.
    state: Option<State>,
    pub(crate) contents: BackupContents,
    read_at: Option<Instant>,
    /// Disco per cui serve una conferma o una chiave.
    selected: Option<DiskId>,
    key: TextEdit,
    key_error: Option<String>,
    shows_all: bool,
    /// Copia che si sta sfogliando.
    pub(crate) browsed: Option<Contents>,
}

/// Gruppi di caratteri della chiave di recupero su ogni riga.
const GROUPS: usize = 3;

/// Nome di un disco e ciò che si sa di lui. Senza un nome vale la dimensione, come in RustyFiles.
fn present(disk: &Disk) -> (String, String) {
    let name = disk.name.trim();
    let content = describe(disk.content);
    let size = size(disk.bytes);
    if name.is_empty() {
        (format!("Disco da {size}"), content.into())
    } else {
        (name.into(), format!("{content}, {size}"))
    }
}

fn describe(content: Content) -> &'static str {
    match content {
        Content::Nothing => "Nessuna copia",
        Content::Own => "Contiene le tue copie",
        Content::Other => "Contiene copie che si aprono con la loro chiave di recupero",
        Content::Unknown => "Il contenuto non si può leggere adesso",
    }
}

pub(crate) fn count(number: u64, one: &str, many: &str) -> String {
    if number == 1 {
        format!("1 {one}")
    } else {
        format!("{number} {many}")
    }
}

fn working(activity: Activity) -> Option<&'static str> {
    Some(match activity {
        Activity::Idle => return None,
        Activity::Preparing => "Preparo il disco. Non scollegarlo.",
        Activity::Copying => "Copio i documenti. Non scollegare il disco.",
        Activity::Restoring => "Ripristino i documenti. Non scollegare il disco.",
        Activity::Reading => "Leggo la copia. Non scollegare il disco.",
    })
}

fn problem(failure: Failure) -> &'static str {
    match failure {
        Failure::Disk => {
            "Il disco non ha risposto, oppure è pieno. Controlla che sia collegato e riprova."
        }
        Failure::Busy => {
            "Un altro programma sta usando il disco. Chiudi le finestre che lo mostrano e riprova."
        }
        Failure::NotEmpty => "Questo disco contiene già delle copie. Riaprile con la loro chiave.",
        Failure::WrongKey => "La chiave di recupero non è quella delle copie su questo disco.",
        Failure::Damaged => "Le copie su questo disco sono danneggiate e non si possono usare.",
        Failure::Secrets => {
            "La chiave delle copie non si può conservare. Esci, accedi di nuovo e riprova."
        }
    }
}

/// Come è finita l'ultima operazione.
fn show_outcome(outcome: Outcome) -> Vec<Node> {
    let missing = |number: u32, what| {
        (number > 0).then(|| caption(format!("{}.", count(number.into(), "file", "file") + what)))
    };
    let (text, more) = match outcome {
        Outcome::Ready => ("Il disco è pronto per le copie.".into(), None),
        Outcome::Copied { skipped } => (
            "Copia eseguita.".into(),
            missing(
                skipped,
                " in uso o non leggibili, da copiare la prossima volta",
            ),
        ),
        Outcome::Restored { files, damaged } => (
            format!(
                "{} in Documenti, nella cartella Ripristinati.",
                count(files.into(), "file ripristinato", "file ripristinati")
            ),
            missing(damaged, " non più leggibili nella copia"),
        ),
        Outcome::Listed => return Vec::new(),
        Outcome::Failed(failure) => {
            return vec![Node::row([Node::paragraph(
                problem(failure),
                TextRole::Body,
            )])];
        }
    };
    [done(&text)].into_iter().chain(more).collect()
}

/// Che cosa sta succedendo, o come è finita l'ultima operazione.
pub(crate) fn show_progress(state: &State) -> Vec<Node> {
    if let Some(text) = working(state.activity) {
        let icon = Node::icon("refresh", 20.0);
        let text = Node::paragraph(text, TextRole::Body);
        return vec![Node::row([icon, text]).gap(base::SPACE_2)];
    }
    state.outcome.map(show_outcome).unwrap_or_default()
}

impl Settings {
    pub(crate) fn open_backups(&mut self) {
        self.backups = Backups::default();
        self.read_backups();
    }

    /// Vero se qualcosa è cambiato.
    fn read_backups(&mut self) -> bool {
        let state = self.services.backups();
        let is_new = state != self.backups.state;
        self.backups.read_at = Some(Instant::now());
        self.backups.state = state;
        if !is_new {
            return false;
        }
        self.backups.contents = self.services.backup_contents();
        let disks = &self.backups.contents.disks;
        let selected = self.backups.selected;
        if !disks.iter().any(|disk| selected == Some(disk.id)) {
            self.deselect_disk();
        }
        self.follow_contents(state);
        let is_restored = state.is_some_and(|state| {
            matches!(state.outcome, Some(Outcome::Restored { .. }))
                && state.activity == Activity::Idle
        });
        if is_restored && !self.services.keep_restored() {
            self.problem = Some(
                "I file ripristinati non sono ancora nei documenti: ci arrivano al prossimo accesso."
                    .into(),
            );
        }
        true
    }

    pub(crate) fn backups_pause(&self) -> Option<Duration> {
        let read_at = self.backups.read_at?;
        let is_busy = |state: State| state.activity != Activity::Idle;
        let refresh = if self.backups.state.is_some_and(is_busy) {
            BUSY_REFRESH
        } else {
            IDLE_REFRESH
        };
        (self.page == Page::Backups).then(|| refresh.saturating_sub(read_at.elapsed()))
    }

    pub(crate) fn work_on_backups(&mut self) -> bool {
        self.backups_pause().is_some_and(|pause| pause.is_zero()) && self.read_backups()
    }

    pub(crate) fn show_backups(&self, theme: &ResolvedTheme) -> Vec<Node> {
        let Some(state) = self.backups.state else {
            return vec![group([
                heading("Copie dei documenti"),
                caption(
                    "Il servizio delle copie non risponde. Esci e accedi di nuovo per ricollegarlo.",
                ),
            ])];
        };
        if let Some(contents) = self.show_contents(&state) {
            return vec![contents];
        }
        let mut nodes = Vec::new();
        nodes.extend(self.show_recovery_key());
        nodes.push(self.show_backup_state(&state));
        nodes.extend(self.show_copies(&state));
        nodes.push(self.show_disks(&state, theme.text_scale.factor()));
        nodes
    }

    fn show_recovery_key(&self) -> Option<Node> {
        let key = self.backups.contents.recovery_key.as_ref()?;
        let groups: Vec<&str> = key.split('-').collect();
        let lines = groups.chunks(GROUPS).map(|line| line.join("-"));
        let lines = lines.map(|line| Node::text(line, TextRole::Heading));
        Some(group([
            heading("Scrivi la chiave di recupero"),
            Node::column(lines.collect::<Vec<_>>()).gap(base::SPACE_1),
            Node::paragraph(
                "Con questa chiave le copie si riaprono da un altro computer, o se dimentichi la password. Scrivila su \
                 carta e tienila lontano dal disco: non si potrà vedere di nuovo.",
                TextRole::Body,
            ),
            Node::row([Node::button(WRITTEN, "L'ho scritta", ButtonStyle::Primary)]),
        ]))
    }

    fn own_disk(&self) -> Option<&Disk> {
        let mut disks = self.backups.contents.disks.iter();
        disks.find(|disk| disk.content == Content::Own)
    }

    fn show_backup_state(&self, state: &State) -> Node {
        let own = self.own_disk();
        let copies = &self.backups.contents.copies;
        let last = match (own, copies.first()) {
            (Some(_), Some(copy)) => self.written_time(copy.time),
            (Some(_), None) => "Nessuna".into(),
            (None, _) if state.has_archive => "Disco non collegato".into(),
            (None, _) => "Disco non scelto".into(),
        };
        let mut nodes = vec![heading("Copie dei documenti"), fact("Ultima copia", &last)];
        nodes.push(caption(if state.has_archive {
            "Una copia al giorno, da sola, quando il disco è collegato. Le copie sono cifrate e restano per 90 giorni."
        } else {
            "Scegli un disco esterno: da allora i documenti si copiano da soli una volta al giorno, cifrati."
        }));
        nodes.extend(show_progress(state));
        if state.has_archive {
            let is_ready = own.is_some() && state.activity == Activity::Idle;
            nodes.push(Node::row([Node::button(
                NOW,
                "Copia adesso",
                ButtonStyle::Primary,
            )
            .disabled(!is_ready)]));
        }
        group(nodes)
    }

    fn show_copies(&self, state: &State) -> Option<Node> {
        let copies = &self.backups.contents.copies;
        if copies.is_empty() {
            return None;
        }
        let mut nodes = vec![
            heading("Ripristina"),
            caption(
                "I documenti di una copia arrivano in una cartella nuova: quelli di adesso non cambiano.",
            ),
        ];
        let is_busy = state.activity != Activity::Idle;
        let shown = if self.backups.shows_all {
            copies.len()
        } else {
            FEW
        };
        for (index, copy) in (0..).zip(copies.iter().take(shown)) {
            let content = count(copy.files, "file", "file");
            nodes.push(entry(
                self.written_time(copy.time),
                format!("{content}, {}", size(copy.bytes)),
                [
                    open_button(index).disabled(is_busy),
                    Node::button(copy_id(index), "Ripristina", ButtonStyle::Secondary)
                        .disabled(is_busy),
                ],
            ));
        }
        if copies.len() > shown {
            let label = format!("Mostra tutte le {} copie", copies.len());
            nodes.push(Node::row([Node::button(
                ALL_COPIES,
                label,
                ButtonStyle::Secondary,
            )]));
        }
        Some(group(nodes))
    }

    fn show_disks(&self, state: &State, scale: f32) -> Node {
        let disks = &self.backups.contents.disks;
        let is_busy = state.activity != Activity::Idle;
        let mut nodes = vec![heading("Dischi collegati")];
        for (index, disk) in (0..).zip(disks) {
            let label = match disk.content {
                Content::Nothing => Some("Usa questo disco"),
                Content::Other => Some("Riapri le copie"),
                Content::Own | Content::Unknown => None,
            };
            let button = label.map(|label| {
                Node::button(disk_id(index), label, ButtonStyle::Secondary).disabled(is_busy)
            });
            let (name, details) = present(disk);
            nodes.push(entry(name, details, button));
            if self.backups.selected == Some(disk.id) {
                nodes.push(self.show_selected_disk(disk, is_busy, scale));
            }
        }
        if disks.is_empty() {
            nodes.push(caption("Collega un disco esterno con un volume ext4."));
        }
        if state.unsuitable > 0 {
            nodes.push(caption(format!(
                "{} non {} contenere le copie: serve un volume ext4.",
                count(
                    state.unsuitable.into(),
                    "altro volume collegato",
                    "altri volumi collegati"
                ),
                if state.unsuitable == 1 {
                    "può"
                } else {
                    "possono"
                }
            )));
        }
        nodes.push(caption(
            "Usare un disco non elimina ciò che contiene: le copie stanno in una cartella a parte.",
        ));
        group(nodes)
    }

    /// La conferma o la chiave che servono per usare un disco.
    fn show_selected_disk(&self, disk: &Disk, is_busy: bool, scale: f32) -> Node {
        let (first, label) = if disk.content == Content::Other {
            let field = field(
                RECOVERY_KEY,
                "Chiave di recupero di queste copie",
                &self.backups.key,
                self.backups.key_error.clone(),
                scale,
            );
            (field, "Riapri")
        } else {
            let text = "Le copie future andranno su questo disco. Quelle di prima restano sull'altro, e per riaprirle \
                        servirà la loro chiave di recupero.";
            (
                Node::row([Node::paragraph(text, TextRole::Body)]),
                "Cambia disco",
            )
        };
        group([
            first,
            Node::row([
                Node::button(CONFIRM_DISK, label, ButtonStyle::Primary).disabled(is_busy),
                Node::button(CANCEL_DISK, "Annulla", ButtonStyle::Secondary),
                Node::spacer().height(Length::Content),
            ])
            .gap(base::SPACE_2),
        ])
    }

    fn zone(&self) -> TimeZone {
        let preferences = self.preferences.as_ref();
        preferences.map_or(TimeZone::INITIAL, |preferences| preferences.time_zone)
    }

    /// Per esempio `dom 27 dic 2026`.
    pub(crate) fn written_day(&self, time: u64) -> String {
        let local = nova_time_zone::local_seconds(self.zone(), time);
        let (year, ..) = calendar(local);
        format!("{} {year}", short_date(local))
    }

    /// Per esempio `dom 27 dic 2026, 17:40`.
    pub(crate) fn written_time(&self, time: u64) -> String {
        let local = nova_time_zone::local_seconds(self.zone(), time);
        let (hours, minutes) = (local / 3600 % 24, local / 60 % 60);
        format!("{}, {hours:02}:{minutes:02}", self.written_day(time))
    }

    /// Nome della cartella in cui si ripristina una copia.
    pub(crate) fn folder_name(&self, time: u64) -> String {
        let local = nova_time_zone::local_seconds(self.zone(), time);
        let (year, month, day) = calendar(local);
        let (hours, minutes) = (local / 3600 % 24, local / 60 % 60);
        format!("Copia del {year}-{month:02}-{day:02} {hours:02}.{minutes:02}")
    }

    /// Falso se l'azione non riguarda le copie.
    pub(crate) fn act_on_backups(&mut self, action: &Action) -> bool {
        if self.page != Page::Backups {
            return false;
        }
        match *action {
            Action::Edit(RECOVERY_KEY, command) => {
                let key = &mut self.backups.key;
                let is_full = key.text().len() >= MAX_KEY;
                if !(matches!(command, EditCommand::Insert(_)) && is_full) {
                    key.apply(command);
                }
                self.backups.key_error = None;
            }
            Action::Submit(RECOVERY_KEY) | Action::Activate(CONFIRM_DISK) => self.use_selected(),
            Action::Activate(CANCEL_DISK) => self.deselect_disk(),
            Action::Activate(ALL_COPIES) => self.backups.shows_all = true,
            Action::Activate(NOW) => {
                self.perform_backup(&Request::BackUp);
            }
            Action::Activate(WRITTEN) => {
                self.perform_backup(&Request::ForgetRecoveryKey);
            }
            Action::Activate(id) => return self.act_on_contents(id) || self.activate_backup(id),
            _ => return false,
        }
        true
    }

    /// I pulsanti degli elenchi.
    fn activate_backup(&mut self, id: WidgetId) -> bool {
        let contents = &self.backups.contents;
        let disk = (0..)
            .zip(&contents.disks)
            .find(|(index, _)| id == disk_id(*index))
            .map(|(_, disk)| (disk.id, disk.content));
        let copy = (0..)
            .zip(&contents.copies)
            .find(|(index, _)| id == copy_id(*index))
            .map(|(_, copy)| (copy.id, copy.time));
        match (disk, copy) {
            (Some((disk, content)), _) => {
                let has_archive = self.backups.state.is_some_and(|state| state.has_archive);
                if content == Content::Nothing && !has_archive {
                    self.perform_backup(&Request::Create(disk));
                } else {
                    self.deselect_disk();
                    self.backups.selected = Some(disk);
                }
            }
            (None, Some((copy, time))) => self.restore_from(copy, time, ""),
            (None, None) => return false,
        }
        true
    }

    fn deselect_disk(&mut self) {
        self.backups.selected = None;
        self.backups.key = TextEdit::default();
        self.backups.key_error = None;
    }

    fn use_selected(&mut self) {
        let mut disks = self.backups.contents.disks.iter();
        let selected = self.backups.selected;
        let Some(disk) = disks.find(|disk| selected == Some(disk.id)) else {
            return;
        };
        let id = disk.id;
        if disk.content != Content::Other {
            if self.perform_backup(&Request::Create(id)) {
                self.deselect_disk();
            }
            return;
        }
        let key = self.backups.key.text().trim().to_owned();
        if self.services.change_backups(&Request::Adopt(id, &key)) {
            self.problem = None;
            self.deselect_disk();
            self.read_backups();
        } else {
            self.backups.key_error =
                Some("Scrivi i nove gruppi di quattro caratteri, come sono sulla carta".into());
        }
    }

    /// Falso se il servizio ha rifiutato.
    pub(crate) fn perform_backup(&mut self, request: &Request<'_>) -> bool {
        let is_accepted = self.services.change_backups(request);
        self.problem = (!is_accepted).then(|| NOT_STARTED.into());
        // Lo stato vero è quello del servizio.
        self.read_backups();
        is_accepted
    }
}

/// Nome, dettagli e pulsanti di una voce di un elenco.
fn entry(title: String, details: String, buttons: impl IntoIterator<Item = Node>) -> Node {
    let names = Node::column([
        Node::paragraph(title, TextRole::Body),
        Node::paragraph(details, TextRole::Caption).secondary(),
    ]);
    let nodes: Vec<Node> = [names.width(Length::Fill)]
        .into_iter()
        .chain(buttons)
        .collect();
    Node::row(nodes).gap(base::SPACE_3)
}
