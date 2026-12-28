//! Aspetto della finestra.

use nova_disk_repair::protocol::{Backups, Destination, Rescue};
use nova_ui::core::{Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::size;
use nova_ui::theme::{ResolvedTheme, base};
use nova_volumes::external::{DiskState, Format};

use crate::repair::{Repair, Screen, Section, Shown, TITLE, Work};
use crate::split::{Contents, Part, Split, Step};
use crate::text::{self, count};

const WINDOW: WidgetId = WidgetId::new("finestra");
/// Ogni domanda ha un numero proprio: così un lettore dello schermo le legge tutte.
const DIALOG: WidgetId = WidgetId::new("domanda");
pub(crate) const SECTION: WidgetId = WidgetId::new("sezione");
pub(crate) const LIST: WidgetId = WidgetId::new("elenco");
pub(crate) const DETAILS: WidgetId = WidgetId::new("dettagli");
pub(crate) const DISK: WidgetId = WidgetId::new("disco");
pub(crate) const CHECK: WidgetId = WidgetId::new("controlla");
pub(crate) const STOP: WidgetId = WidgetId::new("ferma");
pub(crate) const FIX: WidgetId = WidgetId::new("correggi");
/// Apre la scelta della lunghezza nuova.
pub(crate) const LONGER: WidgetId = WidgetId::new("allunga");
pub(crate) const LENGTH: WidgetId = WidgetId::new("lunghezza");
pub(crate) const EXTEND: WidgetId = WidgetId::new("allunga-adesso");
pub(crate) const RESCUE: WidgetId = WidgetId::new("recupera");
pub(crate) const REVIEW: WidgetId = WidgetId::new("rivedi");
pub(crate) const CLOSE: WidgetId = WidgetId::new("chiudi");
/// I Documenti, e poi gli altri dischi.
pub(crate) const TARGET: WidgetId = WidgetId::new("destinazione");
pub(crate) const COPY: WidgetId = WidgetId::new("copia");
pub(crate) const BACK: WidgetId = WidgetId::new("indietro");
pub(crate) const ANYWAY: WidgetId = WidgetId::new("continua-senza-copia");
pub(crate) const KEEP: WidgetId = WidgetId::new("conserva");
pub(crate) const CONFIRM: WidgetId = WidgetId::new("elimina");
pub(crate) const NEXT: WidgetId = WidgetId::new("continua");
pub(crate) const END: WidgetId = WidgetId::new("interrompi");

/// Volume, o spazio libero, da scegliere per dividere un disco.
pub(crate) const PART: WidgetId = WidgetId::new("volume");
pub(crate) const FREE: WidgetId = WidgetId::new("spazio-libero");
pub(crate) const CREATE: WidgetId = WidgetId::new("crea");
pub(crate) const DELETE: WidgetId = WidgetId::new("elimina-volume");
/// Che cosa creare.
pub(crate) const KIND: WidgetId = WidgetId::new("tipo");
/// Nome del volume da creare.
pub(crate) const NAME: WidgetId = WidgetId::new("nome");
pub(crate) const MAKE: WidgetId = WidgetId::new("crea-adesso");
pub(crate) const ERASE: WidgetId = WidgetId::new("elimina-i-file");
pub(crate) const PROCEED: WidgetId = WidgetId::new("prosegui");
pub(crate) const CANCEL: WidgetId = WidgetId::new("annulla");

/// Settori di un MiB.
pub(crate) const MIB: u64 = (1 << 20) / SECTOR;
const SECTOR: u64 = 512;

/// Larghezza di una domanda, con il testo al 100%.
const DIALOG_WIDTH: f32 = 560.0;
/// Spazio in più a destra di un cursore, con il testo al 100%.
const VALUE_WIDTH: f32 = 20.0;
/// Spazio con cui ogni domanda entra nella finestra, con il testo al 100%. Con meno, il suo contenuto scorre.
const COMFORTABLE: (f32, f32) = (600.0, 560.0);

/// Una domanda, o l'avanzamento di un lavoro.
struct Question {
    number: u32,
    title: String,
    texts: Vec<String>,
    /// Scelte tra i testi e i pulsanti.
    choices: Vec<Node>,
    /// Da quello che non cambia nulla.
    buttons: Vec<Node>,
}

fn primary(id: WidgetId, label: &str) -> Node {
    Node::button(id, label, ButtonStyle::Primary)
}

fn secondary(id: WidgetId, label: &str) -> Node {
    Node::button(id, label, ButtonStyle::Secondary)
}

impl Repair {
    pub(crate) fn show(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let area = Rect::new(0.0, 0.0, width, height);
        let factor = theme.text_scale.factor();
        let is_comfortable = width >= COMFORTABLE.0 * factor && height >= COMFORTABLE.1 * factor;
        let sections = (0..).zip(Section::ALL).map(|(index, (section, name))| {
            Node::radio(SECTION.item(index), name, self.section == section).width(Length::Fill)
        });
        let sections = Node::row(sections.collect::<Vec<_>>())
            .gap(base::SPACE_2)
            .width(Length::Fill);
        let content = match self.section {
            Section::Repair => self.show_disks(),
            Section::Split => self.show_parts(is_comfortable),
        };
        let root = Node::column([sections, content])
            .gap(base::SPACE_3)
            .padding(base::SPACE_4)
            .align(Align::Stretch);
        let mut layers = vec![Layer::new(WINDOW, TITLE, area, root)];
        let question = match &self.screen {
            Screen::Disks => match self.show_step(factor) {
                Some(question) => question,
                None => return layers,
            },
            Screen::Working(work) => self.show_work(*work),
            Screen::Outcome => self.show_outcome(),
            Screen::Rescue => self.show_destinations(),
            Screen::Warning => self.show_warning(),
            Screen::Loss(shown) => self.show_loss(shown),
            Screen::Length(length) => self.show_length(*length, factor),
        };
        layers.push(self.show_question(question, (width, height), factor, is_comfortable));
        layers
    }

    fn show_disks(&self) -> Node {
        let mut nodes = vec![Node::paragraph(
            "Il controllo legge soltanto: non cambia nulla sul disco. Prima chiudi i programmi che lo usano.",
            TextRole::Body,
        )];
        if let (Some(message), Screen::Disks) = (&self.message, &self.screen) {
            nodes.push(show_message(message));
        }
        if self.volumes.is_empty() {
            let text = "Nessun disco esterno. Collegane uno: comparirà qui.";
            nodes.push(Node::paragraph(text, TextRole::Body).secondary());
        }
        nodes.extend((0..).zip(&self.volumes).map(|(index, volume)| {
            let detail = if volume.is_supported {
                size(volume.size)
            } else {
                format!("{}, tipo non ancora riparabile", size(volume.size))
            };
            Node::list_item(DISK.item(index), "disks", volume.name.as_str(), detail)
                .selected(self.chosen == Some(volume.target))
                .disabled(!volume.is_supported || self.is_lost)
        }));
        let can_check = self.chosen.is_some() && !self.is_lost;
        nodes.push(
            Node::row([
                Node::spacer().height(Length::Content),
                primary(CHECK, "Controlla").disabled(!can_check),
            ])
            .width(Length::Fill),
        );
        let all = Node::column(nodes).gap(base::SPACE_3).width(Length::Fill);
        // Una domanda sopra ha la propria zona che scorre.
        let scroll = if self.screen == Screen::Disks {
            self.scroll
        } else {
            0.0
        };
        show_list("Dischi esterni", scroll, all)
    }

    fn show_parts(&self, is_comfortable: bool) -> Node {
        let split = &self.split;
        let mut nodes = vec![Node::paragraph(
            "Scegli uno spazio libero per creare un volume, o un volume da eliminare. Gli altri non cambiano.",
            TextRole::Body,
        )];
        if let (Some(message), Step::List) = (&split.message, &split.step) {
            nodes.push(show_message(message));
        }
        if split.drives.is_empty() {
            let text = "Nessun disco esterno. Collegane uno: comparirà qui.";
            nodes.push(Node::paragraph(text, TextRole::Body).secondary());
        }
        let row = |id, name: String, detail: String, part| {
            Node::list_item(id, "disks", name, detail).selected(split.chosen == Some(part))
        };
        let mut count = 0;
        for drive in &split.drives {
            let title = format!("Disco da {}", size(drive.disk.sectors * SECTOR));
            nodes.push(Node::paragraph(title, TextRole::Heading));
            for (index, volume) in (0..).zip(&split.volumes) {
                if volume.disk == drive.disk.number {
                    let part = Part::Volume(volume.target);
                    let detail = format!("Volume, {}", size(volume.size));
                    let item = row(PART.item(index), volume.name.clone(), detail, part);
                    nodes.push(item.disabled(drive.free.is_none()));
                }
            }
            for area in Split::free(drive) {
                let disk = drive.disk.number;
                let part = Part::Free { disk, area };
                let detail = size(area.sectors * SECTOR);
                nodes.push(row(FREE.item(count), "Spazio libero".into(), detail, part));
                count += 1;
            }
            let note = if drive.disk.state == DiskState::Preparing {
                "In preparazione."
            } else if drive.free.is_none() {
                "Questo disco non si può dividere: la sua tabella è di un formato più vecchio, oppure è danneggiata."
            } else {
                continue;
            };
            nodes.push(Node::paragraph(note, TextRole::Caption).secondary());
        }
        let is_volume = matches!(split.chosen, Some(Part::Volume(_)));
        let is_free = matches!(split.chosen, Some(Part::Free { .. }));
        let buttons = [
            secondary(DELETE, "Elimina…").disabled(!is_volume),
            primary(CREATE, "Crea un volume…").disabled(!is_free),
        ];
        let mut below = None;
        if is_comfortable {
            // Restano in vista anche con molti dischi.
            let mut row = vec![Node::spacer().height(Length::Content)];
            row.extend(buttons);
            below = Some(Node::row(row).gap(base::SPACE_2).width(Length::Fill));
        } else {
            nodes.extend(buttons.map(|button| button.width(Length::Fill)));
        }
        let all = Node::column(nodes).gap(base::SPACE_3).width(Length::Fill);
        let scroll = if split.step == Step::List {
            self.scroll
        } else {
            0.0
        };
        let mut content = vec![show_list("Dischi e volumi", scroll, all)];
        content.extend(below);
        Node::column(content)
            .gap(base::SPACE_3)
            .width(Length::Fill)
            .height(Length::Fill)
    }

    /// Domanda aperta mentre si divide un disco.
    fn show_step(&self, factor: f32) -> Option<Question> {
        let question = |title: String, texts, choices, buttons| {
            Some(Question {
                // Ognuna è una domanda diversa.
                number: self.split.questions,
                title,
                texts,
                choices,
                buttons,
            })
        };
        let cancel = secondary(CANCEL, "Indietro");
        match &self.split.step {
            Step::List => None,
            Step::Creating { .. } => question(
                "Creazione del volume".into(),
                vec!["Non togliere il disco. Gli altri volumi non cambiano.".into()],
                Vec::new(),
                Vec::new(),
            ),
            Step::Create(new) => {
                let kinds = [
                    (Format::ExFat, "Per i file, anche con altri sistemi (exFAT)"),
                    (Format::Ext4, "Per le copie di sicurezza di NOVA OS (ext4)"),
                ];
                let mut choices: Vec<_> = kinds
                    .into_iter()
                    .map(|(format, name)| {
                        Node::radio(KIND.item(format as u32), name, new.format == format)
                            .disabled(!new.allows(format))
                    })
                    .collect();
                let (least, most) = new.range();
                let (least, most, chosen) = (least / MIB, most / MIB, new.sectors / MIB);
                choices.extend(show_slider("Dimensione", (least, most, chosen), factor));
                let is_valid = new.label().is_some();
                let problem = "Al massimo 11 lettere, cifre, spazi, punti o trattini, 8 in greco e cirillico.";
                choices.push(
                    Node::field(NAME, "Nome", "Nome, se vuoi", &new.name)
                        .error((!is_valid).then(|| problem.into())),
                );
                question(
                    "Crea un volume".into(),
                    vec![format!(
                        "Usa lo spazio libero di {}. Il volume sarà vuoto.",
                        size(new.area.sectors * SECTOR)
                    )],
                    choices,
                    vec![cancel, primary(MAKE, "Crea").disabled(!is_valid)],
                )
            }
            Step::Delete(removal) => {
                let volume = &removal.volume;
                let mut texts = vec![
                    format!(
                        "Volume di {}. {}",
                        size(volume.size),
                        text::contents(&removal.contents)
                    ),
                    "Eliminandolo si perde tutto ciò che contiene, e NOVA OS non può recuperarlo. Gli altri volumi non cambiano."
                        .into(),
                ];
                if let Contents::Files {
                    has_backups: true, ..
                } = removal.contents
                {
                    texts.push("Attenzione: contiene copie di sicurezza di NOVA OS.".into());
                }
                let choices = vec![
                    Node::radio(KEEP, "Non eliminare", !removal.is_confirmed),
                    Node::radio(
                        ERASE,
                        "Elimina il volume e ciò che contiene",
                        removal.is_confirmed,
                    ),
                ];
                question(
                    format!("Eliminare «{}»?", volume.name),
                    texts,
                    choices,
                    vec![cancel, primary(PROCEED, "Continua")],
                )
            }
        }
    }

    fn show_question(
        &self,
        question: Question,
        (width, height): (f32, f32),
        factor: f32,
        is_comfortable: bool,
    ) -> Layer {
        let Question {
            number,
            title,
            texts,
            choices,
            buttons,
        } = question;
        let id = DIALOG.item(number);
        let mut nodes = vec![Node::paragraph(title.as_str(), TextRole::Heading)];
        nodes.extend(
            texts
                .into_iter()
                .map(|text| Node::paragraph(text, TextRole::Body)),
        );
        nodes.extend(choices);
        if is_comfortable {
            let mut row = vec![Node::spacer().height(Length::Content)];
            row.extend(buttons);
            nodes.push(Node::row(row).gap(base::SPACE_2).width(Length::Fill));
            let root = Node::column(nodes)
                .padding(base::SPACE_4)
                .gap(base::SPACE_3)
                .surface(Surface::Panel);
            let width = (DIALOG_WIDTH * factor).min(width - 2.0 * base::SPACE_4);
            return Layer::dialog(id, title, width, root);
        }
        nodes.extend(buttons.into_iter().map(|button| button.width(Length::Fill)));
        let all = Node::column(nodes).gap(base::SPACE_3).width(Length::Fill);
        let root = Node::column([Node::scroll(DETAILS, title.as_str(), self.scroll, all)])
            .padding(base::SPACE_4)
            .align(Align::Stretch)
            .surface(Surface::Panel);
        let margin = base::SPACE_2;
        let area = Rect::new(margin, margin, width - 2.0 * margin, height - 2.0 * margin);
        Layer::new(id, title, area, root).modality(nova_ui::core::Modality::Dialog)
    }

    fn name(&self) -> &str {
        let current = self.current.as_ref();
        current.map_or("disco", |volume| volume.name.as_str())
    }

    fn show_work(&self, work: Work) -> Question {
        let (title, text, can_stop) = match work {
            Work::Examine => ("Controllo del disco", "Il controllo legge soltanto.", true),
            Work::Rescue => (
                "Copia dei file",
                "I file che si leggono finiscono in una cartella nuova. Il disco danneggiato non cambia.",
                true,
            ),
            Work::Repair => (
                "Correzione del disco",
                "Non togliere il disco. Nessun file viene eliminato.",
                false,
            ),
            Work::Preview => (
                "Prossima parte danneggiata",
                "Provo in memoria che cosa resterebbe. Il disco non cambia.",
                true,
            ),
            Work::Eliminate => (
                "Eliminazione confermata",
                "Non togliere il disco. Riguarda solo ciò che hai appena confermato.",
                false,
            ),
            Work::Extend => (
                "Allungamento del volume",
                "Non togliere il disco. I file restano dove sono.",
                false,
            ),
        };
        let mut texts = vec![text.to_owned()];
        texts.extend(self.progress());
        Question {
            number: 0,
            title: format!("{title} «{}»", self.name()),
            texts,
            choices: Vec::new(),
            buttons: can_stop
                .then(|| secondary(STOP, "Interrompi"))
                .into_iter()
                .collect(),
        }
    }

    fn show_outcome(&self) -> Question {
        let state = &self.state;
        let mut texts: Vec<String> = self.message.iter().cloned().collect();
        let losses = state.losses;
        let fixable = self.fixable();
        let is_known = state.examination != 0;
        if is_known {
            texts.push(match (losses, fixable) {
                (0, 0) => "Il disco è a posto: nessun problema.".into(),
                (0, _) => format!(
                    "{} senza perdere nulla.",
                    count(
                        fixable.into(),
                        "problema si può correggere",
                        "problemi si possono correggere"
                    )
                ),
                (_, 0) => count(
                    losses.into(),
                    "parte non si può recuperare.",
                    "parti non si possono recuperare.",
                ),
                (_, _) => format!(
                    "{}, {} senza perdere nulla.",
                    count(
                        losses.into(),
                        "parte non si può recuperare",
                        "parti non si possono recuperare"
                    ),
                    count(
                        fixable.into(),
                        "altro problema si corregge",
                        "altri problemi si correggono"
                    )
                ),
            });
        }
        if self.is_healthy() && state.is_short {
            texts.push("Una parte dello spazio del volume non si usa ancora, forse perché un allungamento è stato interrotto.".into());
        }
        if state.is_pending && losses > 0 {
            texts.push("Il disco è stato tolto senza chiuderlo: prima di decidere sulle parti irrecuperabili va corretto.".into());
        }
        if state.is_partial {
            texts.push(
                "Altre parti danneggiate si conosceranno solo dopo aver risolto queste.".into(),
            );
        }
        if let (Some(rescue), Some(place)) = (&state.rescue, &self.rescued) {
            texts.push(show_rescue(rescue, place));
        }
        if losses > 0 {
            match state.backups {
                Backups::Present => texts.push("Attenzione: su questo disco ci sono copie di sicurezza di NOVA OS. Eliminando una loro parte, da qualche copia può non essere più possibile ripristinare tutto.".into()),
                Backups::Unknown => texts.push("Non si riesce a capire se sul disco ci sono copie di sicurezza di NOVA OS.".into()),
                Backups::Absent => {}
            }
        }
        if state.eliminated > 0 {
            texts.push(format!(
                "Hai confermato {}. Il rapporto è nei Documenti: «{}».",
                count(state.eliminated.into(), "eliminazione", "eliminazioni"),
                self.report
            ));
        }
        let mut buttons = vec![secondary(CLOSE, "Lascia il disco")];
        if !is_known || losses > 0 || fixable > 0 {
            buttons.push(secondary(RESCUE, "Copia i file…"));
        }
        if self.can_review() {
            buttons.push(secondary(REVIEW, "Rivedi le parti…"));
        }
        if self.can_extend() {
            let label = if self.lengths.is_some() {
                "Allunga…"
            } else {
                "Completa…"
            };
            buttons.push(secondary(LONGER, label));
        }
        if fixable > 0 {
            buttons.push(primary(FIX, "Correggi"));
        }
        Question {
            // Diverso dopo ogni lavoro: chi usa il lettore dello schermo sente ogni esito, anche se il lavoro è finito
            // prima di comparire.
            number: u32::MAX - self.works,
            title: format!("Esito del controllo di «{}»", self.name()),
            texts,
            choices: Vec::new(),
            buttons,
        }
    }

    fn show_destinations(&self) -> Question {
        let mut texts: Vec<String> = self.message.iter().cloned().collect();
        texts.push(
            "Copio tutto ciò che si legge in una cartella nuova. Il disco danneggiato non cambia."
                .into(),
        );
        let is_chosen = self.destination == Destination::Documents;
        let mut choices = vec![Node::radio(TARGET, "Nei miei Documenti", is_chosen)];
        choices.extend((1..).zip(self.destinations()).map(|(index, volume)| {
            let is_chosen = self.destination == Destination::Volume(volume.target);
            let label = format!("{}, {}", volume.name, size(volume.size));
            Node::radio(TARGET.item(index), label, is_chosen)
        }));
        Question {
            number: 2,
            title: format!("Dove copiare i file di «{}»?", self.name()),
            texts,
            choices,
            buttons: vec![secondary(BACK, "Indietro"), primary(COPY, "Copia")],
        }
    }

    fn show_warning(&self) -> Question {
        let text = if self.state.rescue.is_some() {
            "Alcuni file non sono stati copiati, perché non c'era più posto. Conviene ripetere la copia su un altro disco."
        } else {
            "I file di questo disco non sono ancora stati copiati altrove. Conviene farlo adesso, finché si leggono."
        };
        let also = "Poi vedrai le parti irrecuperabili una alla volta. Nulla si elimina senza la tua conferma.";
        Question {
            number: 3,
            title: "Prima copia i file".into(),
            texts: vec![text.into(), also.into()],
            choices: Vec::new(),
            buttons: vec![
                secondary(BACK, "Indietro"),
                secondary(ANYWAY, "Continua senza copia"),
                primary(RESCUE, "Copia i file…"),
            ],
        }
    }

    fn show_length(&self, length: u64, factor: f32) -> Question {
        let current = self.current.as_ref().map_or(0, |volume| volume.size);
        let mut texts = Vec::new();
        let mut choices = Vec::new();
        if let Some((least, most)) = self.lengths {
            texts.push(format!(
                "Adesso è di {}. Può usare lo spazio libero che lo segue, fino a {}.",
                size(current),
                size(most)
            ));
            let mib = |bytes: u64| bytes >> 20;
            let range = (mib(least), mib(most), mib(length));
            choices = show_slider("Lunghezza nuova", range, factor);
        } else {
            texts.push(format!(
                "Il volume resta di {}, e userà anche lo spazio che adesso manca.",
                size(current)
            ));
        }
        texts.push(
            "I file restano dove sono. Prima di cominciare chiudi gli altri volumi dello stesso disco, e non toglierlo fino alla fine."
                .into(),
        );
        let is_longer = self.lengths.is_some();
        if is_longer {
            texts.push("Un volume allungato non si può più accorciare.".into());
        }
        let label = if is_longer { "Allunga" } else { "Completa" };
        Question {
            // I numeri più grandi sono delle perdite.
            number: 1,
            title: format!("{label} «{}»", self.name()),
            texts,
            choices,
            buttons: vec![secondary(BACK, "Indietro"), primary(EXTEND, label)],
        }
    }

    fn show_loss(&self, shown: &Shown) -> Question {
        let place = format!("{} di {}", shown.index + 1, self.state.losses);
        let title = match shown.paths.first() {
            Some(path) => format!("«{}», {place}", text::name(path)),
            None if shown.entry.number == 0 => format!("Ultime modifiche del disco, {place}"),
            None => format!("File senza nome, {place}"),
        };
        let list = |paths: &[String], total: u32| {
            let mut text = paths.join(", ");
            let others = total.saturating_sub(paths.len() as u32);
            if others > 0 {
                text.push_str(&format!(" e altri {others}"));
            }
            text
        };
        let [own, others] = shown.entry.paths;
        let mut texts = Vec::new();
        if !shown.paths.is_empty() {
            texts.push(format!("Posizione: {}", list(&shown.paths, own)));
        } else if shown.entry.number != 0 {
            texts.push(format!(
                "Posizione sconosciuta, numero {}",
                shown.entry.number
            ));
        }
        texts.push(text::damage(&shown.entry));
        texts.push(match (&shown.preview, shown.refusal) {
            (Some(preview), _) => text::effect(preview.effect),
            (None, Some(refusal)) => text::failure(refusal).into(),
            (None, None) => String::new(),
        });
        if !shown.shared.is_empty() {
            texts.push(format!("In comune con: {}", list(&shown.shared, others)));
        }
        texts.retain(|text| !text.is_empty());
        let mut choices = vec![Node::radio(KEEP, "Non eliminare", !shown.is_confirmed)];
        if let Some(preview) = &shown.preview {
            let label = text::confirm(preview.effect);
            choices.push(Node::radio(CONFIRM, label, shown.is_confirmed));
        }
        Question {
            // Ognuna è una domanda diversa.
            number: 4 + shown.preview.map_or(0, |preview| preview.ticket),
            title,
            texts,
            choices,
            buttons: vec![secondary(END, "Smetti"), primary(NEXT, "Continua")],
        }
    }
}

fn show_message(message: &str) -> Node {
    Node::column([Node::paragraph(message, TextRole::Body)])
        .padding(base::SPACE_3)
        .width(Length::Fill)
        .surface(Surface::Card)
}

fn show_list(name: &str, scroll: f32, all: Node) -> Node {
    Node::column([Node::scroll(LIST, name, scroll, all)])
        .width(Length::Fill)
        .height(Length::Fill)
}

/// Scelta di una lunghezza in MiB, tra la minima e la massima. Assente se è una sola.
fn show_slider(label: &str, (least, most, chosen): (u64, u64, u64), factor: f32) -> Vec<Node> {
    let steps = most.saturating_sub(least);
    if steps == 0 {
        return Vec::new();
    }
    let position = chosen.saturating_sub(least) as f32 / steps as f32;
    let slider = Node::slider(LENGTH, label, position)
        .steps(steps.min(20) as u16)
        .value_text(size(chosen << 20));
    // Una lunghezza occupa più posto di una percentuale.
    let rest = Node::spacer()
        .width(Length::Fixed(VALUE_WIDTH * factor))
        .height(Length::Content);
    vec![
        Node::paragraph(label, TextRole::Body),
        Node::row([slider, rest]).width(Length::Fill),
    ]
}

fn show_rescue(rescue: &Rescue, place: &str) -> String {
    let mut text = format!(
        "Copiati {}, {}, {place}.",
        count(rescue.files, "file", "file"),
        size(rescue.bytes)
    );
    if rescue.to_check > 0 {
        text.push_str(&format!(
            " Il rapporto accanto ai file ne elenca {} da controllare, perché non uguali agli originali.",
            rescue.to_check
        ));
    }
    if rescue.too_large > 0 {
        text.push_str(&format!(
            " Per mancanza di posto {}: ripeti la copia su un altro disco.",
            count(
                rescue.too_large,
                "file non è stato copiato",
                "file non sono stati copiati"
            )
        ));
    }
    text
}
