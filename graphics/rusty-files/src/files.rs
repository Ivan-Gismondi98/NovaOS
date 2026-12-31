//! Stato della finestra e azioni dell'utente.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use nova_app_protocol::{FilesPage, Order};
use nova_pictures::Step;
use nova_ui::core::{Action, Layer, Point, TextEdit, WidgetId};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{Application, Cargo, Drag, Load, Shortcut};
use nova_volumes::Label;

use crate::archive::{Pack, Unpack, is_archive};
use crate::disks::{Content, Disk, Disks};
use crate::folder::{self, Finder, Item, Preview};
use crate::text;
use crate::thumbnails::Thumbnails;
use crate::tidy::{self, Plan, Tidied};
use crate::transfer::{Done, Failure, Kind, Transfer, clean, free_name, remove, save_folder};
use crate::trash::{Trash, Trashed};
use crate::view::{
    BACK, CANCEL, CHOOSE, CLOSE_TAB, COMMAND, CONFIRM, Command, DIALOG, DISK, DOCUMENTS, FORWARD,
    ITEM, LIST, MAX_SHOWN, NAME, NEW_TAB, PLAN, PREPARE, PREVIEW, REFRESH, REPAIR, SEARCH, STOP,
    TAB, TRASH, UP,
};

pub const TITLE: &str = "RustyFiles";
/// Dimensioni della finestra, in punti.
pub const SIZE: (u32, u32) = (1040, 640);
pub const MINIMUM: (u32, u32) = (640, 440);

/// Ogni quanto si cercano i dischi collegati e tolti, e i file aggiunti da altre applicazioni.
const LOOK: Duration = Duration::from_secs(2);
/// Lo stesso, mentre se ne prepara uno.
const LOOK_SOON: Duration = Duration::from_millis(250);
/// Con più elementi la cartella non si controlla da sola: rileggerla spesso costerebbe troppo.
const MAX_FOLLOWED: usize = 1000;
pub(crate) const MAX_TABS: usize = 6;
const MAX_UNDO: usize = 50;

/// Che cosa mostra una scheda.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Folder(PathBuf),
    Trash,
}

pub(crate) struct Tab {
    pub(crate) place: Place,
    pub(crate) back: Vec<Place>,
    pub(crate) forward: Vec<Place>,
    pub(crate) items: Vec<Item>,
    /// Percorsi scelti.
    pub(crate) selected: BTreeSet<PathBuf>,
    pub(crate) search: TextEdit,
    /// Ricerca in corso o finita: gli elementi sono quelli trovati.
    pub(crate) finder: Option<Finder>,
    /// Anteprima del solo file scelto.
    pub(crate) preview: Option<Preview>,
    pub(crate) scroll: f32,
    pub(crate) preview_scroll: f32,
}

impl Tab {
    fn new(place: Place) -> Self {
        Self {
            place,
            back: Vec::new(),
            forward: Vec::new(),
            items: Vec::new(),
            selected: BTreeSet::new(),
            search: TextEdit::default(),
            finder: None,
            preview: None,
            scroll: 0.0,
            preview_scroll: 0.0,
        }
    }
}

/// Nome di un volume nuovo, anche vuoto. `None` se non è valido.
pub(crate) fn label(name: &TextEdit) -> Option<Label> {
    Label::new(name.text().trim())
}

/// Domanda aperta sopra alla finestra.
#[derive(Debug)]
pub(crate) enum Dialog {
    NewFolder(TextEdit, Option<String>),
    Rename(PathBuf, TextEdit, Option<String>),
    /// Eliminazione definitiva: non si può annullare.
    Destroy(Vec<Trashed>),
    /// Lo stesso, su un disco esterno.
    Erase(Vec<PathBuf>),
    /// Il disco verrà cancellato, e il volume nuovo avrà questo nome.
    Prepare(Disk, TextEdit),
    /// Si chiude la finestra durante una copia.
    Leave,
    /// Riordino di una cartella, con l'ultimo già fatto e quanto è scorso l'elenco.
    Tidy(Plan, Option<String>, f32),
}

/// Lavoro in corso.
#[derive(Debug)]
pub(crate) enum Job {
    Transfer(Transfer),
    Pack(Pack),
    Unpack(Unpack),
}

impl Job {
    fn step(&mut self) -> Result<bool, Failure> {
        match self {
            Self::Transfer(job) => job.step(),
            Self::Pack(job) => job.step(),
            Self::Unpack(job) => job.step(),
        }
    }

    fn cancel(&mut self) -> io::Result<()> {
        match self {
            Self::Transfer(job) => job.cancel(),
            Self::Pack(job) => job.cancel(),
            Self::Unpack(job) => job.cancel(),
        }
    }

    /// Che cosa sta facendo, e quanto ha fatto.
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::Transfer(job) => {
                let doing = match job.kind() {
                    Kind::Copy => "Copia in corso",
                    Kind::Move => "Spostamento in corso",
                };
                format!("{doing}: {}", nova_ui::size(job.bytes()))
            }
            Self::Pack(job) => format!("Compressione in corso: {}", nova_ui::size(job.bytes())),
            Self::Unpack(job) => {
                let (bytes, total) = job.progress();
                format!(
                    "Estrazione in corso: {} di {}",
                    nova_ui::size(bytes),
                    nova_ui::size(total)
                )
            }
        }
    }
}

/// Elementi trascinati con il mouse.
#[derive(Debug)]
pub(crate) struct Dragged {
    /// Dove si trova il puntatore.
    pub(crate) at: Point,
    /// Che cosa succede lasciandoli qui.
    pub(crate) target: Option<Target>,
    /// Fuori dalla finestra lo mostra la scrivania.
    pub(crate) is_out: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Folder(Kind, PathBuf),
    Trash,
}

/// Come tornare indietro.
#[derive(Debug)]
enum Undo {
    Moved(Vec<Done>),
    /// Elementi nuovi: vanno nel Cestino.
    Added(Vec<PathBuf>),
    Trashed(Vec<Trashed>),
    /// Spostati da un riordino, e cartelle che ha creato.
    Tidied(Vec<Done>, Vec<PathBuf>),
}

/// Riceve il nome di un suono del catalogo.
type Play = Box<dyn FnMut(&str)>;

pub struct Files {
    /// Cartella dell'utente.
    pub(crate) root: PathBuf,
    trash: Trash,
    disks: Box<dyn Disks>,
    pub(crate) found: Vec<Disk>,
    /// RustyDisks sa controllare uno dei dischi collegati.
    pub(crate) can_repair: bool,
    /// Dischi che si stanno modificando.
    changing: Vec<Disk>,
    last_look: Instant,
    /// Ciò che l'utente ha chiesto altrove di vedere, finché non risponde a una domanda.
    wanted: Option<String>,
    pub(crate) tabs: Vec<Tab>,
    pub(crate) current: usize,
    pub(crate) thumbnails: Thumbnails,
    /// Elementi copiati o tagliati.
    clipboard: Option<(Kind, Vec<PathBuf>)>,
    pub(crate) job: Option<Job>,
    undo: Vec<Undo>,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) dragged: Option<Dragged>,
    /// Elementi lasciati fuori dalla finestra. Se la scrivania li mette nel Cestino vanno eliminati questi, anche se
    /// intanto la scelta è cambiata.
    dropped: Vec<PathBuf>,
    /// Si scelgono più elementi, un tocco alla volta.
    pub(crate) is_choosing: bool,
    /// Esito dell'ultima azione.
    pub(crate) message: Option<String>,
    pub(crate) has_failed: bool,
    /// Quarti d'ora da aggiungere a UTC.
    pub(crate) utc_quarters: i8,
    /// Evento da far sentire. Lo riceve chi può segnalarlo al sistema.
    sound: Option<Play>,
    /// Componente su cui portare il focus, con un numero che cresce a ogni richiesta. Zero finché non ce ne sono.
    focus: (u32, WidgetId),
}

impl Files {
    pub fn new(root: PathBuf, disks: Box<dyn Disks>) -> Self {
        let trash = Trash::new(root.clone());
        let mut files = Self {
            trash,
            disks,
            found: Vec::new(),
            can_repair: false,
            changing: Vec::new(),
            last_look: Instant::now(),
            wanted: None,
            tabs: vec![Tab::new(Place::Folder(root.clone()))],
            current: 0,
            thumbnails: Thumbnails::default(),
            clipboard: None,
            job: None,
            undo: Vec::new(),
            dialog: None,
            dragged: None,
            dropped: Vec::new(),
            is_choosing: false,
            message: None,
            has_failed: false,
            utc_quarters: 0,
            sound: None,
            focus: (0, SEARCH),
            root,
        };
        // Ciò che uno spegnimento ha interrotto. Se non riesce, l'elenco del Cestino lo tralascia.
        let _ = files.trash.clean();
        files.found = files.disks.look();
        files.can_repair = files.disks.can_repair();
        files.read();
        files
    }

    /// Chiama `sound` con ogni evento che può avere un suono.
    #[must_use]
    pub fn with_sounds(mut self, sound: impl FnMut(&str) + 'static) -> Self {
        self.sound = Some(Box::new(sound));
        self
    }

    fn play(&mut self, event: &str) {
        if let Some(sound) = &mut self.sound {
            sound(event);
        }
    }

    /// Mostra ciò che l'utente ha scelto altrove, come [`FilesPage`]. Una pagina sconosciuta si ignora.
    pub fn show_page(&mut self, page: &str) {
        match FilesPage::parse(page) {
            Some(FilesPage::Trash) => self.bring(Place::Trash),
            Some(FilesPage::Document(path)) => self.show_document(Path::new(path)),
            Some(FilesPage::Search(text)) => {
                self.start_tab();
                self.open(Place::Folder(self.root.clone()));
                self.tab_mut().search = TextEdit::with_text(text);
                self.read();
                self.focus = (self.focus.0 + 1, SEARCH);
            }
            Some(FilesPage::Tidy(order, folder)) => self.propose_order(order, folder),
            None => {}
        }
    }

    /// Mostra che cosa si sposterebbe. Fino alla conferma non cambia nulla.
    fn propose_order(&mut self, order: Order, folder: &str) {
        if self.job.is_some() {
            return self.fail("Prima attendi la fine del lavoro in corso.");
        }
        let folder = match tidy::find_folder(&self.root, folder) {
            Ok(folder) => folder,
            Err(problem) => return self.fail(problem),
        };
        self.bring(Place::Folder(folder.clone()));
        match Plan::new(&self.root, &folder, order, self.utc_quarters) {
            Ok(plan) if plan.is_empty() => {
                self.say("Qui non c'è nulla da riordinare.");
            }
            Ok(plan) => {
                let last = tidy::last_record(&self.root);
                self.ask(Dialog::Tidy(plan, last, 0.0));
            }
            Err(error) => self.fail(text::about(&folder, &error)),
        }
    }

    fn tidy(&mut self, plan: &Plan) {
        let seconds = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let seconds = seconds.unwrap_or_default().as_secs();
        let when = text::date(seconds, self.utc_quarters);
        let Tidied {
            done,
            created,
            problem,
        } = plan.run(&self.root, &when);
        let count = done.len();
        if count > 0 {
            self.remember(Undo::Tidied(done, created));
        }
        let verb = if count == 1 { "spostato" } else { "spostati" };
        let text = format!(
            "{} {verb}. Con Annulla {}.",
            text::count(count),
            if count == 1 {
                "torna dov'era"
            } else {
                "tornano dov'erano"
            }
        );
        self.finish(problem, if count == 0 { String::new() } else { text });
    }

    /// Una cartella si apre, un file si sceglie nella propria.
    fn show_document(&mut self, path: &Path) {
        let path = self.root.join(path);
        let folder = match path.parent() {
            Some(folder) if !path.is_dir() => folder.to_path_buf(),
            _ => return self.bring(Place::Folder(path)),
        };
        self.bring(Place::Folder(folder));
        let items = &self.tab().items;
        let Some(index) = items.iter().position(|item| item.path == path) else {
            if !path.exists() {
                self.say(format!("«{}» non c'è più.", text::name(&path)));
            }
            return;
        };
        self.choose(path);
        self.show_preview();
        // Il focus lo porta anche in vista.
        self.focus = (self.focus.0 + 1, ITEM.item(index as u32));
    }

    /// Porta davanti la scheda che mostra già questo posto, o ne apre una.
    fn bring(&mut self, place: Place) {
        let mut tabs = self.tabs.iter();
        let tab = tabs.position(|tab| tab.place == place && tab.search.text().is_empty());
        if let Some(index) = tab {
            self.show_tab(index);
        } else {
            self.start_tab();
            self.open(place);
        }
    }

    /// Se la finestra è già in uso, la cartella che mostrava resta nella sua scheda.
    fn start_tab(&mut self) {
        if !self.is_untouched() {
            self.add_tab();
        }
    }

    #[must_use]
    pub fn place(&self) -> &Place {
        &self.tab().place
    }

    #[must_use]
    pub fn items(&self) -> &[Item] {
        &self.tab().items
    }

    /// Esito dell'ultima azione.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// È in corso una copia o uno spostamento.
    #[must_use]
    pub fn is_working(&self) -> bool {
        self.job.is_some()
    }

    pub(crate) fn tab(&self) -> &Tab {
        &self.tabs[self.current]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.current]
    }

    /// La cartella mostrata, se vi si possono creare file.
    fn writable_folder(&self) -> Option<PathBuf> {
        match &self.tab().place {
            Place::Folder(folder) => self.can_change(folder).then(|| folder.clone()),
            Place::Trash => None,
        }
    }

    fn can_change(&self, folder: &Path) -> bool {
        match self.disk_of(folder) {
            Some(disk) => disk.is_writable && disk.content == Content::Files,
            None => folder.starts_with(&self.root),
        }
    }

    /// Il disco esterno che contiene un percorso.
    pub(crate) fn disk_of(&self, path: &Path) -> Option<&Disk> {
        self.found.iter().find(|disk| path.starts_with(&disk.path))
    }

    /// Il disco mostrato, se il sistema non ne legge il contenuto.
    pub(crate) fn unknown_disk(&self) -> Option<&Disk> {
        let Place::Folder(folder) = &self.tab().place else {
            return None;
        };
        let disk = self.disk_of(folder);
        disk.filter(|disk| disk.content != Content::Files)
    }

    fn look_every(&self) -> Duration {
        let mut disks = self.found.iter();
        if disks.any(|disk| disk.content == Content::Preparing) {
            LOOK_SOON
        } else {
            LOOK
        }
    }

    fn shows_files(&self) -> bool {
        match &self.tab().place {
            Place::Folder(folder) => {
                let disk = self.disk_of(folder);
                disk.map_or(folder.starts_with(&self.root), |disk| {
                    disk.content == Content::Files
                })
            }
            Place::Trash => true,
        }
    }

    /// Permette di modificare i dischi esterni che contengono questi percorsi, fino a [`Self::save`].
    fn change(&mut self, paths: &[PathBuf]) -> Result<(), String> {
        self.thumbnails.stop();
        for disk in self.found.clone() {
            if !paths.iter().any(|path| path.starts_with(&disk.path)) {
                continue;
            }
            if let Err(problem) = self.disks.change(&disk) {
                let _ = self.save();
                // Può essere stato tolto, o risultare in sola lettura.
                self.look();
                return Err(format!("«{}»: {problem}", disk.name));
            }
            self.changing.push(disk);
        }
        Ok(())
    }

    /// Rende permanenti le modifiche ai dischi esterni. Vero se ce n'erano.
    fn save(&mut self) -> Result<bool, String> {
        let changed = std::mem::take(&mut self.changing);
        let mut problem = None;
        for disk in &changed {
            if self.disks.save(disk).is_err() {
                problem = Some(format!(
                    "«{}» non ha confermato di aver salvato tutto: controlla i suoi file.",
                    disk.name
                ));
            }
        }
        problem.map_or(Ok(!changed.is_empty()), Err)
    }

    pub(crate) fn is_writable(&self) -> bool {
        self.writable_folder().is_some()
    }

    pub(crate) fn selected(&self) -> impl Iterator<Item = &Item> {
        let tab = self.tab();
        let is_selected = |item: &&Item| tab.selected.contains(&item.path);
        tab.items.iter().filter(is_selected)
    }

    fn paths(&self) -> Vec<PathBuf> {
        self.selected().map(|item| item.path.clone()).collect()
    }

    /// Questi elementi, uno per riga, a partire dalla cartella dei documenti. `None` se uno sta altrove.
    fn document_paths(&self, paths: &[PathBuf]) -> Option<String> {
        let mut lines = String::new();
        for path in paths {
            let path = path.strip_prefix(&self.root).ok()?.to_str()?;
            if path.is_empty() || path.contains('\n') {
                return None;
            }
            lines.push_str(path);
            lines.push('\n');
        }
        (!lines.is_empty()).then_some(lines)
    }

    fn say(&mut self, message: impl Into<String>) {
        self.message = Some(message.into());
        self.has_failed = false;
    }

    fn fail(&mut self, message: impl Into<String>) {
        self.message = Some(message.into());
        self.has_failed = true;
    }

    /// Conserva il modo di annullare ciò che è stato fatto. Un'azione che riguarda un disco esterno si annulla solo se
    /// vi è rimasta dentro: per le altre servirebbe un Cestino, o una nuova copia.
    fn remember(&mut self, undo: Undo) {
        let is_outside = |path: &PathBuf| self.disk_of(path).is_some();
        let can_undo = match &undo {
            Undo::Trashed(_) => true,
            Undo::Added(paths) => !paths.iter().any(is_outside),
            Undo::Moved(done) | Undo::Tidied(done, _) => done
                .iter()
                .all(|done| self.disk_of(&done.from) == self.disk_of(&done.to)),
        };
        if !can_undo {
            // Altrimenti «Annulla» annullerebbe un'azione precedente, a sorpresa.
            self.undo.clear();
            return;
        }
        if self.undo.len() == MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(undo);
    }

    /// L'elemento non è più nel Cestino: il suo numero può passare a un altro.
    fn forget(&mut self, item: &Trashed) {
        self.undo.retain_mut(|undo| match undo {
            Undo::Trashed(items) => {
                items.retain(|other| other != item);
                !items.is_empty()
            }
            _ => true,
        });
    }

    /// Legge di nuovo ciò che la scheda mostra. Ciò che era scelto lo resta, se c'è ancora.
    fn read(&mut self) {
        let is_idle = self.job.is_none();
        let tab = &mut self.tabs[self.current];
        let result = match &tab.place {
            Place::Trash => folder::read_trash(&self.trash),
            Place::Folder(folder) => {
                if is_idle && folder.starts_with(&self.root) {
                    // Copie interrotte da uno spegnimento. Non sono mai apparse, quindi non c'è nulla da dire.
                    let _ = clean(folder);
                }
                let mut disks = self.found.iter();
                let disk = disks.find(|disk| folder.starts_with(&disk.path));
                match disk {
                    Some(disk) if disk.content != Content::Files => Ok(Vec::new()),
                    Some(disk) => {
                        let opened = self.disks.open(disk).map_err(io::Error::other);
                        opened.and_then(|()| folder::read(folder))
                    }
                    None => folder::read(folder),
                }
            }
        };
        let problem = match result {
            Ok(items) => {
                tab.items = items;
                None
            }
            Err(error) => {
                tab.items.clear();
                Some(match &tab.place {
                    Place::Folder(folder) => text::about(folder, &error),
                    Place::Trash => format!("Cestino: {}", text::reason(&error)),
                })
            }
        };
        self.search();
        self.keep_selection();
        if let Some(problem) = problem {
            self.fail(problem);
        }
    }

    fn keep_selection(&mut self) {
        let tab = self.tab_mut();
        let items = &tab.items;
        tab.selected
            .retain(|path| items.iter().any(|item| item.path == *path));
        self.show_preview();
    }

    fn show_preview(&mut self) {
        let selected: Vec<_> = self.selected().take(2).collect();
        let preview = match selected[..] {
            [item] if !item.is_folder => Some(folder::preview(&item.path)),
            _ => None,
        };
        let tab = self.tab_mut();
        tab.preview = preview;
        tab.preview_scroll = 0.0;
    }

    /// Applica il testo cercato: nel Cestino subito, nelle cartelle un passo alla volta.
    fn search(&mut self) {
        let tab = self.tab_mut();
        tab.finder = None;
        if tab.search.text().trim().is_empty() {
            return;
        }
        let root = match &tab.place {
            Place::Folder(folder) => folder.clone(),
            Place::Trash => PathBuf::new(),
        };
        let mut finder = Finder::new(root, tab.search.text());
        if tab.place == Place::Trash {
            tab.items.retain(|item| finder.matches(&item.name));
            finder.finish();
        } else {
            tab.items.clear();
        }
        tab.finder = Some(finder);
    }

    /// Mostra un altro posto nella stessa scheda.
    fn open(&mut self, place: Place) {
        let tab = self.tab_mut();
        if tab.place != place {
            tab.forward.clear();
            let previous = std::mem::replace(&mut tab.place, place);
            tab.back.push(previous);
        }
        self.arrive();
    }

    fn arrive(&mut self) {
        let tab = self.tab_mut();
        tab.selected.clear();
        tab.search = TextEdit::default();
        tab.scroll = 0.0;
        self.is_choosing = false;
        self.message = None;
        self.read();
    }

    fn travel(&mut self, is_back: bool) {
        let tab = self.tab_mut();
        let (from, to) = if is_back {
            (&mut tab.back, &mut tab.forward)
        } else {
            (&mut tab.forward, &mut tab.back)
        };
        if let Some(place) = from.pop() {
            to.push(std::mem::replace(&mut tab.place, place));
            self.arrive();
        }
    }

    /// Cartella che contiene quella mostrata. Assente all'inizio di un posto.
    pub(crate) fn parent(&self) -> Option<PathBuf> {
        let Place::Folder(folder) = &self.tab().place else {
            return None;
        };
        let is_start = *folder == self.root || self.found.iter().any(|disk| disk.path == *folder);
        folder.parent().filter(|_| !is_start).map(Into::into)
    }

    fn add_tab(&mut self) {
        if self.tabs.len() < MAX_TABS {
            self.tabs.push(Tab::new(self.tab().place.clone()));
            self.current = self.tabs.len() - 1;
            self.arrive();
        }
    }

    /// Appena aperta: mostra i documenti e l'utente non ha ancora fatto nulla.
    fn is_untouched(&self) -> bool {
        let tab = self.tab();
        self.tabs.len() == 1
            && tab.place == Place::Folder(self.root.clone())
            && tab.back.is_empty()
            && tab.selected.is_empty()
            && tab.search.text().is_empty()
    }

    fn close_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.tabs.remove(self.current);
            self.current = self.current.min(self.tabs.len() - 1);
            self.show_tab(self.current);
        }
    }

    fn show_tab(&mut self, index: usize) {
        self.current = index;
        self.is_choosing = false;
        self.message = None;
        // Nel frattempo i file possono essere cambiati.
        self.read();
    }

    /// Primo tocco: sceglie. Secondo: apre.
    fn press(&mut self, index: usize) {
        let is_choosing = self.is_choosing;
        let tab = self.tab_mut();
        let Some(item) = tab.items.get(index).cloned() else {
            return;
        };
        if is_choosing {
            if !tab.selected.remove(&item.path) {
                tab.selected.insert(item.path);
            }
        } else if tab.selected.len() == 1 && tab.selected.contains(&item.path) {
            if item.is_folder && item.trashed.is_none() {
                self.open(Place::Folder(item.path));
            } else if item.trashed.is_none() {
                self.show_file(&item);
            }
            return;
        } else {
            tab.selected = BTreeSet::from([item.path]);
        }
        self.message = None;
        self.show_preview();
    }

    fn choose_all(&mut self) {
        let tab = self.tab_mut();
        tab.selected = tab.items.iter().map(|item| item.path.clone()).collect();
        self.is_choosing = true;
        self.show_preview();
    }

    /// Che cosa si può fare con ciò che è scelto: aprirlo se è un'immagine dei documenti, estrarlo se è un archivio,
    /// altrimenti metterlo in uno.
    pub(crate) fn file_commands(&self) -> Vec<(Command, bool)> {
        if self.tab().place == Place::Trash || self.tab().selected.is_empty() {
            return Vec::new();
        }
        let mut selected = self.selected();
        let one = selected.next().filter(|_| selected.next().is_none());
        let is_archive = one.is_some_and(|item| !item.is_folder && is_archive(&item.path));
        let is_picture =
            one.is_some_and(|item| item.is_readable_picture() && item.path.starts_with(&self.root));
        let command = if is_archive {
            Command::Extract
        } else {
            Command::Compress
        };
        let can_change = self.job.is_none() && self.is_writable();
        let show = is_picture.then_some((Command::Show, true));
        show.into_iter().chain([(command, can_change)]).collect()
    }

    /// Azioni possibili adesso, nell'ordine in cui si mostrano.
    pub(crate) fn commands(&self) -> Vec<(Command, bool)> {
        let is_free = self.job.is_none();
        let count = self.tab().selected.len();
        let can_change = is_free && self.is_writable();
        let can_undo = is_free && !self.undo.is_empty();
        if self.tab().place == Place::Trash {
            return vec![
                (Command::Restore, is_free && count > 0),
                (Command::Destroy, is_free && count > 0),
                (Command::Empty, is_free && !self.tab().items.is_empty()),
                (Command::Undo, can_undo),
            ];
        }
        vec![
            (Command::NewFolder, can_change),
            (Command::Copy, count > 0),
            (Command::Cut, can_change && count > 0),
            (Command::Paste, can_change && self.clipboard.is_some()),
            (Command::Rename, can_change && count == 1),
            (Command::Delete, can_change && count > 0),
            (Command::Undo, can_undo),
        ]
    }

    fn perform(&mut self, command: Command) {
        let mut commands = self.commands();
        commands.extend(self.file_commands());
        if !commands.contains(&(command, true)) {
            return;
        }
        match command {
            Command::NewFolder => {
                self.dialog = Some(Dialog::NewFolder(TextEdit::default(), None));
            }
            Command::Copy | Command::Cut => {
                let kind = if command == Command::Copy {
                    Kind::Copy
                } else {
                    Kind::Move
                };
                let paths = self.paths();
                let count = text::count(paths.len());
                self.clipboard = Some((kind, paths));
                self.say(format!("{count}: apri una cartella e scegli Incolla."));
            }
            Command::Paste => self.paste(),
            Command::Show => {
                let item = self.selected().next().cloned();
                if let Some(item) = item {
                    self.show_file(&item);
                }
            }
            Command::Compress | Command::Extract => self.start_archive(command),
            Command::Rename => {
                if let Some(path) = self.paths().pop() {
                    let name = path.file_name().unwrap_or_default();
                    let name = TextEdit::with_text(name.to_string_lossy());
                    self.dialog = Some(Dialog::Rename(path, name, None));
                }
            }
            Command::Delete => self.delete(self.paths()),
            Command::Restore => self.restore(),
            Command::Destroy => {
                let items = self.selected().filter_map(|item| item.trashed.clone());
                let items = items.collect();
                self.ask(Dialog::Destroy(items));
            }
            Command::Empty => match self.trash.list() {
                // Tutto, anche ciò che una ricerca nasconde.
                Ok(items) => self.ask(Dialog::Destroy(items)),
                Err(error) => self.fail(format!("Cestino: {}", text::reason(&error))),
            },
            Command::Undo => self.undo(),
        }
    }

    /// Il risultato va nella cartella mostrata.
    fn start_archive(&mut self, command: Command) {
        let Some(folder) = self.writable_folder() else {
            return;
        };
        let mut paths = self.paths();
        if let Err(problem) = self.prepare(&folder, Vec::new()) {
            self.fail(problem);
            return;
        }
        self.message = None;
        self.job = if command == Command::Compress {
            Some(Job::Pack(Pack::new(paths, folder, self.utc_quarters)))
        } else {
            let archive = paths.pop();
            archive.map(|archive| Job::Unpack(Unpack::new(archive, folder)))
        };
    }

    /// Permette di scrivere in una cartella, e di modificare `others`.
    fn prepare(&mut self, folder: &Path, mut others: Vec<PathBuf>) -> Result<(), String> {
        others.push(folder.into());
        self.change(&others)?;
        if self.disk_of(folder).is_some() {
            // Copie rimaste incomplete perché il disco è stato tolto. Se non riesce, restano nascoste.
            let _ = clean(folder);
        }
        Ok(())
    }

    fn paste(&mut self) {
        let Some(folder) = self.writable_folder() else {
            return;
        };
        let Some((kind, paths)) = self.clipboard.clone() else {
            return;
        };
        if self.transfer(kind, paths, folder) && kind == Kind::Move {
            self.clipboard = None;
        }
    }

    /// Inizia una copia o uno spostamento. Falso se la cartella non si può modificare.
    fn transfer(&mut self, kind: Kind, paths: Vec<PathBuf>, folder: PathBuf) -> bool {
        let moved = if kind == Kind::Move {
            paths.clone()
        } else {
            Vec::new()
        };
        if let Err(problem) = self.prepare(&folder, moved) {
            self.fail(problem);
            return false;
        }
        self.message = None;
        self.job = Some(Job::Transfer(Transfer::new(kind, paths, folder)));
        true
    }

    /// Che cosa succede lasciando gli elementi scelti su un componente. Nello stesso disco si spostano, verso un altro si
    /// copiano: così l'originale non sparisce insieme a una chiavetta.
    fn target(&self, over: WidgetId) -> Option<Target> {
        let tab = self.tab();
        let folder = if over == DOCUMENTS {
            self.root.clone()
        } else if over == TRASH {
            return self.is_writable().then_some(Target::Trash);
        } else if over == UP {
            self.parent()?
        } else if let Some(index) = position(TAB, over, self.tabs.len()) {
            match &self.tabs[index].place {
                Place::Folder(folder) => folder.clone(),
                Place::Trash => return self.is_writable().then_some(Target::Trash),
            }
        } else if let Some(index) = position(DISK, over, self.found.len()) {
            self.found[index].path.clone()
        } else {
            let index = position(ITEM, over, tab.items.len())?;
            let item = &tab.items[index];
            item.is_folder.then(|| item.path.clone())?
        };
        let paths = self.paths();
        let is_inside = |path: &PathBuf| folder.starts_with(path) || path.parent() == Some(&folder);
        if !self.can_change(&folder) || paths.iter().any(is_inside) {
            return None;
        }
        let disk = self.disk_of(&folder);
        let is_near = paths.iter().all(|path| self.disk_of(path) == disk);
        let kind = if is_near { Kind::Move } else { Kind::Copy };
        Some(Target::Folder(kind, folder))
    }

    fn delete(&mut self, paths: Vec<PathBuf>) {
        if paths.iter().any(|path| self.disk_of(path).is_some()) {
            // Il Cestino è su un altro disco.
            self.ask(Dialog::Erase(paths));
            return;
        }
        let mut trashed = Vec::new();
        let mut problem = None;
        for path in paths {
            match self.trash.put(&path) {
                Ok(item) => trashed.push(item),
                Err(error) => {
                    problem = Some(text::about(&path, &error));
                    break;
                }
            }
        }
        let count = trashed.len();
        if count > 0 {
            self.remember(Undo::Trashed(trashed));
            self.play("file.nel-cestino");
        }
        self.finish(problem, format!("{} nel Cestino.", text::count(count)));
    }

    /// Elimina per sempre da un disco esterno.
    fn erase(&mut self, paths: Vec<PathBuf>) {
        if let Err(problem) = self.change(&paths) {
            self.fail(problem);
            return;
        }
        let mut count = 0;
        let mut problem = None;
        for path in paths {
            if let Err(error) = remove(&path).and_then(|()| save_parent(&path)) {
                problem = Some(text::about(&path, &error));
                break;
            }
            count += 1;
        }
        if count > 0 {
            self.undo.clear();
        }
        self.finish(problem, format!("{} per sempre.", eliminated(count)));
    }

    /// Salva i dischi modificati, rilegge la scheda e mostra l'esito.
    fn finish(&mut self, problem: Option<String>, mut success: String) {
        let saved = self.save();
        if saved == Ok(true) {
            success += " Ora puoi togliere il disco.";
        }
        let problem = problem.or(saved.err());
        self.say(success);
        self.is_choosing = false;
        self.read();
        if let Some(problem) = problem {
            self.play("notifiche.fallita");
            self.fail(problem);
        }
    }

    /// Chiede una conferma, perché ciò che segue non si può annullare.
    fn ask(&mut self, dialog: Dialog) {
        self.play("notifiche.conferma");
        self.dialog = Some(dialog);
    }

    fn restore(&mut self) {
        let items: Vec<_> = self
            .selected()
            .filter_map(|item| item.trashed.clone())
            .collect();
        let (paths, problem) = self.put_back(items);
        let count = text::count(paths.len());
        if !paths.is_empty() {
            self.remember(Undo::Added(paths));
        }
        self.finish(problem, format!("{count} al proprio posto."));
    }

    fn put_back(&mut self, items: Vec<Trashed>) -> (Vec<PathBuf>, Option<String>) {
        let mut paths = Vec::new();
        for item in items {
            match self.trash.restore(&item) {
                Ok(path) => paths.push(path),
                Err(error) => return (paths, Some(text::about(&item.origin, &error))),
            }
            self.forget(&item);
        }
        (paths, None)
    }

    fn destroy(&mut self, items: Vec<Trashed>) {
        let mut count = 0;
        let mut problem = None;
        for item in items {
            self.forget(&item);
            match self.trash.destroy(&item) {
                Ok(()) => count += 1,
                Err(error) => {
                    problem = Some(text::about(&item.origin, &error));
                    break;
                }
            }
        }
        if count > 0 && self.trash.list().is_ok_and(|items| items.is_empty()) {
            self.play("file.cestino-svuotato");
        }
        self.finish(problem, format!("{} per sempre.", eliminated(count)));
    }

    fn undo(&mut self) {
        if let Some(Undo::Moved(done)) = self.undo.last() {
            let paths: Vec<_> = done.iter().map(|done| done.to.clone()).collect();
            if let Err(problem) = self.change(&paths) {
                self.fail(problem);
                return;
            }
        }
        let problem = match self.undo.pop() {
            None => return,
            Some(Undo::Trashed(items)) => self.put_back(items).1,
            Some(Undo::Added(paths)) => {
                let mut paths = paths.into_iter();
                paths.find_map(|path| {
                    let result = self.trash.put(&path);
                    result.err().map(|error| text::about(&path, &error))
                })
            }
            Some(Undo::Moved(done)) => put_all_back(done),
            Some(Undo::Tidied(done, created)) => {
                let problem = put_all_back(done);
                for folder in created {
                    // Se nel frattempo contiene altro, resta.
                    let _ = fs::remove_dir(folder);
                }
                problem
            }
        };
        self.finish(problem, "Annullato.".into());
    }

    /// Conferma la domanda aperta.
    fn confirm(&mut self) {
        let folder = self.writable_folder();
        match self.dialog.take() {
            Some(Dialog::NewFolder(name, _)) => {
                let Some(folder) = folder else { return };
                let path = folder.join(name.text());
                let changed = self.change(std::slice::from_ref(&path));
                let result = changed.and_then(|()| create(&path, name.text()));
                if let Err(problem) = result {
                    let _ = self.save();
                    self.dialog = Some(Dialog::NewFolder(name, Some(problem)));
                    return;
                }
                self.remember(Undo::Added(vec![path.clone()]));
                self.choose(path);
                self.finish(None, format!("Cartella «{}» creata.", name.text()));
            }
            Some(Dialog::Rename(from, name, _)) => {
                let to = from.with_file_name(name.text());
                if to == from {
                    return;
                }
                let changed = self.change(std::slice::from_ref(&from));
                let result = changed.and_then(|()| rename(&from, &to, name.text()));
                if let Err(problem) = result {
                    let _ = self.save();
                    self.dialog = Some(Dialog::Rename(from, name, Some(problem)));
                    return;
                }
                self.choose(to.clone());
                self.remember(Undo::Moved(vec![Done { from, to }]));
                self.finish(None, format!("Il nuovo nome è «{}».", name.text()));
            }
            Some(Dialog::Destroy(items)) => self.destroy(items),
            Some(Dialog::Erase(paths)) => self.erase(paths),
            Some(Dialog::Prepare(disk, name)) => {
                let Some(label) = label(&name) else {
                    self.dialog = Some(Dialog::Prepare(disk, name));
                    return;
                };
                let result = self.disks.prepare(&disk, &label);
                self.look();
                if let Err(problem) = result {
                    self.fail(problem);
                }
            }
            Some(Dialog::Leave) => self.cancel(),
            Some(Dialog::Tidy(plan, ..)) => self.tidy(&plan),
            None => {}
        }
    }

    fn choose(&mut self, path: PathBuf) {
        self.tab_mut().selected = BTreeSet::from([path]);
    }

    /// Interrompe la copia o lo spostamento.
    fn cancel(&mut self) {
        if let Some(job) = self.job.take() {
            let is_transfer = matches!(job, Job::Transfer(_));
            self.end(job, None);
            if self.has_failed {
                return;
            }
            self.say(if is_transfer {
                "Interrotto. Gli originali non ancora arrivati sono intatti."
            } else {
                "Interrotto. Gli originali sono intatti."
            });
        }
    }

    /// Il lavoro è finito, oppure si è fermato.
    fn end(&mut self, mut job: Job, failure: Option<Failure>) {
        let mut problem = failure.map(|failure| text::failure(&failure));
        // Anche dopo un successo: non lascia nulla.
        if let Err(error) = job.cancel()
            && problem.is_none()
        {
            problem = Some(format!(
                "Copia incompleta non eliminata: {}",
                text::reason(&error)
            ));
        }
        let job = match job {
            Job::Transfer(job) => job,
            Job::Pack(job) => {
                let success = |name| format!("Archivio «{name}» creato.");
                return self.end_archive(job.done(), success, problem);
            }
            Job::Unpack(job) => {
                let success = |name| format!("Estratto in «{name}».");
                return self.end_archive(job.done(), success, problem);
            }
        };
        let done = job.done().to_vec();
        let count = done.len();
        let (undo, ending) = match job.kind() {
            Kind::Copy => {
                let paths = done.into_iter().map(|done| done.to).collect();
                (
                    Undo::Added(paths),
                    if count == 1 { "copiato" } else { "copiati" },
                )
            }
            Kind::Move => (
                Undo::Moved(done),
                if count == 1 { "spostato" } else { "spostati" },
            ),
        };
        if count > 0 {
            self.remember(undo);
        }
        self.finish(problem, format!("{} {ending}.", text::count(count)));
    }

    /// Come [`Self::end`]: ciò che è stato creato risulta scelto.
    fn end_archive(
        &mut self,
        done: Option<&Path>,
        success: impl FnOnce(String) -> String,
        problem: Option<String>,
    ) {
        let mut message = String::new();
        if let Some(path) = done {
            self.remember(Undo::Added(vec![path.into()]));
            // Nel frattempo si può aver aperto un'altra cartella.
            if self.tab().place == Place::Folder(path.parent().unwrap_or(path).into()) {
                self.choose(path.into());
            }
            message = success(text::name(path));
        }
        self.finish(problem, message);
    }

    /// Cerca i dischi collegati e tolti. Vero se è cambiato qualcosa.
    fn look(&mut self) -> bool {
        let has_changed = self.look_for_disks();
        if self.disks.has_lost_changes() {
            self.fail(
                "Un disco è stato tolto prima che finisse di salvare: i suoi ultimi file possono mancare o non \
                 essere completi.",
            );
            return true;
        }
        self.follow_folder() || has_changed
    }

    /// Mostra ciò che un'altra applicazione ha aggiunto, cambiato o tolto tra i documenti. Il contenuto di un disco
    /// esterno invece si rilegge solo a richiesta, per non tenerlo occupato.
    fn follow_folder(&mut self) -> bool {
        let tab = self.tab();
        let Place::Folder(folder) = &tab.place else {
            return false;
        };
        let is_followed = self.job.is_none()
            && tab.finder.is_none()
            && tab.items.len() <= MAX_FOLLOWED
            && folder.starts_with(&self.root);
        let has_changed = is_followed && folder::read(folder).is_ok_and(|items| items != tab.items);
        if has_changed {
            self.read();
        }
        has_changed
    }

    /// Un disco tolto non lascia schede che non rispondono.
    fn look_for_disks(&mut self) -> bool {
        self.last_look = Instant::now();
        let found = self.disks.look();
        let could_repair = std::mem::replace(&mut self.can_repair, self.disks.can_repair());
        if found == self.found {
            self.release();
            return could_repair != self.can_repair;
        }
        self.follow_prepared(&found);
        // Un disco tolto e ricollegato può contenere altro.
        self.thumbnails = Thumbnails::default();
        let gone = |path: &Path| {
            let was = |disk: &&Disk| path.starts_with(&disk.path);
            self.found.iter().any(|disk| was(&disk)) && !found.iter().any(|disk| was(&disk))
        };
        let home = Place::Folder(self.root.clone());
        let mut has_lost_current = false;
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let is_gone = |place: &Place| matches!(place, Place::Folder(folder) if gone(folder));
            tab.back.retain(|place| !is_gone(place));
            tab.forward.retain(|place| !is_gone(place));
            if is_gone(&tab.place) {
                let query = TextEdit::default();
                (tab.place, tab.search) = (home.clone(), query);
                has_lost_current |= index == self.current;
            }
        }
        let is_lost = |path: &PathBuf| gone(path);
        if let Some((_, paths)) = &self.clipboard
            && paths.iter().any(is_lost)
        {
            self.clipboard = None;
        }
        let had_files = self.shows_files();
        self.found = found;
        if !had_files && self.shows_files() {
            self.read();
        }
        if has_lost_current {
            self.read();
            self.fail("Il disco è stato tolto.");
        }
        true
    }

    /// Un disco preparato cambia cartella: le schede che lo mostravano passano a quella nuova.
    fn follow_prepared(&mut self, found: &[Disk]) {
        let is_new = |disk: &&Disk| {
            disk.content == Content::Files && !self.found.iter().any(|old| old.path == disk.path)
        };
        for old in &self.found {
            let now = found.iter().find(|disk| disk.path == old.path);
            if old.content != Content::Preparing {
                continue;
            }
            match now {
                Some(disk) if disk.content == Content::Unknown => {
                    self.message = Some("Non è riuscito: il disco può avere un difetto.".into());
                    self.has_failed = true;
                }
                None => {
                    let Some(new) = found.iter().find(is_new) else {
                        continue;
                    };
                    for tab in &mut self.tabs {
                        if tab.place == Place::Folder(old.path.clone()) {
                            tab.place = Place::Folder(new.path.clone());
                        }
                    }
                    self.message = Some("Il disco è pronto.".into());
                    self.has_failed = false;
                }
                Some(_) => {}
            }
        }
    }

    /// Chiude i dischi che nessuna scheda mostra.
    fn release(&mut self) {
        if self.job.is_some() {
            return;
        }
        let shown = self.tabs.iter().filter_map(|tab| match &tab.place {
            Place::Folder(folder) => Some(folder),
            Place::Trash => None,
        });
        let copied = self.clipboard.iter().flat_map(|(_, paths)| paths);
        let used: Vec<_> = shown.chain(copied).collect();
        for disk in &self.found {
            if !used.iter().any(|path| path.starts_with(&disk.path)) {
                self.disks.close(disk);
            }
        }
    }

    /// Apre un file con il suo programma.
    fn show_file(&mut self, item: &Item) {
        let result = match item.path.strip_prefix(&self.root) {
            _ if !item.is_readable_picture() => {
                return self.say("Nessuna applicazione installata apre questo file.");
            }
            // Chi la apre vede solo i documenti.
            Err(_) => {
                return self.say("Per aprire questa immagine, copiala prima nei Documenti.");
            }
            Ok(path) => path
                .to_str()
                .ok_or_else(|| "Il nome di questo file non si può leggere.".into())
                .and_then(|path| self.disks.show_picture(path)),
        };
        match result {
            Ok(()) => self.message = None,
            Err(reason) => self.fail(reason),
        }
    }

    /// Lascia i dischi e apre RustyDisks, che ne prende uno solo se nessun altro lo usa.
    fn repair(&mut self) {
        if self.job.is_some() {
            return self.fail("Prima attendi la fine del lavoro in corso.");
        }
        let home = Place::Folder(self.root.clone());
        let is_outside = |place: &Place| {
            let is_in = |disk: &Disk| matches!(place, Place::Folder(folder) if folder.starts_with(&disk.path));
            self.found.iter().any(is_in)
        };
        let is_current = is_outside(&self.tab().place);
        for tab in &mut self.tabs {
            if is_outside(&tab.place) {
                (tab.place, tab.search) = (home.clone(), TextEdit::default());
            }
        }
        // Ciò che era copiato da un disco lo terrebbe aperto.
        let found = &self.found;
        self.clipboard.take_if(|(_, paths)| {
            let mut disks = found.iter();
            disks.any(|disk| paths.iter().any(|path| path.starts_with(&disk.path)))
        });
        if is_current {
            self.read();
        }
        self.release();
        match self.disks.repair() {
            Ok(()) => {
                self.has_failed = false;
                self.message = Some("RustyDisks è aperto.".into());
            }
            Err(problem) => self.fail(problem),
        }
    }

    fn activate(&mut self, id: WidgetId) {
        let at = |list: WidgetId, count: usize| position(list, id, count);
        if let Some(index) = at(TAB, self.tabs.len()) {
            self.show_tab(index);
        } else if let Some(index) = at(DISK, self.found.len()) {
            self.open(Place::Folder(self.found[index].path.clone()));
        } else if let Some(index) = at(ITEM, self.tab().items.len().min(MAX_SHOWN)) {
            self.press(index);
        } else if let Some(index) = at(COMMAND, Command::ALL.len()) {
            self.perform(Command::ALL[index]);
        } else {
            match id {
                DOCUMENTS => self.open(Place::Folder(self.root.clone())),
                TRASH => self.open(Place::Trash),
                BACK => self.travel(true),
                FORWARD => self.travel(false),
                UP => {
                    if let Some(folder) = self.parent() {
                        self.open(Place::Folder(folder));
                    }
                }
                REFRESH => {
                    self.look();
                    self.message = None;
                    self.read();
                }
                NEW_TAB => self.add_tab(),
                CLOSE_TAB => self.close_tab(),
                CHOOSE => {
                    self.is_choosing = !self.is_choosing;
                    if !self.is_choosing {
                        self.tab_mut().selected.clear();
                        self.show_preview();
                    }
                }
                PREPARE => {
                    if let Some(disk) = self.unknown_disk().cloned() {
                        self.ask(Dialog::Prepare(disk, TextEdit::default()));
                    }
                }
                REPAIR => self.repair(),
                STOP => self.cancel(),
                CONFIRM => self.confirm(),
                CANCEL => self.dialog = None,
                _ => {}
            }
        }
    }
}

/// Posizione di un componente in un elenco.
fn position(list: WidgetId, id: WidgetId, count: usize) -> Option<usize> {
    (0..count).find(|index| id == list.item(*index as u32))
}

fn eliminated(count: usize) -> String {
    let ending = if count == 1 { "eliminato" } else { "eliminati" };
    format!("{} {ending}", text::count(count))
}

fn create(path: &Path, name: &str) -> Result<(), String> {
    text::check_name(name)?;
    let created = fs::create_dir(path).and_then(|()| save_parent(path));
    created.map_err(|error| text::about(path, &error))
}

fn rename(from: &Path, to: &Path, name: &str) -> Result<(), String> {
    text::check_name(name)?;
    // Rinominare sostituirebbe un file con quel nome.
    if fs::symlink_metadata(to).is_ok() {
        return Err(format!("«{name}» esiste già."));
    }
    let renamed = fs::rename(from, to).and_then(|()| save_parent(to));
    renamed.map_err(|error| text::about(from, &error))
}

fn save_parent(path: &Path) -> io::Result<()> {
    path.parent().map_or(Ok(()), save_folder)
}

/// Riporta tutto al proprio posto, dall'ultimo. Si ferma al primo che non si può spostare.
fn put_all_back(done: Vec<Done>) -> Option<String> {
    let mut done = done.into_iter().rev();
    done.find_map(|done| {
        let result = move_back(&done);
        result.err().map(|error| text::about(&done.to, &error))
    })
}

fn move_back(done: &Done) -> io::Result<()> {
    let folder = done.from.parent().ok_or(io::ErrorKind::NotFound)?;
    let target = free_name(folder, done.from.file_name().unwrap_or_default());
    fs::rename(&done.to, target)?;
    save_folder(folder)
}

impl Application for Files {
    fn zoned(&mut self, utc_quarters: i8) {
        self.utc_quarters = utc_quarters;
    }

    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        self.show(theme, width, height)
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        (self.focus.0 > 0).then_some(self.focus)
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(id) => self.activate(id),
            Action::Edit(SEARCH, command) => {
                self.tab_mut().search.apply(command);
                self.message = None;
                self.tab_mut().scroll = 0.0;
                self.read();
            }
            Action::Edit(NAME, command) => {
                if let Some(Dialog::NewFolder(name, problem) | Dialog::Rename(_, name, problem)) =
                    &mut self.dialog
                {
                    name.apply(command);
                    *problem = None;
                } else if let Some(Dialog::Prepare(_, name)) = &mut self.dialog {
                    name.apply(command);
                }
            }
            // Cancellare un disco richiede il suo pulsante.
            Action::Submit(NAME) if matches!(self.dialog, Some(Dialog::Prepare(..))) => {}
            Action::Submit(NAME) => self.confirm(),
            Action::Dismiss(DIALOG) => self.dialog = None,
            Action::Scroll(LIST, offset) => self.tab_mut().scroll = offset,
            Action::Scroll(PLAN, offset) => {
                if let Some(Dialog::Tidy(.., scroll)) = &mut self.dialog {
                    *scroll = offset;
                }
            }
            Action::Scroll(PREVIEW, offset) => self.tab_mut().preview_scroll = offset,
            _ => {}
        }
    }

    fn can_drag(&self, id: WidgetId) -> bool {
        self.job.is_none()
            && self.tab().place != Place::Trash
            && position(ITEM, id, self.tab().items.len().min(MAX_SHOWN)).is_some()
    }

    /// Le dita scorrono l'elenco, se prima non restano ferme.
    fn hold_drags(&self, id: WidgetId) -> bool {
        self.can_drag(id)
    }

    /// Una cartella dei documenti può entrare nel dock. Gli altri documenti può riceverli un programma che li vede. Ciò
    /// che sta su un disco esterno può solo finire nel Cestino.
    fn cargo(&self, _source: WidgetId) -> Option<Cargo> {
        self.dragged.as_ref()?;
        let mut selected = self.selected();
        let folder = match (selected.next()?, selected.next()) {
            (item, None) if item.is_folder => item.path.strip_prefix(&self.root).ok(),
            _ => None,
        };
        let folder = folder.and_then(Path::to_str);
        let folder = folder.and_then(|path| Cargo::named(Load::Folder, path));
        Some(
            folder.unwrap_or_else(|| match self.document_paths(&self.paths()) {
                Some(_) => Cargo::files(),
                None => Cargo::items(),
            }),
        )
    }

    fn cargo_content(&mut self) -> Option<String> {
        self.dragged.as_ref()?;
        self.document_paths(&self.paths())
    }

    fn discarded(&mut self) {
        let paths = std::mem::take(&mut self.dropped);
        // Nel frattempo può essere iniziato altro.
        if self.job.is_none() && self.dialog.is_none() && !paths.is_empty() {
            self.delete(paths);
        }
    }

    fn drag(&mut self, drag: Drag) {
        self.dropped.clear();
        let was_dragging = self.dragged.take().is_some();
        match drag {
            Drag::Moved {
                source,
                over,
                at,
                is_out,
                ..
            } => {
                let tab = &self.tabs[self.current];
                let item = position(ITEM, source, tab.items.len()).map(|index| &tab.items[index]);
                // Trascinare un elemento non scelto riguarda solo quello.
                if let Some(item) = item
                    && !was_dragging
                    && !tab.selected.contains(&item.path)
                {
                    self.choose(item.path.clone());
                    self.show_preview();
                }
                let target = over.and_then(|over| self.target(over));
                self.dragged = Some(Dragged { at, target, is_out });
            }
            Drag::Dropped { is_out: true, .. } => self.dropped = self.paths(),
            Drag::Dropped { over, .. } => match over.and_then(|over| self.target(over)) {
                // Nel frattempo può essere iniziato altro.
                _ if self.job.is_some() || self.dialog.is_some() => {}
                Some(Target::Folder(kind, folder)) => {
                    self.transfer(kind, self.paths(), folder);
                }
                Some(Target::Trash) => self.delete(self.paths()),
                None => {}
            },
            Drag::Cancelled => {}
        }
    }

    fn shortcut(&mut self, shortcut: Shortcut) -> bool {
        if self.dialog.is_some() {
            return false;
        }
        let Shortcut { code, modifiers } = shortcut;
        match (code, modifiers.control, modifiers.alt) {
            // A, C, T, V, W, X, Z.
            (0x04, true, false) => self.choose_all(),
            (0x06, true, false) => self.perform(Command::Copy),
            (0x17, true, false) => self.add_tab(),
            (0x19, true, false) => self.perform(Command::Paste),
            (0x1a, true, false) => self.close_tab(),
            (0x1b, true, false) => self.perform(Command::Cut),
            (0x1d, true, false) => self.perform(Command::Undo),
            // F2, F5, Canc.
            (0x3b, false, false) => self.perform(Command::Rename),
            (0x3e, false, false) => self.activate(REFRESH),
            (0x4c, false, false) if self.tab().place == Place::Trash => {
                self.perform(Command::Destroy);
            }
            (0x4c, false, false) => self.perform(Command::Delete),
            // Frecce.
            (0x50, false, true) => self.travel(true),
            (0x4f, false, true) => self.travel(false),
            (0x52, false, true) => self.activate(UP),
            _ => return false,
        }
        true
    }

    fn free_memory(&mut self) {
        self.thumbnails.keep(&self.tabs[self.current].items);
    }

    fn pause(&self) -> Option<Duration> {
        let is_searching = self
            .tab()
            .finder
            .as_ref()
            .is_some_and(|finder| !finder.is_done());
        let is_loading = matches!(self.tab().preview, Some(Preview::Loading(_)));
        let is_waiting = self.thumbnails.is_waiting(&self.tab().items);
        let is_busy = self.job.is_some() || is_searching || is_loading || is_waiting;
        Some(if is_busy {
            Duration::ZERO
        } else {
            self.look_every()
                .saturating_sub(self.last_look.elapsed())
                .max(Duration::from_millis(1))
        })
    }

    fn work(&mut self) -> bool {
        let mut has_changed = self.last_look.elapsed() >= self.look_every() && self.look();
        self.wanted = self.disks.wanted_page().or(self.wanted.take());
        // Una domanda riguarda ciò che si vede: prima la risposta.
        if self.dialog.is_none()
            && let Some(page) = self.wanted.take()
        {
            self.show_page(&page);
            has_changed = true;
        }
        if let Some(mut job) = self.job.take() {
            match job.step() {
                Ok(true) => self.job = Some(job),
                Ok(false) => {
                    self.end(job, None);
                    if !self.has_failed {
                        self.play("notifiche.completata");
                    }
                }
                Err(failure) => self.end(job, Some(failure)),
            }
            has_changed = true;
        }
        // Un'anteprima non toglie tempo a una copia, e non può interromperla.
        let is_free = self.job.is_none();
        let tab = self.tab_mut();
        if is_free
            && let Some(Preview::Loading(_)) = tab.preview
            && let Some(Preview::Loading(loading)) = tab.preview.take()
        {
            tab.preview = Some(match loading.step() {
                Ok(Step::More(loading)) => Preview::Loading(loading),
                Ok(Step::Done(picture)) => {
                    has_changed = true;
                    Preview::Picture(picture)
                }
                Err(reason) => {
                    has_changed = true;
                    Preview::Nothing(reason.into())
                }
            });
        }
        let is_loading = matches!(tab.preview, Some(Preview::Loading(_)));
        if let Some(finder) = &mut tab.finder
            && !finder.is_done()
        {
            finder.step(&mut tab.items);
            has_changed = true;
        } else if is_free && !is_loading {
            // Il file scelto viene prima.
            has_changed |= self.thumbnails.step(&self.tabs[self.current].items);
        }
        has_changed
    }

    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle> {
        self.disks.handle().into_iter().collect()
    }

    fn close(&mut self) -> bool {
        if self.job.is_none() {
            return true;
        }
        self.ask(Dialog::Leave);
        false
    }
}
