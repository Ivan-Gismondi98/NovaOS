//! Stato della finestra.

use std::time::Duration;

use nova_disk_repair::protocol::{
    Destination, Entry, Failure, Kept, PathList, Phase, Preview, Reply, Request, State, Target,
};
use nova_ui::core::{Action, Layer, WidgetId};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{Application, size};

use nova_volumes::Label;
use nova_volumes::external::{Area, Disk, Format};

use crate::split::{Contents, Drive, Split, Step};
use crate::text;
use crate::view::{
    ANYWAY, BACK, CANCEL, CHECK, CLOSE, CONFIRM, COPY, DETAILS, DISK, END, EXTEND, FIX, KEEP,
    LENGTH, LIST, LONGER, MAKE, NAME, NEXT, RESCUE, REVIEW, SECTION, STOP, TARGET,
};

pub const TITLE: &str = "RustyDisks";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (760, 600);
pub const MINIMUM: (u32, u32) = (480, 400);

/// Tra uno sguardo ai dischi e l'altro.
const LOOK: Duration = Duration::from_secs(1);
/// Tra una domanda e l'altra durante un lavoro.
const FOLLOW: Duration = Duration::from_millis(100);
/// Percorsi di una perdita da mostrare: degli altri si dice quanti sono.
const MAX_PATHS: u32 = 4;
const SECTOR: u64 = 512;
const MIB: u64 = 1 << 20;
/// Di meno non si propone: può non bastare per descrivere lo spazio nuovo.
const LEAST: u64 = 8 * MIB;
const LOST: &str = "Il servizio che ripara i dischi si è interrotto. Chiudi RustyDisks, aprilo di nuovo e ripeti il controllo.";

/// Volume di un disco esterno collegato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// Può averlo scelto chiunque: serve a riconoscere il disco.
    pub name: String,
    pub target: Target,
    /// Numero del disco che lo contiene.
    pub disk: u32,
    /// In byte.
    pub size: u64,
    /// Falso se è di un tipo che non si sa riparare.
    pub is_supported: bool,
}

/// Dischi esterni, e servizio che li ripara.
pub trait Disks {
    fn volumes(&mut self) -> Vec<Volume>;

    /// Dischi esterni, anche vuoti.
    fn drives(&mut self) -> Vec<Drive>;

    /// Crea un volume vuoto. Il disco si sta preparando finché non è pronto.
    fn create(
        &mut self,
        disk: &Disk,
        area: &Area,
        format: Format,
        label: &Label,
    ) -> Result<(), Failure>;

    /// **Elimina un volume e i suoi file.**
    fn delete(&mut self, target: &Target) -> Result<(), Failure>;

    /// Che cosa contiene un volume. Poi nessuno lo usa.
    fn contents(&mut self, target: &Target) -> Contents;

    /// Byte a cui si può portare un volume nello spazio libero che lo segue. `None` se non si può allungare.
    fn room(&mut self, target: &Target) -> Option<u64>;

    /// `None` se il servizio non risponde più.
    fn ask(&mut self, request: &Request) -> Option<Reply>;
}

/// Lavoro del servizio che la finestra attende.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Work {
    Examine,
    Rescue,
    Repair,
    Preview,
    Eliminate,
    Extend,
}

/// Una perdita che l'utente ha deciso di conservare com'è.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Decided {
    entry: Entry,
    path: Option<String>,
}

/// Una perdita da mostrare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) index: u32,
    pub(crate) entry: Entry,
    pub(crate) paths: Vec<String>,
    /// File con cui ha parti in comune.
    pub(crate) shared: Vec<String>,
    /// Che cosa succede confermando. Assente finché non si sa, e se non si può eliminare.
    pub(crate) preview: Option<Preview>,
    /// Perché non si può eliminare.
    pub(crate) refusal: Option<Failure>,
    /// L'utente ha scelto di confermare. Ogni perdita comincia da «Non eliminare».
    pub(crate) is_confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Screen {
    /// Scelta del disco.
    Disks,
    Working(Work),
    /// Esito del controllo e di ciò che è seguito.
    Outcome,
    /// Scelta di dove copiare i file.
    Rescue,
    /// Prima di eliminare conviene copiare.
    Warning,
    Loss(Shown),
    /// Scelta della lunghezza nuova, in byte.
    Length(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Repair,
    Split,
}

impl Section {
    pub(crate) const ALL: [(Self, &'static str); 2] = [
        (Self::Repair, "Controlla e ripara"),
        (Self::Split, "Dividi in volumi"),
    ];
}

pub struct Repair {
    pub(crate) section: Section,
    pub(crate) split: Split,
    disks: Box<dyn Disks>,
    pub(crate) volumes: Vec<Volume>,
    pub(crate) chosen: Option<Target>,
    /// Volume affidato al servizio.
    pub(crate) current: Option<Volume>,
    pub(crate) state: State,
    /// Lunghezze a cui si può portare il volume integro, in byte: da un multiplo di 1 MiB a un altro.
    pub(crate) lengths: Option<(u64, u64)>,
    pub(crate) screen: Screen,
    /// Lavori iniziati.
    pub(crate) works: u32,
    /// Perdita di cui si attende la prova.
    pending: Option<Shown>,
    kept: Vec<Decided>,
    /// L'utente sa che non tutti i file sono stati copiati.
    is_warned: bool,
    pub(crate) destination: Destination,
    /// Dove sono finiti i file dell'ultimo recupero.
    pub(crate) rescued: Option<String>,
    /// Nome del rapporto delle eliminazioni.
    pub(crate) report: String,
    pub(crate) message: Option<String>,
    pub(crate) scroll: f32,
    /// Il servizio non c'è più.
    pub(crate) is_lost: bool,
}

impl Repair {
    #[must_use]
    pub fn new(mut disks: Box<dyn Disks>) -> Self {
        let volumes = disks.volumes();
        let mut repair = Self {
            section: Section::Repair,
            split: Split::new(),
            disks,
            volumes,
            chosen: None,
            current: None,
            state: State::default(),
            lengths: None,
            screen: Screen::Disks,
            works: 0,
            pending: None,
            kept: Vec::new(),
            is_warned: false,
            destination: Destination::Documents,
            rescued: None,
            report: String::new(),
            message: None,
            scroll: 0.0,
            is_lost: false,
        };
        repair.choose_first();
        repair
    }

    /// Se c'è un solo disco da poter riparare è già scelto.
    fn choose_first(&mut self) {
        let mut supported = self.volumes.iter().filter(|volume| volume.is_supported);
        if let (Some(volume), None) = (supported.next(), supported.next()) {
            self.chosen = Some(volume.target);
        }
    }

    fn look(&mut self) -> bool {
        let volumes = self.disks.volumes();
        if volumes == self.volumes {
            return false;
        }
        self.volumes = volumes;
        let is_there = |target: Target| self.volumes.iter().any(|volume| volume.target == target);
        self.chosen = self.chosen.filter(|target| is_there(*target));
        if let Destination::Volume(target) = self.destination
            && !is_there(target)
        {
            self.destination = Destination::Documents;
        }
        if self.chosen.is_none() {
            self.choose_first();
        }
        true
    }

    /// Volumi di altri dischi, su cui si può copiare.
    pub(crate) fn destinations(&self) -> impl Iterator<Item = &Volume> {
        let disk = self.current.as_ref().map(|volume| volume.disk);
        let volumes = self.volumes.iter();
        volumes.filter(move |volume| Some(volume.disk) != disk)
    }

    /// Senza il servizio non si può fare altro.
    fn ask(&mut self, request: &Request) -> Option<Reply> {
        let reply = self.disks.ask(request);
        if reply.is_none() {
            self.is_lost = true;
            self.leave(Some(LOST.into()));
        }
        reply
    }

    fn start(&mut self, work: Work, request: &Request) {
        self.works += 1;
        self.message = None;
        self.scroll = 0.0;
        match self.ask(request) {
            Some(Reply::Done) => {
                self.screen = Screen::Working(work);
                // Il primo stato è quello di adesso, non dell'ultimo lavoro.
                self.read_state();
            }
            Some(Reply::Failed(failure)) => self.end(work, Some(failure)),
            Some(_) => self.end(work, Some(Failure::Request)),
            None => {}
        }
    }

    fn read_state(&mut self) {
        if let Some(Reply::State(state)) = self.ask(&Request::State) {
            self.state = state;
        }
    }

    /// Torna alla scelta del disco. Quello di prima si può di nuovo usare.
    fn leave(&mut self, message: Option<String>) {
        if self.current.take().is_some() && !self.is_lost {
            // Se intanto il servizio è finito lo dirà la prossima richiesta.
            let _ = self.disks.ask(&Request::Close);
        }
        self.state = State::default();
        self.lengths = None;
        self.screen = Screen::Disks;
        self.pending = None;
        self.kept.clear();
        self.is_warned = false;
        self.rescued = None;
        self.report.clear();
        self.message = message;
        self.scroll = 0.0;
        self.look();
    }

    fn examine(&mut self) {
        let chosen = self.volumes.iter();
        let mut chosen = chosen.filter(|volume| Some(volume.target) == self.chosen);
        let Some(volume) = chosen.next().filter(|volume| volume.is_supported).cloned() else {
            return;
        };
        let target = volume.target;
        self.current = Some(volume);
        self.start(Work::Examine, &Request::Examine(target));
    }

    /// Un volume allungato ha un altro collegamento.
    fn find_again(&mut self) {
        if let Some(current) = &mut self.current
            && let Some(volume) =
                (self.volumes.iter()).find(|new| new.target.id == current.target.id)
        {
            *current = volume.clone();
            self.chosen = Some(current.target);
        }
    }

    /// Vero se il volume è integro.
    pub(crate) fn is_healthy(&self) -> bool {
        self.state.examination != 0 && self.state.problems == 0 && !self.state.is_pending
    }

    fn measure(&mut self) {
        self.lengths = None;
        let volume = self.current.as_ref().filter(|_| self.is_healthy());
        let Some((target, size)) = volume.map(|volume| (volume.target, volume.size)) else {
            return;
        };
        let least = (size + LEAST).next_multiple_of(MIB);
        let most = self.disks.room(&target).map(|room| room / MIB * MIB);
        self.lengths = most.filter(|most| *most >= least).map(|most| (least, most));
    }

    /// Vero se si può proporre di allungare il volume, o di completare un allungamento.
    pub(crate) fn can_extend(&self) -> bool {
        self.is_healthy() && (self.state.is_short || self.lengths.is_some())
    }

    fn set_length(&mut self, position: f32) {
        if let (Screen::Length(length), Some((least, most))) = (&mut self.screen, self.lengths) {
            let steps = (most - least) / MIB;
            let step = (steps as f64 * f64::from(position)).round() as u64;
            *length = least + step.min(steps) * MIB;
        }
    }

    /// Un lavoro è finito.
    fn end(&mut self, work: Work, failure: Option<Failure>) {
        self.look();
        if work == Work::Extend {
            self.find_again();
        }
        self.settle(work, failure);
        if self.screen == Screen::Outcome {
            self.measure();
        }
    }

    fn settle(&mut self, work: Work, failure: Option<Failure>) {
        let target = self.current.as_ref().map(|volume| volume.target);
        let is_there = self
            .volumes
            .iter()
            .any(|volume| Some(volume.target) == target);
        if !is_there || failure == Some(Failure::Missing) {
            let failure = text::failure(Failure::Missing);
            let mut message = failure.to_owned();
            if work == Work::Eliminate {
                message.push_str(" L'ultima eliminazione può non essere finita: il rapporto nei Documenti dice quale era.");
            }
            if work == Work::Extend {
                message.push_str(" Se il volume non è stato allungato del tutto, dopo il controllo potrai completarlo.");
            }
            return self.leave(Some(message));
        }
        let message = failure.map(|failure| text::failure(failure).to_owned());
        match (work, failure) {
            (Work::Examine, None) => self.screen = Screen::Outcome,
            // Senza l'esame si possono comunque copiare i file.
            (Work::Examine, Some(Failure::Disk)) => {
                self.screen = Screen::Outcome;
                self.message = message;
            }
            (Work::Examine, Some(_)) => self.leave(message),
            (Work::Rescue, None) => {
                self.remember_folder();
                self.screen = Screen::Outcome;
            }
            (Work::Rescue, Some(failure)) => {
                self.screen = if failure == Failure::Stopped {
                    Screen::Outcome
                } else {
                    Screen::Rescue
                };
                self.message = if failure == Failure::Stopped {
                    Some("Copia interrotta. I file già copiati restano in una cartella che si chiama «incompleto».".into())
                } else {
                    message
                };
            }
            (Work::Repair, _) => {
                self.screen = Screen::Outcome;
                self.message = message.or_else(|| Some("Correzione finita.".into()));
            }
            (Work::Extend, None) => {
                self.screen = Screen::Outcome;
                let length = self.current.as_ref().map_or(0, |volume| volume.size);
                self.message = Some(format!("Fatto: il volume adesso è di {}.", size(length)));
            }
            (Work::Extend, Some(failure)) => {
                let message = Some(text::extension(failure).to_owned());
                // Il servizio può averlo dovuto lasciare.
                if self.state.phase == Phase::Idle {
                    return self.leave(message);
                }
                self.screen = Screen::Outcome;
                self.message = message;
            }
            (Work::Preview, None) => self.show_preview(),
            (Work::Preview, Some(Failure::Unsupported | Failure::Full)) => {
                let Some(mut shown) = self.pending.take() else {
                    self.screen = Screen::Outcome;
                    return;
                };
                shown.refusal = failure;
                self.screen = Screen::Loss(shown);
            }
            (Work::Preview, Some(_)) => {
                self.screen = Screen::Outcome;
                self.message = message.filter(|_| failure != Some(Failure::Stopped));
            }
            (Work::Eliminate, failure) => {
                if let Some(Reply::Text(name)) = self.ask(&Request::Report) {
                    self.report = name;
                }
                match failure {
                    _ if self.is_lost => {}
                    None => self.review(),
                    Some(_) => {
                        self.screen = Screen::Outcome;
                        self.message = message;
                    }
                }
            }
        }
    }

    fn remember_folder(&mut self) {
        let place = match self.destination {
            Destination::Documents => "nei Documenti".to_owned(),
            Destination::Volume(target) => {
                let mut volumes = self.volumes.iter();
                let volume = volumes.find(|volume| volume.target == target);
                volume.map_or_else(
                    || "sull'altro disco".into(),
                    |volume| format!("su «{}»", volume.name),
                )
            }
        };
        if let Some(Reply::Text(folder)) = self.ask(&Request::Folder) {
            self.rescued = Some(format!("nella cartella «{folder}» {place}"));
        }
    }

    /// Mostra la prossima perdita su cui l'utente non ha ancora deciso, dopo averne provato l'eliminazione.
    fn review(&mut self) {
        for index in 0..self.state.losses {
            let Some(shown) = self.read_loss(index) else {
                if !self.is_lost {
                    self.screen = Screen::Outcome;
                    self.message = Some(text::failure(Failure::Changed).into());
                }
                return;
            };
            let kept = Decided {
                entry: shown.entry,
                path: shown.paths.first().cloned(),
            };
            // Prima delle altre vanno completate le modifiche in sospeso.
            let must_wait = self.state.is_pending && shown.entry.damage != Kept::Journal;
            if must_wait || self.kept.contains(&kept) {
                continue;
            }
            let request = Request::Preview {
                examination: self.state.examination,
                index,
            };
            self.pending = Some(shown);
            self.start(Work::Preview, &request);
            return;
        }
        self.screen = Screen::Outcome;
        self.scroll = 0.0;
    }

    /// `None` se l'esame non vale più.
    fn read_loss(&mut self, index: u32) -> Option<Shown> {
        let examination = self.state.examination;
        let entry = match self.ask(&Request::Loss { examination, index })? {
            Reply::Loss(entry) => entry,
            _ => return None,
        };
        let mut lists = [Vec::new(), Vec::new()];
        for ((list, count), paths) in [PathList::Own, PathList::Shared]
            .into_iter()
            .zip(entry.paths)
            .zip(&mut lists)
        {
            for place in 0..count.min(MAX_PATHS) {
                let request = Request::Path {
                    examination,
                    index,
                    list,
                    place,
                };
                match self.ask(&request)? {
                    Reply::Path { is_whole, bytes } => paths.push(text::path(&bytes, is_whole)),
                    _ => return None,
                }
            }
        }
        let [paths, shared] = lists;
        Some(Shown {
            index,
            entry,
            paths,
            shared,
            preview: None,
            refusal: None,
            is_confirmed: false,
        })
    }

    fn show_preview(&mut self) {
        let index = self.pending.as_ref().map(|shown| shown.index);
        let preview = self.state.preview;
        let preview = preview.filter(|preview| Some(preview.index) == index);
        self.screen = match (self.pending.take(), preview) {
            (Some(mut shown), Some(preview)) => {
                shown.preview = Some(preview);
                Screen::Loss(shown)
            }
            _ => Screen::Outcome,
        };
    }

    /// L'utente ha deciso sulla perdita mostrata.
    fn decide(&mut self) {
        let Screen::Loss(shown) = &self.screen else {
            return;
        };
        if let (true, Some(preview)) = (shown.is_confirmed, shown.preview) {
            let ticket = preview.ticket;
            self.start(Work::Eliminate, &Request::Eliminate { ticket });
            return;
        }
        self.kept.push(Decided {
            entry: shown.entry,
            path: shown.paths.first().cloned(),
        });
        self.review();
    }

    /// Vero se conviene avvisare prima della prima eliminazione.
    pub(crate) fn needs_warning(&self) -> bool {
        self.state.rescue.is_none_or(|rescue| rescue.too_large > 0)
    }

    /// Perdite che si possono esaminare adesso.
    pub(crate) fn can_review(&self) -> bool {
        self.state.losses > 0
    }

    /// Problemi che si correggono senza perdere nulla.
    pub(crate) fn fixable(&self) -> u32 {
        let others = self.state.problems.saturating_sub(self.state.losses);
        others.max(self.state.is_pending.into())
    }

    /// Vero se una domanda copre la scelta della sezione.
    fn is_asking(&self) -> bool {
        self.screen != Screen::Disks || self.split.step != Step::List
    }

    fn open_section(&mut self, section: Section) {
        self.section = section;
        self.scroll = 0.0;
        self.message = None;
        self.split.message = None;
        self.look();
        self.split.look(&mut *self.disks);
    }

    fn activate(&mut self, id: WidgetId) {
        let mut sections = (0..).zip(Section::ALL);
        if let Some((_, (section, _))) = sections.find(|(index, _)| SECTION.item(*index) == id) {
            if !self.is_asking() {
                self.open_section(section);
            }
            return;
        }
        if self.section == Section::Split {
            return self.split.activate(id, &mut *self.disks);
        }
        if self.is_lost {
            return;
        }
        match (&mut self.screen, id) {
            (Screen::Disks, CHECK) => self.examine(),
            (Screen::Working(_), STOP) => {
                self.ask(&Request::Stop);
            }
            (Screen::Outcome, FIX) => self.start(Work::Repair, &Request::Repair),
            (Screen::Outcome, RESCUE) | (Screen::Warning, RESCUE) => {
                self.screen = Screen::Rescue;
                self.message = None;
            }
            (Screen::Outcome, REVIEW) => {
                self.message = None;
                // Chi ricomincia può cambiare idea.
                self.kept.clear();
                if self.needs_warning() && !self.is_warned {
                    self.screen = Screen::Warning;
                } else {
                    self.review();
                }
            }
            (Screen::Outcome, LONGER) => {
                let size = self.current.as_ref().map_or(0, |volume| volume.size);
                self.message = None;
                self.scroll = 0.0;
                self.screen = Screen::Length(self.lengths.map_or(size, |(_, most)| most));
            }
            (Screen::Length(length), EXTEND) => {
                // Senza altro spazio si completa fino alla lunghezza attuale.
                let sectors = *length / SECTOR;
                self.start(Work::Extend, &Request::Extend { sectors });
            }
            (Screen::Outcome, CLOSE) => self.leave(None),
            (Screen::Warning, ANYWAY) => {
                self.is_warned = true;
                self.review();
            }
            (Screen::Warning | Screen::Rescue | Screen::Length(_), BACK)
            | (Screen::Loss(_), END) => {
                self.screen = Screen::Outcome;
                self.message = None;
            }
            (Screen::Rescue, COPY) => {
                self.rescued = None;
                self.start(Work::Rescue, &Request::Rescue(self.destination));
            }
            (Screen::Loss(shown), KEEP) => shown.is_confirmed = false,
            (Screen::Loss(shown), CONFIRM) => shown.is_confirmed = shown.preview.is_some(),
            (Screen::Loss(_), NEXT) => self.decide(),
            (Screen::Disks, _) => {
                let mut volumes = (0..).zip(&self.volumes);
                if let Some((_, volume)) = volumes.find(|(index, _)| DISK.item(*index) == id) {
                    self.chosen = Some(volume.target);
                    self.message = None;
                }
            }
            (Screen::Rescue, TARGET) => self.destination = Destination::Documents,
            (Screen::Rescue, _) => {
                let found = (1..)
                    .zip(self.destinations())
                    .find(|(index, _)| TARGET.item(*index) == id);
                if let Some(target) = found.map(|(_, volume)| volume.target) {
                    self.destination = Destination::Volume(target);
                }
            }
            _ => {}
        }
    }

    /// Ciò che si sa del lavoro in corso.
    pub(crate) fn progress(&self) -> Option<String> {
        let is_copying = self.screen == Screen::Working(Work::Rescue);
        is_copying.then(|| format!("Copiati finora: {}.", size(self.state.copied)))
    }
}

impl Application for Repair {
    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        self.show(theme, width, height)
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(id) => self.activate(id),
            Action::SetValue(LENGTH, position) => match &mut self.split.step {
                Step::Create(new) => new.set_length(position),
                _ => self.set_length(position),
            },
            Action::Edit(NAME, command) => {
                if let Step::Create(new) = &mut self.split.step {
                    new.name.apply(command);
                }
            }
            Action::Submit(NAME) => self.activate(MAKE),
            Action::Scroll(LIST | DETAILS, offset) => self.scroll = offset,
            // Uscire da una domanda non conferma nulla.
            Action::Dismiss(_) if self.section == Section::Split => self.activate(CANCEL),
            Action::Dismiss(_) => match self.screen {
                Screen::Outcome => self.activate(CLOSE),
                Screen::Loss(_) => self.activate(END),
                Screen::Warning | Screen::Rescue | Screen::Length(_) => self.activate(BACK),
                Screen::Working(_) | Screen::Disks => {}
            },
            _ => {}
        }
    }

    fn pause(&self) -> Option<Duration> {
        Some(match self.screen {
            Screen::Working(_) => FOLLOW,
            _ if self.split.is_working() => FOLLOW,
            _ => LOOK,
        })
    }

    fn work(&mut self) -> bool {
        if self.section == Section::Split {
            return self.split.work(&mut *self.disks);
        }
        let Screen::Working(work) = self.screen else {
            return self.look();
        };
        self.read_state();
        if !self.is_lost && matches!(self.state.phase, Phase::Idle | Phase::Ready) {
            self.end(work, self.state.failure);
        }
        true
    }
}
