//! Stato della finestra.

use std::io;
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

use nova_password_archive::{Archive, Entry, Error, MIN_PASSWORD, Opener, RecoveryKey, Text};
use nova_passwords::{Lock, Rules, generate};
use nova_ui::core::{Action, EditCommand, Layer, TextEdit, WidgetId};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{Application, ClipboardRequest, fold};

use crate::text;
use crate::view::{
    AGAIN, BACK, CANCEL, CHANGE, COPY, COPY_PASSWORD, COPY_USER, CREATE, CURRENT, DELETE, DRAFT,
    EDIT, ENTRY, FORGOTTEN, GENERATE, KEYS, LIST, LOCK, NEW, OPEN, PASSWORD, RECOVERY, RESTORE,
    SAVE, SEARCH, SHOW, WRITTEN,
};

pub const TITLE: &str = "RustyVault";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (680, 620);
pub const MINIMUM: (u32, u32) = (420, 400);

/// Tra uno sguardo e l'altro mentre si ricava una chiave.
const FOLLOW: Duration = Duration::from_millis(50);
/// Tra un controllo e l'altro del blocco automatico.
const CHECK: Duration = Duration::from_secs(1);
/// Byte di un campo.
const MAX_FIELD: usize = 1024;

/// Nome proposto per una copia dell'archivio.
const COPY_NAME: &str = "Password di RustyVault.vault";

type Random = fn(&mut [u8]) -> io::Result<()>;

/// Ciò che la finestra chiede al sistema.
pub trait Services {
    /// L'archivio, o `None` se non c'è ancora.
    fn read(&mut self) -> io::Result<Option<Vec<u8>>>;

    /// Sostituisce l'archivio. In caso di errore resta quello di prima.
    fn save(&mut self, file: &[u8]) -> io::Result<()>;

    /// Tempo dall'avvio.
    fn now(&self) -> Duration;

    /// Secondi dal 1970.
    fn date(&self) -> u64;

    /// Chiede all'utente dove salvare una copia dell'archivio. La risposta arriva da [`Self::answer`].
    fn ask_place(&mut self, name: &str, file: &[u8]) -> Result<(), String>;

    /// Chiede all'utente una copia da usare. La risposta arriva da [`Self::answer`].
    fn ask_copy(&mut self) -> Result<(), String>;

    /// Che cosa ha deciso l'utente nell'ultima finestra aperta, se lo ha fatto.
    fn answer(&mut self) -> Option<Answer>;

    /// Si attiva quando c'è una risposta.
    #[cfg(target_os = "nova")]
    fn handle(&self) -> Option<&nova_rt::ipc::Handle>;
}

/// Risposta dell'utente nella finestra di sistema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Cancelled,
    /// La copia è stata salvata con questo nome.
    Saved(String),
    /// La copia da usare.
    Copy(Vec<u8>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Screen {
    /// Il file c'è, ma non si legge.
    Unreadable,
    /// Non c'è ancora un archivio.
    Create,
    Locked,
    /// La password principale è perduta: si usa la chiave di recupero.
    Forgotten,
    /// Si mostra la nuova chiave di recupero.
    Recovery,
    Home,
    /// Una voce, dalla posizione nell'archivio.
    Entry(usize),
    /// Una voce da modificare, o nuova.
    Edit(Option<usize>),
    /// Cambio della password principale.
    Keys,
}

/// Archivio con chiavi nuove, da conservare quando l'utente ha scritto quella di recupero.
type Renewed = (Archive, RecoveryKey);

enum Done {
    Opened(Archive),
    Renewed(Renewed),
}

/// La finestra.
pub struct Vault {
    services: Box<dyn Services>,
    random: Random,
    pub(crate) screen: Screen,
    archive: Option<Archive>,
    lock: Lock,
    /// Copia scelta dall'utente: diventa l'archivio soltanto quando si è aperta.
    copy: Option<Vec<u8>>,
    /// L'utente sta scegliendo un file nella finestra di sistema.
    is_asking: bool,
    /// L'archivio del computer è alterato: solo allora una copia può prenderne il posto.
    pub(crate) is_damaged: bool,
    /// Calcolo in corso: Argon2id è lento di proposito.
    worker: Option<JoinHandle<Result<Done, Error>>>,
    renewed: Option<Archive>,
    /// Chiave di recupero da mostrare.
    pub(crate) recovery: Option<Text>,
    pub(crate) search: TextEdit,
    pub(crate) current: TextEdit,
    pub(crate) password: TextEdit,
    pub(crate) again: TextEdit,
    pub(crate) recovery_field: TextEdit,
    /// Titolo, sito, nome utente, password e note della voce che si modifica.
    pub(crate) draft: [TextEdit; 5],
    pub(crate) is_shown: bool,
    /// L'utente ha chiesto di eliminare la voce e deve confermare.
    pub(crate) is_deleting: bool,
    /// Campo errato, con il motivo.
    pub(crate) error: Option<(WidgetId, String)>,
    pub(crate) message: Option<String>,
    clipboard: Option<ClipboardRequest>,
    /// Cambia a ogni schermata che comincia da un campo.
    focus: u32,
    pub(crate) scroll: f32,
}

impl Vault {
    #[must_use]
    pub fn new(services: Box<dyn Services>, random: Random) -> Self {
        let mut vault = Self {
            services,
            random,
            screen: Screen::Unreadable,
            archive: None,
            lock: Lock::closed(),
            copy: None,
            is_asking: false,
            is_damaged: false,
            worker: None,
            renewed: None,
            recovery: None,
            search: TextEdit::default(),
            current: TextEdit::secret(),
            password: TextEdit::secret(),
            again: TextEdit::secret(),
            recovery_field: TextEdit::default(),
            draft: Default::default(),
            is_shown: false,
            is_deleting: false,
            error: None,
            message: None,
            clipboard: None,
            focus: 0,
            scroll: 0.0,
        };
        let screen = match vault.services.read() {
            Ok(Some(_)) => Screen::Locked,
            Ok(None) => Screen::Create,
            Err(error) => {
                eprintln!("Archivio non letto: {error}");
                Screen::Unreadable
            }
        };
        vault.show(screen);
        vault
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        self.archive
            .as_ref()
            .map_or(&[], |archive| &archive.entries)
    }

    pub(crate) fn is_working(&self) -> bool {
        self.worker.is_some()
    }

    pub(crate) fn is_asking(&self) -> bool {
        self.is_asking
    }

    /// Vero se si sta per aprire una copia scelta dall'utente, e non l'archivio del computer.
    pub(crate) fn is_copy(&self) -> bool {
        self.copy.is_some()
    }

    /// Voci che contengono ciò che si cerca, in ordine di titolo, con la loro posizione.
    pub(crate) fn found(&self) -> Vec<(usize, &Entry)> {
        let wanted = fold(self.search.text().trim());
        let mut found: Vec<_> = self.entries().iter().enumerate().collect();
        found.retain(|(_, entry)| {
            let texts = [&entry.title, &entry.site, &entry.user];
            texts.iter().any(|text| fold(text).contains(&wanted))
        });
        found.sort_by_cached_key(|(position, entry)| (fold(&entry.title), *position));
        found
    }

    fn show(&mut self, screen: Screen) {
        self.screen = screen;
        for field in [&mut self.current, &mut self.password, &mut self.again] {
            *field = TextEdit::secret();
        }
        self.recovery_field = TextEdit::default();
        self.draft = Default::default();
        self.is_shown = false;
        self.is_deleting = false;
        self.error = None;
        self.message = None;
        self.scroll = 0.0;
        self.focus += 1;
    }

    /// Dimentica tutto ciò che è in chiaro.
    fn close(&mut self) {
        self.archive = None;
        self.renewed = None;
        self.recovery = None;
        self.lock.close();
        self.search = TextEdit::default();
        self.show(Screen::Locked);
    }

    /// Esegue un calcolo lento senza fermare la finestra.
    fn start(&mut self, work: impl FnOnce(Random) -> Result<Done, Error> + Send + 'static) {
        let random = self.random;
        self.error = None;
        self.message = None;
        match Builder::new().spawn(move || work(random)) {
            Ok(worker) => self.worker = Some(worker),
            Err(_) => self.message = Some(text::explain(Error::Memory).into()),
        }
    }

    /// La nuova password principale, se le due copie coincidono.
    fn new_password(&mut self) -> Option<Text> {
        let password = self.password.text();
        if password.chars().count() < MIN_PASSWORD {
            self.error = Some((PASSWORD, text::too_short()));
            return None;
        }
        if password != self.again.text() {
            self.error = Some((AGAIN, "Le due password sono diverse.".into()));
            return None;
        }
        Some(Text::new(password.into()))
    }

    fn create(&mut self) {
        let Some(password) = self.new_password() else {
            return;
        };
        self.start(move |mut random| {
            let recovery = new_recovery(random)?;
            let archive = Archive::create(&password, &recovery, &mut random)?;
            Ok(Done::Renewed((archive, recovery)))
        });
    }

    /// L'archivio, o la copia che dovrà prenderne il posto.
    fn read(&mut self) -> Option<Vec<u8>> {
        if self.copy.is_some() {
            return self.copy.clone();
        }
        let file = self.services.read().ok().flatten();
        if file.is_none() {
            self.message = Some("L'archivio non si riesce a leggere dal disco.".into());
        }
        file
    }

    fn open(&mut self) {
        let password = Text::new(self.password.text().into());
        if password.is_empty() {
            self.error = Some((PASSWORD, "Scrivi la password principale.".into()));
            return;
        }
        let Some(file) = self.read() else {
            return;
        };
        self.start(move |_| Archive::open(&file, Opener::Password(&password)).map(Done::Opened));
    }

    /// Apre con la chiave di recupero e sceglie chiavi nuove.
    fn restore(&mut self) {
        let Some(old) = RecoveryKey::parse(self.recovery_field.text()) else {
            let problem = "Non è una chiave di recupero: controlla di averla copiata tutta.";
            self.error = Some((RECOVERY, problem.into()));
            return;
        };
        let Some(password) = self.new_password() else {
            return;
        };
        let Some(file) = self.read() else {
            return;
        };
        self.start(move |random| {
            let archive = Archive::open(&file, Opener::Recovery(&old))?;
            renew(archive, &password, random)
        });
    }

    /// Cambia le chiavi dopo aver chiesto di nuovo la password attuale.
    fn change(&mut self) {
        let current = Text::new(self.current.text().into());
        if current.is_empty() {
            self.error = Some((CURRENT, "Scrivi la password attuale.".into()));
            return;
        }
        let Some(password) = self.new_password() else {
            return;
        };
        let Some(file) = self.read() else {
            return;
        };
        self.start(move |random| {
            let archive = Archive::open(&file, Opener::Password(&current))?;
            renew(archive, &password, random)
        });
    }

    fn end(&mut self, result: Result<Done, Error>) {
        match result {
            Ok(Done::Opened(archive)) => {
                if let Some(copy) = &self.copy {
                    if let Err(error) = self.services.save(copy) {
                        self.message = Some(not_saved(&error));
                        return;
                    }
                    self.copy = None;
                }
                self.is_damaged = false;
                self.archive = Some(archive);
                self.lock.open(self.services.now());
                self.show(Screen::Home);
            }
            Ok(Done::Renewed((archive, recovery))) => {
                self.renewed = Some(archive);
                self.lock.open(self.services.now());
                self.show(Screen::Recovery);
                self.recovery = Some(recovery.text());
            }
            Err(Error::Key) => {
                let field = match self.screen {
                    Screen::Forgotten => RECOVERY,
                    Screen::Keys => CURRENT,
                    _ => PASSWORD,
                };
                self.error = Some((field, text::explain(Error::Key).into()));
            }
            Err(error) => {
                let is_damaged = error == Error::Damaged;
                self.is_damaged |= is_damaged && self.copy.is_none();
                self.message = Some(if is_damaged && self.copy.is_some() {
                    text::DAMAGED_COPY.into()
                } else {
                    text::explain(error).into()
                });
            }
        }
    }

    /// L'utente ha scritto la chiave di recupero: solo ora le chiavi nuove prendono il posto delle vecchie.
    fn keep_renewed(&mut self) {
        let Some(archive) = self.renewed.take() else {
            return;
        };
        if let Err(problem) = self.save(&archive) {
            self.message = Some(problem);
            self.renewed = Some(archive);
            return;
        }
        self.archive = Some(archive);
        self.copy = None;
        self.is_damaged = false;
        self.recovery = None;
        self.show(Screen::Home);
    }

    fn save(&mut self, archive: &Archive) -> Result<(), String> {
        let file = archive.write(&mut self.random).map_err(text::explain)?;
        self.services.save(&file).map_err(|error| not_saved(&error))
    }

    /// Salva dove vuole l'utente una copia del file, cifrata com'è.
    fn save_copy(&mut self) {
        let Some(file) = self.read() else {
            return;
        };
        let result = self.services.ask_place(COPY_NAME, &file);
        self.ask(result);
    }

    fn ask(&mut self, result: Result<(), String>) {
        self.is_asking = result.is_ok();
        self.message = result.err();
    }

    fn hear(&mut self, answer: Answer) {
        self.is_asking = false;
        match answer {
            Answer::Cancelled => {}
            Answer::Saved(name) => {
                self.message = Some(format!(
                    "Copia salvata: «{name}». Si apre con la password principale di adesso."
                ));
            }
            Answer::Copy(file) => {
                self.copy = Some(file);
                self.show(Screen::Locked);
            }
        }
    }

    /// Lascia la copia e torna a ciò che c'è sul computer.
    fn leave_copy(&mut self) {
        self.copy = None;
        self.show(if self.is_damaged {
            Screen::Locked
        } else {
            Screen::Create
        });
    }

    /// Cambia le voci. Se non si riesce a salvarle, restano quelle di prima.
    fn update(&mut self, change: impl FnOnce(&mut Vec<Entry>)) -> bool {
        let Some(mut archive) = self.archive.take() else {
            return false;
        };
        let old = archive.entries.clone();
        change(&mut archive.entries);
        let result = self.save(&archive);
        if let Err(problem) = &result {
            archive.entries = old;
            self.message = Some(problem.clone());
        }
        self.archive = Some(archive);
        result.is_ok()
    }

    fn edit_entry(&mut self, position: Option<usize>) {
        let entry = position.and_then(|position| self.entries().get(position));
        let entry = entry.cloned().unwrap_or_default();
        self.show(Screen::Edit(position));
        let texts = [
            &entry.title,
            &entry.site,
            &entry.user,
            &entry.password,
            &entry.notes,
        ];
        self.draft = texts.map(|text| TextEdit::with_text(text.as_str()));
        self.hide_draft_password(true);
    }

    fn hide_draft_password(&mut self, is_hidden: bool) {
        let text = std::mem::take(&mut self.draft[3]);
        self.draft[3] = if is_hidden {
            let mut field = TextEdit::secret();
            text.text()
                .chars()
                .for_each(|character| field.apply(EditCommand::Insert(character)));
            field
        } else {
            TextEdit::with_text(text.text())
        };
        self.is_shown = !is_hidden;
    }

    fn save_entry(&mut self, position: Option<usize>) {
        let [title, site, user, password, notes] = self
            .draft
            .each_ref()
            .map(|field| Text::new(field.text().trim().into()));
        // Gli spazi di una password contano.
        let password = if password.is_empty() {
            password
        } else {
            Text::new(self.draft[3].text().into())
        };
        if title.is_empty() {
            let problem = "Scrivi un nome, per esempio quello del sito.";
            self.error = Some((DRAFT.item(0), problem.into()));
            return;
        }
        let entry = Entry {
            title,
            site,
            user,
            password,
            notes,
            changed: self.services.date(),
        };
        let mut saved = position.unwrap_or(self.entries().len());
        let is_saved = self.update(|entries| match entries.get_mut(saved) {
            Some(old) => *old = entry,
            None => {
                saved = entries.len();
                entries.push(entry);
            }
        });
        if is_saved {
            self.show(Screen::Entry(saved));
        }
    }

    fn generate(&mut self) {
        let random = self.random;
        let password = generate(&Rules::default(), |bytes| random(bytes).is_ok());
        let Some(password) = password else {
            self.message = Some(text::explain(Error::Random).into());
            return;
        };
        self.draft[3] = TextEdit::with_text(password.as_str());
        self.is_shown = true;
    }

    fn activate(&mut self, id: WidgetId) {
        match (id, self.screen) {
            (COPY, Screen::Home) => self.save_copy(),
            (COPY, Screen::Create | Screen::Locked) => {
                let result = self.services.ask_copy();
                self.ask(result);
            }
            (BACK, Screen::Locked) => self.leave_copy(),
            (BACK, Screen::Forgotten) => self.show(Screen::Locked),
            (BACK, Screen::Edit(Some(position))) => self.show(Screen::Entry(position)),
            (BACK, _) => self.show(Screen::Home),
            (CREATE, Screen::Create) => self.create(),
            (OPEN, Screen::Locked) => self.open(),
            (FORGOTTEN, _) => self.show(Screen::Forgotten),
            (RESTORE, Screen::Forgotten) => self.restore(),
            (CHANGE, Screen::Keys) => self.change(),
            (WRITTEN, Screen::Recovery) => self.keep_renewed(),
            (LOCK, _) => self.close(),
            (KEYS, _) => self.show(Screen::Keys),
            (NEW, _) => self.edit_entry(None),
            (EDIT, Screen::Entry(position)) => self.edit_entry(Some(position)),
            (SAVE, Screen::Edit(position)) => self.save_entry(position),
            (GENERATE, Screen::Edit(_)) => self.generate(),
            (SHOW, Screen::Edit(_)) => self.hide_draft_password(self.is_shown),
            (SHOW, _) => self.is_shown = !self.is_shown,
            (COPY_USER | COPY_PASSWORD, Screen::Entry(position)) => self.copy(id, position),
            (CANCEL, _) => self.is_deleting = false,
            (DELETE, Screen::Entry(position)) => self.delete(position),
            _ => {
                let found = self.found();
                let mut positions = found.iter().map(|(position, _)| *position);
                let chosen = positions.find(|position| id == ENTRY.item(*position as u32));
                if let Some(position) = chosen {
                    self.show(Screen::Entry(position));
                }
            }
        }
    }

    fn copy(&mut self, id: WidgetId, position: usize) {
        let Some(entry) = self.entries().get(position) else {
            return;
        };
        let (request, message) = if id == COPY_USER {
            (
                ClipboardRequest::Copy(entry.user.to_string()),
                "Nome utente copiato.",
            )
        } else {
            (
                ClipboardRequest::CopyBriefly(entry.password.to_string()),
                "Password copiata. Tra un minuto sparisce dagli appunti.",
            )
        };
        self.clipboard = Some(request);
        self.message = Some(message.into());
    }

    fn delete(&mut self, position: usize) {
        if !self.is_deleting {
            self.is_deleting = true;
            return;
        }
        let title = self
            .entries()
            .get(position)
            .map(|entry| entry.title.to_string());
        let is_done = self.update(|entries| {
            if position < entries.len() {
                entries.remove(position);
            }
        });
        if is_done {
            self.show(Screen::Home);
            self.message = Some(format!("«{}» eliminata.", title.unwrap_or_default()));
        }
    }

    fn edit(&mut self, id: WidgetId, command: EditCommand) {
        let mut drafts = self.draft.iter_mut().zip(0..);
        let field = match id {
            SEARCH => &mut self.search,
            CURRENT => &mut self.current,
            PASSWORD => &mut self.password,
            AGAIN => &mut self.again,
            RECOVERY => &mut self.recovery_field,
            _ => match drafts.find(|(_, number)| id == DRAFT.item(*number)) {
                Some((field, _)) => field,
                None => return,
            },
        };
        let is_full = field.text().len() >= MAX_FIELD;
        if !(is_full && matches!(command, EditCommand::Insert(_))) {
            field.apply(command);
        }
        if self.error.as_ref().is_some_and(|(wrong, _)| *wrong == id) {
            self.error = None;
        }
    }

    /// Vero se il tempo è scaduto e l'archivio si è appena chiuso.
    fn close_if_idle(&mut self) -> bool {
        let is_open = self.archive.is_some() || self.renewed.is_some();
        if !is_open || self.lock.remaining(self.services.now()).is_some() {
            return false;
        }
        let was_new = self.archive.is_none();
        self.close();
        self.copy = None;
        // La chiave di recupero nascosta non vale: senza conferma non è cambiato nulla.
        if was_new && matches!(self.services.read(), Ok(None)) {
            self.show(Screen::Create);
        }
        self.message = Some("Chiuso dopo cinque minuti senza utilizzo.".into());
        true
    }
}

fn not_saved(error: &io::Error) -> String {
    eprintln!("Archivio non salvato: {error}");
    "Non si riesce a salvare sul disco: l'archivio è rimasto come prima.".into()
}

fn new_recovery(mut random: Random) -> Result<RecoveryKey, Error> {
    RecoveryKey::generate(&mut random).map_err(|_| Error::Random)
}

fn renew(mut archive: Archive, password: &str, mut random: Random) -> Result<Done, Error> {
    let recovery = new_recovery(random)?;
    archive.change_keys(password, &recovery, &mut random)?;
    Ok(Done::Renewed((archive, recovery)))
}

impl Application for Vault {
    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        self.draw(theme, width, height)
    }

    fn act(&mut self, action: Action) {
        // Un calcolo in corso userebbe ciò che i campi contenevano prima.
        if self.is_working() || self.is_asking || self.close_if_idle() {
            return;
        }
        self.lock.touch(self.services.now());
        match action {
            Action::Activate(id) => self.activate(id),
            Action::Edit(id, command) => self.edit(id, command),
            Action::Submit(_) => match self.screen {
                Screen::Create => self.create(),
                Screen::Locked => self.open(),
                Screen::Forgotten => self.restore(),
                Screen::Keys => self.change(),
                Screen::Edit(position) => self.save_entry(position),
                _ => {}
            },
            Action::Scroll(LIST, offset) => self.scroll = offset,
            _ => {}
        }
    }

    fn take_clipboard_request(&mut self) -> Option<ClipboardRequest> {
        self.clipboard.take()
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        let id = match self.screen {
            Screen::Create | Screen::Locked => PASSWORD,
            Screen::Forgotten => RECOVERY,
            Screen::Keys => CURRENT,
            Screen::Home => SEARCH,
            Screen::Edit(_) => DRAFT.item(0),
            Screen::Unreadable | Screen::Recovery | Screen::Entry(_) => return None,
        };
        Some((self.focus, id))
    }

    fn pause(&self) -> Option<Duration> {
        if self.is_working() {
            Some(FOLLOW)
        } else {
            (self.archive.is_some() || self.renewed.is_some()).then_some(CHECK)
        }
    }

    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle> {
        self.services.handle().into_iter().collect()
    }

    fn work(&mut self) -> bool {
        if let Some(worker) = self.worker.take_if(|worker| worker.is_finished()) {
            // Un arresto del calcolo può dipendere solo dalla memoria.
            let result = worker.join().unwrap_or(Err(Error::Memory));
            self.end(result);
            return true;
        }
        if self.is_asking {
            // Chi sceglie un file sta usando il programma.
            self.lock.touch(self.services.now());
            let answer = self.services.answer();
            let is_heard = answer.is_some();
            answer.into_iter().for_each(|answer| self.hear(answer));
            return is_heard;
        }
        self.close_if_idle()
    }
}
