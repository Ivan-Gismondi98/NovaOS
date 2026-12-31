//! Stato della finestra e azioni dell'utente.

use std::io;
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

use nova_password_archive::{Archive, Entry, Error, Opener, Text};
use nova_passwords::{Lock, Origin};
use nova_ui::Application;
use nova_ui::core::{Action, EditCommand, Layer, TextEdit, WidgetId};
use nova_ui::theme::ResolvedTheme;

use crate::view::{CANCEL, LIST, OPEN, PASSWORD, USE};

/// Tra uno sguardo e l'altro mentre si ricava la chiave.
const FOLLOW: Duration = Duration::from_millis(50);
/// Tra un controllo e l'altro del blocco automatico.
const CHECK: Duration = Duration::from_secs(1);
/// Byte della password principale.
const MAX_FIELD: usize = 1024;

/// Programma che ha chiesto la password.
pub trait Owner {
    /// Gli consegna una voce. L'errore è una frase per l'utente.
    fn give(&mut self, user: &str, password: &str) -> Result<(), String>;

    /// È finito, o non vuole più la password.
    fn is_gone(&self) -> bool;

    /// Da attendere insieme agli eventi della finestra, per accorgersi che il programma è finito.
    #[cfg(target_os = "nova")]
    fn handle(&self) -> &nova_rt::ipc::Handle;
}

/// Ciò che la finestra chiede al sistema.
pub trait Services {
    /// L'archivio, o `None` se non c'è ancora.
    fn read(&mut self) -> io::Result<Option<Vec<u8>>>;

    /// Tempo dall'avvio.
    fn now(&self) -> Duration;
}

pub(crate) enum Screen {
    /// Non c'è nulla da consegnare, con il motivo.
    Useless(&'static str),
    Locked,
    /// Le voci di questo sito, dopo la password principale.
    Open(Vec<Entry>),
}

pub struct Chooser {
    services: Box<dyn Services>,
    asker: Box<dyn Owner>,
    /// Nome del programma, per l'utente.
    pub(crate) owner: String,
    /// Sito della pagina.
    pub(crate) origin: Origin,
    pub(crate) screen: Screen,
    /// Cifrato. Assente se non si può usare.
    file: Option<Vec<u8>>,
    lock: Lock,
    /// Calcolo in corso: Argon2id è lento di proposito.
    worker: Option<JoinHandle<Result<Archive, Error>>>,
    pub(crate) password: TextEdit,
    /// Che cosa non va nella password principale.
    pub(crate) error: Option<&'static str>,
    /// Che cosa non è riuscito.
    pub(crate) problem: Option<String>,
    pub(crate) scroll: f32,
    is_finished: bool,
}

const MISSING: &str = "Non c'è ancora un archivio di password. Crealo con RustyVault.";
const UNREADABLE: &str = "L'archivio di RustyVault non si riesce a leggere dal disco.";
const DAMAGED: &str =
    "L'archivio è alterato o incompleto. Aprilo con RustyVault, che può usarne una copia.";
const MEMORY: &str = "Non c'è abbastanza memoria libera. Chiudi qualche applicazione e riprova.";

/// L'origine di una voce. Chi l'ha scritta può aver tralasciato il protocollo, che allora è quello cifrato, o aver
/// copiato l'indirizzo di una pagina.
fn origin(site: &str) -> Option<Origin> {
    let site = site.trim();
    let (scheme, rest) = site.split_once("://").unwrap_or(("https", site));
    let place = rest.split(['/', '?', '#']).next()?;
    Origin::parse(&format!("{}://{place}", scheme.to_ascii_lowercase()))
}

impl Chooser {
    /// `origin` è quella della pagina, come `https://esempio.it`. `None` se non è un sito.
    #[must_use]
    pub fn new(
        mut services: Box<dyn Services>,
        owner: &str,
        origin: &str,
        asker: Box<dyn Owner>,
    ) -> Option<Self> {
        let origin = Origin::parse(origin)?;
        let (file, screen) = match services.read() {
            Ok(Some(file)) => (Some(file), Screen::Locked),
            Ok(None) => (None, Screen::Useless(MISSING)),
            Err(error) => {
                eprintln!("Archivio non letto: {error}");
                (None, Screen::Useless(UNREADABLE))
            }
        };
        Some(Self {
            services,
            asker,
            owner: owner.into(),
            origin,
            screen,
            file,
            lock: Lock::closed(),
            worker: None,
            password: TextEdit::secret(),
            error: None,
            problem: None,
            scroll: 0.0,
            is_finished: false,
        })
    }

    pub(crate) fn is_working(&self) -> bool {
        self.worker.is_some()
    }

    fn open(&mut self) {
        let password = Text::new(self.password.text().into());
        if password.is_empty() {
            self.error = Some("Scrivi la password principale.");
            return;
        }
        let Some(file) = self.file.clone() else {
            return;
        };
        self.error = None;
        let work = move || Archive::open(&file, Opener::Password(&password));
        match Builder::new().spawn(work) {
            Ok(worker) => self.worker = Some(worker),
            Err(_) => self.problem = Some(MEMORY.into()),
        }
    }

    fn end(&mut self, result: Result<Archive, Error>) {
        match result {
            Ok(archive) => {
                self.password = TextEdit::secret();
                self.file = None;
                // Delle altre voci qui non resta nulla.
                let mut entries = archive.entries;
                entries.retain(|entry| {
                    let is_empty = entry.user.is_empty() && entry.password.is_empty();
                    !is_empty && origin(&entry.site).as_ref() == Some(&self.origin)
                });
                self.lock.open(self.services.now());
                self.screen = Screen::Open(entries);
            }
            Err(Error::Key) => self.error = Some("Non è quella giusta."),
            Err(Error::Memory) => self.problem = Some(MEMORY.into()),
            Err(_) => {
                self.file = None;
                self.screen = Screen::Useless(DAMAGED);
            }
        }
    }

    fn give(&mut self, index: usize) {
        let Screen::Open(entries) = &self.screen else {
            return;
        };
        let Some(entry) = entries.get(index) else {
            return;
        };
        match self.asker.give(&entry.user, &entry.password) {
            Ok(()) => self.is_finished = true,
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Chi si è allontanato non lascia le voci sullo schermo.
    fn end_if_idle(&mut self) -> bool {
        let is_open = matches!(self.screen, Screen::Open(_));
        if is_open && self.lock.remaining(self.services.now()).is_none() {
            self.is_finished = true;
        }
        self.is_finished
    }
}

impl Application for Chooser {
    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        self.draw(theme, width, height)
    }

    fn act(&mut self, action: Action) {
        if action == Action::Activate(CANCEL) {
            self.is_finished = true;
            return;
        }
        // Il calcolo in corso usa la password scritta prima.
        if self.is_working() || self.end_if_idle() {
            return;
        }
        self.lock.touch(self.services.now());
        match action {
            Action::Activate(OPEN) | Action::Submit(PASSWORD) => self.open(),
            Action::Activate(id) => {
                if let Screen::Open(entries) = &self.screen
                    && let Some(index) =
                        (0..entries.len()).find(|index| id == USE.item(*index as u32))
                {
                    self.give(index);
                }
            }
            Action::Edit(PASSWORD, command) => {
                let is_full = self.password.text().len() >= MAX_FIELD;
                if !(is_full && matches!(command, EditCommand::Insert(_))) {
                    self.password.apply(command);
                }
                self.error = None;
            }
            Action::Scroll(LIST, offset) => self.scroll = offset,
            _ => {}
        }
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        Some(match &self.screen {
            Screen::Locked => (1, PASSWORD),
            Screen::Open(entries) if !entries.is_empty() => (2, USE.item(0)),
            Screen::Open(_) | Screen::Useless(_) => (2, CANCEL),
        })
    }

    fn pause(&self) -> Option<Duration> {
        if self.is_working() {
            return Some(FOLLOW);
        }
        matches!(self.screen, Screen::Open(_)).then_some(CHECK)
    }

    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle> {
        vec![self.asker.handle()]
    }

    fn work(&mut self) -> bool {
        if self.asker.is_gone() {
            self.is_finished = true;
            return false;
        }
        if let Some(worker) = self.worker.take_if(|worker| worker.is_finished()) {
            // Un arresto del calcolo può dipendere solo dalla memoria.
            let result = worker.join().unwrap_or(Err(Error::Memory));
            self.end(result);
            return true;
        }
        self.end_if_idle()
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_site_can_be_written_in_the_usual_ways() {
        let page = Origin::parse("https://esempio.it");
        for site in [
            "https://esempio.it",
            "esempio.it",
            " HTTPS://Esempio.it/accesso?da=qui ",
            "https://esempio.it:443/",
        ] {
            assert_eq!(origin(site), page, "{site}");
        }
        for site in [
            "",
            "http://esempio.it",
            "www.esempio.it",
            "esempio.it.truffa.example",
            "https://esempio.it@truffa.example",
            "https://truffa.example/esempio.it",
            "javascript://esempio.it",
        ] {
            assert_ne!(origin(site), page, "{site}");
        }
    }
}
