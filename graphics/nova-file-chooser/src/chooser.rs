//! Stato della finestra e azioni dell'utente.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nova_file_choice::{Chosen, MAX_FILE, Request, Wanted};
use nova_ui::Application;
use nova_ui::core::{Action, Layer, TextEdit, WidgetId};
use nova_ui::theme::ResolvedTheme;
use rusty_files::{Content, Disk, Disks, Finder, Item, about, check_name, read_folder};

use crate::save::{check_free, save};

use crate::view::{
    CANCEL, CHOOSE, CONTENT, DISK, DOCUMENTS, ITEM, LIST, MAX_SHOWN, NAME, SEARCH, SIDEBAR, UP,
};

/// Ogni quanto si cercano i dischi collegati e tolti.
const LOOK: Duration = Duration::from_secs(2);

/// Applicazione che ha chiesto il file.
pub trait Owner {
    /// Le consegna una copia. L'errore è una frase per l'utente.
    fn send(&mut self, name: &str, content: &[u8]) -> Result<(), String>;

    /// Le dice quale file riceverà a parti, con [`Self::serve`].
    fn offer(&mut self, name: &str, length: u64) -> Result<(), String>;

    /// Consegna le parti del file, a finestra chiusa, finché l'applicazione ne vuole.
    fn serve(&mut self, file: File);

    /// Il file che voleva salvare lo è, con questo nome.
    fn saved(&mut self, name: &str);

    /// Le dice quale file dei documenti usare o creare. L'errore è una frase per l'utente.
    fn give_path(&mut self, path: &str) -> Result<(), String>;

    /// È finita, o non vuole più il file.
    fn is_gone(&self) -> bool;

    /// Da attendere insieme agli eventi della finestra, per accorgersi che l'applicazione è finita.
    #[cfg(target_os = "nova")]
    fn handle(&self) -> &nova_rt::ipc::Handle;
}

/// Un file da salvare.
pub(crate) struct Draft {
    pub(crate) name: TextEdit,
    content: Vec<u8>,
}

pub struct Chooser {
    pub(crate) root: PathBuf,
    disks: Box<dyn Disks>,
    /// Dischi con dei file.
    pub(crate) found: Vec<Disk>,
    last_look: Instant,
    /// Nome dell'applicazione, per l'utente.
    pub(crate) owner: String,
    /// Quali file si vedono.
    pub(crate) wanted: Wanted,
    /// Assente quando l'applicazione vuole ricevere un file.
    pub(crate) draft: Option<Draft>,
    asker: Box<dyn Owner>,
    /// L'applicazione può già usare i documenti, e vuole sapere solo quale file.
    pub(crate) wants_path: bool,
    /// Vuole una cartella: si sceglie quella aperta.
    pub(crate) wants_folder: bool,
    /// L'applicazione riceve il file a parti.
    is_in_parts: bool,
    /// File da consegnare a parti.
    offered: Option<File>,
    pub(crate) folder: PathBuf,
    /// Cartelle, e file che l'applicazione accetta.
    pub(crate) items: Vec<Item>,
    /// File che l'applicazione non accetta.
    pub(crate) hidden: usize,
    /// File scelto.
    pub(crate) chosen: Option<PathBuf>,
    pub(crate) search: TextEdit,
    pub(crate) finder: Option<Finder>,
    /// Che cosa non è riuscito.
    pub(crate) problem: Option<String>,
    pub(crate) scroll: f32,
    pub(crate) sidebar_scroll: f32,
    pub(crate) utc_quarters: i8,
    is_finished: bool,
}

impl Chooser {
    /// `root` è la cartella dei documenti.
    #[must_use]
    pub fn new(
        root: PathBuf,
        disks: Box<dyn Disks>,
        owner: &str,
        request: Request,
        asker: Box<dyn Owner>,
    ) -> Self {
        let is_in_parts = matches!(request, Request::OpenParts(_));
        let wants_path = request.wants_path();
        let wants_folder = matches!(request, Request::FolderPath);
        // Un file da creare: lo scrive l'applicazione.
        let request = match request {
            Request::SavePath(name) => Request::Save(Chosen {
                name,
                content: Vec::new(),
            }),
            request => request,
        };
        let (wanted, draft) = match request {
            Request::Open(wanted) | Request::OpenParts(wanted) | Request::OpenPath(wanted) => {
                (Some(wanted), None)
            }
            Request::SavePath(_) | Request::FolderPath => (None, None),
            Request::Save(file) => {
                // Lo propone l'applicazione: uno che non va bene lascia il campo vuoto.
                let proposed = Some(file.name).filter(|name| check_name(name).is_ok());
                let proposed = proposed.unwrap_or_default();
                // L'estensione dice che file è, e non si sceglie: si aggiunge alla fine.
                let parts = proposed.rsplit_once('.').and_then(|(name, ending)| {
                    let ending = ending.to_ascii_lowercase();
                    Some((name, Wanted::new(&[&ending], MAX_FILE)?))
                });
                let (name, wanted) = parts.unzip();
                let name = TextEdit::with_text(name.unwrap_or(&proposed));
                let content = file.content;
                (wanted, Some(Draft { name, content }))
            }
        };
        let wanted = wanted.unwrap_or_else(Wanted::any);
        let mut chooser = Self {
            folder: root.clone(),
            root,
            disks,
            found: Vec::new(),
            last_look: Instant::now(),
            owner: owner.into(),
            wanted,
            draft,
            asker,
            wants_path,
            wants_folder,
            is_in_parts,
            offered: None,
            items: Vec::new(),
            hidden: 0,
            chosen: None,
            search: TextEdit::default(),
            finder: None,
            problem: None,
            scroll: 0.0,
            sidebar_scroll: 0.0,
            utc_quarters: 0,
            is_finished: false,
        };
        chooser.look();
        chooser.read();
        chooser
    }

    pub(crate) fn disk(&self) -> Option<&Disk> {
        let mut disks = self.found.iter();
        disks.find(|disk| self.folder.starts_with(&disk.path))
    }

    /// Cartella superiore, se non si esce dai documenti o dal disco.
    pub(crate) fn parent(&self) -> Option<&Path> {
        let top = self.disk().map_or(&self.root, |disk| &disk.path);
        self.folder.parent().filter(|_| self.folder != *top)
    }

    fn look(&mut self) -> bool {
        self.last_look = Instant::now();
        let mut found = self.disks.look();
        if self.wants_path {
            // Il permesso dell'applicazione riguarda solo i documenti.
            found.clear();
        }
        found.retain(|disk| disk.content == Content::Files);
        if found == self.found {
            return false;
        }
        let was_on_disk = self.disk().is_some();
        self.found = found;
        if was_on_disk && self.disk().is_none() {
            self.open(self.root.clone());
            self.problem = Some("Il disco è stato tolto.".into());
        }
        true
    }

    fn read(&mut self) {
        self.chosen = None;
        self.scroll = 0.0;
        self.hidden = 0;
        self.items.clear();
        self.finder = None;
        let opened = match self.disk().cloned() {
            Some(disk) => self.disks.open(&disk).map_err(io::Error::other),
            None => Ok(()),
        };
        let search = self.search.text().trim();
        if !search.is_empty() {
            self.finder = Some(Finder::new(self.folder.clone(), search));
        }
        let read = opened.and_then(|()| match self.finder {
            Some(_) => Ok(Vec::new()),
            None => read_folder(&self.folder),
        });
        match read {
            Ok(items) => self.show(items),
            Err(error) => {
                self.finder = None;
                self.problem = Some(about(&self.folder, &error));
            }
        }
    }

    /// Mostra solo ciò che l'applicazione accetta, e le cartelle.
    fn show(&mut self, mut items: Vec<Item>) {
        let all = items.len();
        items
            .retain(|item| item.is_folder || !self.wants_folder && self.wanted.accepts(&item.name));
        self.hidden = all - items.len();
        self.items = items;
    }

    fn open(&mut self, folder: PathBuf) {
        self.folder = folder;
        self.search = TextEdit::default();
        self.problem = None;
        self.read();
    }

    fn press(&mut self, index: usize) {
        let Some(item) = self.items.get(index) else {
            return;
        };
        let path = item.path.clone();
        if item.is_folder {
            self.open(path);
        } else if self.draft.is_some() {
            // Un file che esiste già non si sostituisce.
        } else if self.chosen.as_ref() == Some(&path) {
            // Come un doppio clic.
            self.send();
        } else {
            self.problem = None;
            self.chosen = Some(path);
        }
    }

    fn send(&mut self) {
        if self.wants_folder {
            self.chosen = Some(self.folder.clone());
        }
        let Some(path) = &self.chosen else {
            return;
        };
        let name = rusty_files::name(path);
        let sent = if self.wants_path {
            let path = path.clone();
            self.give_path(&path)
        } else if self.is_in_parts {
            self.offer(&name)
        } else {
            match read_file(path, self.wanted.max_length()) {
                Ok(Some(content)) => self.asker.send(&name, &content),
                Ok(None) => {
                    let limit = nova_ui::size(u64::from(self.wanted.max_length()));
                    Err(format!(
                        "«{name}» è troppo grande: {} accetta al massimo {limit}.",
                        self.owner
                    ))
                }
                Err(error) => Err(about(path, &error)),
            }
        };
        match sent {
            Ok(()) => self.is_finished = true,
            Err(problem) => self.problem = Some(problem),
        }
    }

    fn give_path(&mut self, path: &Path) -> Result<(), String> {
        let path = path.strip_prefix(&self.root).unwrap_or(path);
        let path = if path == Path::new("") {
            Path::new(".")
        } else {
            path
        };
        self.asker.give_path(&path.to_string_lossy())
    }

    /// Con la finestra ancora aperta: dopo un errore l'utente ne può scegliere un altro.
    fn offer(&mut self, name: &str) -> Result<(), String> {
        let Some(path) = &self.chosen else {
            return Ok(());
        };
        let opened = File::open(path).and_then(|file| Ok((file.metadata()?.len(), file)));
        let (length, file) = opened.map_err(|error| about(path, &error))?;
        self.asker.offer(name, length)?;
        self.offered = Some(file);
        Ok(())
    }

    /// Da chiamare dopo la chiusura della finestra. Il disco del file resta in uso fino alla fine.
    pub fn serve(&mut self) {
        if let Some(file) = self.offered.take() {
            self.asker.serve(file);
        }
    }

    fn save(&mut self) {
        let Some(draft) = &self.draft else {
            return;
        };
        let mut name = draft.name.text().trim().to_owned();
        if !name.is_empty() && !self.wanted.accepts(&name) {
            name.extend(self.wanted.endings().take(1).flat_map(|end| [".", end]));
        }
        if self.wants_path {
            let target = self.folder.join(&name);
            let given = check_name(&name)
                .map_err(String::from)
                .and_then(|()| check_free(&target, &name))
                .and_then(|()| self.give_path(&target));
            match given {
                Ok(()) => self.is_finished = true,
                Err(problem) => self.problem = Some(problem),
            }
            return;
        }
        let disk = self.disk().cloned();
        let saved = check_name(&name).map_err(String::from).and_then(|()| {
            if let Some(disk) = &disk {
                self.disks.change(disk)?;
            }
            let written = save(&self.folder, &name, &draft.content);
            // Anche dopo un errore, altrimenti il disco non si potrebbe togliere.
            let closed = disk.map_or(Ok(()), |disk| self.disks.save(&disk));
            written.and(closed)
        });
        match saved {
            Ok(()) => {
                self.asker.saved(&name);
                self.is_finished = true;
            }
            Err(problem) => self.problem = Some(problem),
        }
    }

    fn activate(&mut self, id: WidgetId) {
        let at =
            |list: WidgetId, count: usize| (0..count).find(|index| id == list.item(*index as u32));
        if let Some(index) = at(ITEM, self.items.len().min(MAX_SHOWN)) {
            self.press(index);
        } else if let Some(index) = at(DISK, self.found.len()) {
            self.open(self.found[index].path.clone());
        } else {
            match id {
                DOCUMENTS => self.open(self.root.clone()),
                UP => {
                    if let Some(folder) = self.parent() {
                        self.open(folder.into());
                    }
                }
                CHOOSE if self.draft.is_some() => self.save(),
                CHOOSE => self.send(),
                CANCEL => self.is_finished = true,
                _ => {}
            }
        }
    }
}

impl Drop for Chooser {
    fn drop(&mut self) {
        // Altrimenti altri programmi non potrebbero modificarli.
        for disk in &self.found {
            self.disks.close(disk);
        }
    }
}

/// Contenuto di un file, o niente se supera `limit`.
fn read_file(path: &Path, limit: u32) -> io::Result<Option<Vec<u8>>> {
    let file = File::open(path)?;
    let limit = u64::from(limit);
    let length = file.metadata()?.len();
    if length > limit {
        return Ok(None);
    }
    let mut content = Vec::with_capacity(length as usize);
    // Nel frattempo può crescere.
    file.take(limit + 1).read_to_end(&mut content)?;
    Ok((content.len() as u64 <= limit).then_some(content))
}

impl Application for Chooser {
    fn zoned(&mut self, utc_quarters: i8) {
        self.utc_quarters = utc_quarters;
    }

    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        self.show_window(theme, width, height)
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(id) => self.activate(id),
            Action::Edit(SEARCH, command) => {
                self.search.apply(command);
                self.problem = None;
                self.read();
            }
            Action::Edit(NAME, command) => {
                if let Some(draft) = &mut self.draft {
                    draft.name.apply(command);
                    self.problem = None;
                }
            }
            Action::Submit(NAME) => self.save(),
            Action::Scroll(LIST | CONTENT, offset) => self.scroll = offset,
            Action::Scroll(SIDEBAR, offset) => self.sidebar_scroll = offset,
            _ => {}
        }
    }

    fn pause(&self) -> Option<Duration> {
        Some(match &self.finder {
            Some(finder) if !finder.is_done() => Duration::ZERO,
            _ => LOOK.saturating_sub(self.last_look.elapsed()),
        })
    }

    fn work(&mut self) -> bool {
        if self.asker.is_gone() {
            self.is_finished = true;
            return false;
        }
        if let Some(mut finder) = self.finder.take_if(|finder| !finder.is_done()) {
            let mut items = std::mem::take(&mut self.items);
            finder.step(&mut items);
            let hidden = self.hidden;
            self.show(items);
            self.hidden += hidden;
            self.finder = Some(finder);
            return true;
        }
        self.last_look.elapsed() >= LOOK && self.look()
    }

    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle> {
        vec![self.asker.handle()]
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }
}
