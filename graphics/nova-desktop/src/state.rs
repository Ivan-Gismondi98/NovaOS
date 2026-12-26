//! Ciò che la scrivania sa, e che cosa succede quando l'utente la usa.

use nova_display_protocol::{Margins, News, OpenWindow, Shortcut as Call};
use nova_ui::core::{Action, Layer};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{Application, Shortcut};

use crate::Installed;
use crate::layers::{self, APPLICATION, CLOSE, LOG_OUT, Part, USER, WINDOW, WINDOWS};

/// Tasto Esc, nella pagina 7 delle tabelle USB HID.
const ESCAPE: u16 = 0x29;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Menu {
    Windows,
    User,
    /// Ciò che non è riuscito.
    Notice(String),
}

/// Ciò che la scrivania chiede ai servizi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Launch(String),
    /// Porta davanti una finestra.
    Activate(u64),
    /// La tastiera torna alla finestra in uso.
    ReturnKeyboard,
    LogOut,
}

#[derive(Debug, Default)]
pub struct State {
    pub(crate) user: String,
    pub(crate) time: String,
    pub(crate) installed: Vec<Installed>,
    /// Applicazioni avviate: numero e nome.
    running: Vec<(u32, String)>,
    /// Dall'ultima usata.
    pub(crate) windows: Vec<OpenWindow>,
    /// Finestra in uso. Lo resta mentre la tastiera è della scrivania.
    pub(crate) current: Option<u64>,
    pub(crate) menu: Option<Menu>,
    /// Il menu è stato aperto con la tastiera.
    is_menu_called: bool,
    /// Parte della scrivania che ha la tastiera.
    keyboard: Option<Part>,
    /// Larghezza dello schermo, in punti. Zero finché non si conosce.
    pub(crate) width: f32,
    commands: Vec<Command>,
}

impl State {
    #[must_use]
    pub fn new(user: impl Into<String>) -> Self {
        Self {
            user: user.into(),
            ..Self::default()
        }
    }

    /// Ora del computer: per ora non esiste un fuso orario.
    pub fn set_time(&mut self, minute_of_day: u64) {
        self.time = format!("{:02}:{:02}", minute_of_day / 60 % 24, minute_of_day % 60);
    }

    pub fn set_installed(&mut self, installed: Vec<Installed>) {
        self.installed = installed;
    }

    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    pub fn started(&mut self, id: u32, name: impl Into<String>) {
        self.running.push((id, name.into()));
    }

    pub fn ended(&mut self, id: u32) {
        self.running.retain(|(running, _)| *running != id);
    }

    pub fn apply(&mut self, news: News) {
        match news {
            News::Closed(number) => self.windows.retain(|window| window.number != number),
            News::Open(window) => {
                if window.is_focused {
                    self.current = Some(window.number);
                } else if self.current == Some(window.number) && self.keyboard.is_none() {
                    self.current = None;
                }
                let known = self
                    .windows
                    .iter()
                    .position(|known| known.number == window.number);
                match known {
                    Some(index) if window.is_focused => {
                        self.windows.remove(index);
                        self.windows.insert(0, window);
                    }
                    Some(index) => self.windows[index] = window,
                    None => self.windows.insert(0, window),
                }
            }
        }
    }

    /// Il servizio grafico è ripartito: le finestre arrivano di nuovo, con altri numeri.
    pub fn forget_windows(&mut self) {
        self.windows.clear();
        self.current = None;
        self.menu = None;
        self.keyboard = None;
    }

    #[must_use]
    pub fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    /// Finestre aperte, dall'ultima usata.
    #[must_use]
    pub fn windows(&self) -> &[OpenWindow] {
        &self.windows
    }

    pub fn notice(&mut self, text: impl Into<String>) {
        self.open_menu(Menu::Notice(text.into()));
    }

    pub(crate) fn is_running(&self, name: &str) -> bool {
        self.running.iter().any(|(_, running)| running == name)
    }

    /// Una parte ha ricevuto o perso la tastiera. Vero se deve mostrare quale componente la usa.
    pub fn focused(&mut self, part: Part, is_focused: bool) -> bool {
        if is_focused {
            self.keyboard = Some(part);
            return part != Part::Menu || self.is_menu_called;
        }
        if self.keyboard == Some(part) {
            self.keyboard = None;
            if part == Part::Menu {
                // L'utente ha premuto altrove.
                self.menu = None;
            }
        }
        false
    }

    /// Parte da usare con la tastiera. Il dock può mancare.
    #[must_use]
    pub fn called(&self, call: Call) -> Part {
        match call {
            Call::Dock if !self.installed.is_empty() => Part::Dock,
            _ => Part::Bar,
        }
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    /// Spazio che le finestre lasciano libero.
    #[must_use]
    pub fn margins(&self, theme: &ResolvedTheme) -> Margins {
        layers::margins(self, theme)
    }

    /// Componenti e comandi di una parte.
    pub fn face(&mut self, part: Part) -> Face<'_> {
        Face { state: self, part }
    }

    fn open_menu(&mut self, menu: Menu) {
        self.is_menu_called = self.keyboard == Some(Part::Bar) || self.is_menu_called();
        self.menu = Some(menu);
    }

    fn is_menu_called(&self) -> bool {
        self.menu.is_some() && self.is_menu_called
    }

    fn close_menu(&mut self) {
        if self.menu.take().is_some() {
            self.commands.push(Command::ReturnKeyboard);
        }
    }

    fn toggle(&mut self, menu: Menu) {
        if self.menu.as_ref() == Some(&menu) {
            self.close_menu();
        } else {
            self.open_menu(menu);
        }
    }

    /// Avvia un'applicazione, o ne porta davanti le finestre una dopo l'altra.
    fn use_application(&mut self, index: usize) {
        let Some(installed) = self.installed.get(index) else {
            return;
        };
        if !self.is_running(&installed.name) {
            self.commands.push(Command::Launch(installed.name.clone()));
            return;
        }
        let ids: Vec<u32> = self
            .running
            .iter()
            .filter(|(_, name)| *name == installed.name)
            .map(|(id, _)| *id)
            .collect();
        let mut windows = self
            .windows
            .iter()
            .filter(|window| ids.contains(&window.application));
        // Se è già in uso tocca a quella usata meno di recente. Senza finestre sta ancora partendo.
        let next = match windows.next() {
            Some(first) if self.current == Some(first.number) => {
                windows.next_back().or(Some(first))
            }
            first => first,
        };
        if let Some(window) = next {
            self.commands.push(Command::Activate(window.number));
        }
    }

    fn act(&mut self, action: Action) {
        let id = match action {
            Action::Activate(id) => id,
            Action::Dismiss(_) => {
                self.close_menu();
                return;
            }
            _ => return,
        };
        if id == WINDOWS {
            self.toggle(Menu::Windows);
        } else if id == USER {
            self.toggle(Menu::User);
        } else if id == CLOSE {
            self.close_menu();
        } else if id == LOG_OUT {
            self.menu = None;
            self.commands.push(Command::LogOut);
        } else if let Some(index) = position(id, WINDOW, self.windows.len()) {
            self.menu = None;
            let number = self.windows[index].number;
            self.commands.push(Command::Activate(number));
        } else if let Some(index) = position(id, APPLICATION, self.installed.len()) {
            self.use_application(index);
        }
    }
}

/// Posizione di `id` tra gli elementi di un elenco.
fn position(
    id: nova_ui::core::WidgetId,
    list: nova_ui::core::WidgetId,
    count: usize,
) -> Option<usize> {
    (0..count).find(|index| id == list.item(*index as u32))
}

/// Una parte della scrivania, vista dai componenti.
pub struct Face<'a> {
    state: &'a mut State,
    part: Part,
}

impl Application for Face<'_> {
    fn layers(&self, theme: &ResolvedTheme, width: f32, _: f32) -> Vec<Layer> {
        let layer = match self.part {
            Part::Bar => Some(layers::bar(self.state, theme, width)),
            Part::Dock => Some(layers::dock(self.state, theme)),
            Part::Menu => layers::menu(self.state, theme),
        };
        layer.into_iter().collect()
    }

    fn act(&mut self, action: Action) {
        self.state.act(action);
    }

    fn shortcut(&mut self, shortcut: Shortcut) -> bool {
        let leaves = shortcut.code == ESCAPE && self.part != Part::Menu;
        if leaves {
            self.state.commands.push(Command::ReturnKeyboard);
        }
        leaves
    }
}
