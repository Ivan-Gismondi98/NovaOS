//! I passi dell'installazione.

use std::mem;
use std::time::Duration;

use nova_boot_slots::Version;
use nova_install_plan::{Mode, Plan, Refusal, Step};
use nova_ui::core::{Action, Layer, WidgetId};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{Application, KeyboardLayout};

use crate::view::{
    AGREE, BACK, BESIDE, CONTINUE, DISK, INSTALL, KEYBOARD, LIST, RESTART, RETRY, SHUT_DOWN, WHOLE,
};

/// Spazio attorno al pannello, per l'ombra.
pub const BORDER: u16 = 24;
/// Quanto spesso si guarda se ci sono novità.
const CHECK: Duration = Duration::from_millis(100);

/// Disco su cui si può installare.
#[derive(Clone, Debug)]
pub struct Drive {
    /// Come lo riconosce [`Computer::install`].
    pub number: usize,
    pub bytes: u64,
    /// Contiene già NOVA OS.
    pub has_nova: bool,
    /// Uso di tutto il disco, e del solo spazio libero.
    pub whole: Result<Plan, Refusal>,
    pub beside: Result<Plan, Refusal>,
}

impl Drive {
    pub(crate) fn plan(&self, mode: Mode) -> &Result<Plan, Refusal> {
        match mode {
            Mode::WholeDisk => &self.whole,
            Mode::FreeSpace => &self.beside,
        }
    }

    pub(crate) fn is_usable(&self) -> bool {
        self.whole.is_ok() || self.beside.is_ok()
    }
}

/// Motivo per cui non si può installare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Nessun disco contiene il sistema da installare, o è alterato. Nessun disco è cambiato.
    Medium,
    /// Il disco non è più quello mostrato all'utente. Non è cambiato.
    Changed,
    /// Il disco scelto non è cambiato.
    Refused,
    /// Il lavoro si è fermato a metà: il disco non si avvia.
    Interrupted,
}

#[derive(Clone, Debug)]
pub enum News {
    /// Dischi trovati. Arriva all'inizio e dopo [`Computer::look`].
    Drives(Vec<Drive>),
    Progress {
        done: u64,
        total: u64,
    },
    Installed(Version),
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Restart,
    ShutDown,
}

/// Ciò che serve all'installazione.
pub trait Computer {
    /// Esamina di nuovo i dischi.
    fn look(&mut self);

    fn take_news(&mut self) -> Option<News>;

    /// Esegue un piano di [`Drive`]. **Solo dopo la conferma dell'utente.**
    fn install(&mut self, number: usize, plan: &Plan);

    fn end(&mut self, end: End);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Screen {
    Welcome,
    Disks,
    Summary,
    Working {
        /// Parte già copiata, da 0 a 1.
        share: f32,
    },
    Installed(Version),
    Failed(Failure),
}

pub struct Setup {
    computer: Box<dyn Computer>,
    pub(crate) screen: Screen,
    /// Assenti finché non sono stati esaminati.
    pub(crate) drives: Option<Vec<Drive>>,
    /// Posizione tra [`Self::drives`].
    pub(crate) chosen: Option<usize>,
    pub(crate) mode: Mode,
    /// L'utente sa che perderà i dati elencati.
    pub(crate) has_agreed: bool,
    pub(crate) scroll: f32,
    focus: (u32, WidgetId),
    /// Assente finché il servizio grafico non la dice.
    pub(crate) keyboard: Option<KeyboardLayout>,
    has_asked_keyboard: bool,
}

impl Setup {
    /// `computer` sta già esaminando i dischi.
    #[must_use]
    pub fn new(computer: Box<dyn Computer>) -> Self {
        Self {
            computer,
            screen: Screen::Welcome,
            drives: None,
            chosen: None,
            mode: Mode::WholeDisk,
            has_agreed: false,
            scroll: 0.0,
            focus: (1, CONTINUE),
            keyboard: None,
            has_asked_keyboard: false,
        }
    }

    pub(crate) fn drive(&self) -> Option<&Drive> {
        self.drives.as_ref()?.get(self.chosen?)
    }

    pub(crate) fn plan(&self) -> Option<&Plan> {
        self.drive()?.plan(self.mode).as_ref().ok()
    }

    pub(crate) fn is_destructive(&self) -> bool {
        self.plan()
            .is_some_and(|plan| plan.steps().iter().any(Step::is_destructive))
    }

    fn show(&mut self, screen: Screen, focus: WidgetId) {
        self.screen = screen;
        self.scroll = 0.0;
        // Una conferma vale solo per il riepilogo in cui è stata data.
        self.has_agreed = false;
        self.focus = (self.focus.0.wrapping_add(1), focus);
    }

    fn choose(&mut self, index: usize) {
        let drives = self.drives.as_deref().unwrap_or_default();
        let Some(drive) = drives.get(index).filter(|drive| drive.is_usable()) else {
            return;
        };
        // Se si può conservare ciò che c'è, è la scelta iniziale.
        self.mode = if drive.beside.is_ok() {
            Mode::FreeSpace
        } else {
            Mode::WholeDisk
        };
        self.chosen = Some(index);
    }

    fn set_mode(&mut self, mode: Mode) {
        if self.drive().is_some_and(|drive| drive.plan(mode).is_ok()) {
            self.mode = mode;
        }
    }

    fn look(&mut self) {
        self.drives = None;
        self.chosen = None;
        self.computer.look();
        self.show(Screen::Disks, BACK);
    }

    fn install(&mut self) {
        if self.is_destructive() && !self.has_agreed {
            return;
        }
        let Some((drive, plan)) = self.drive().zip(self.plan()) else {
            return;
        };
        let (number, plan) = (drive.number, plan.clone());
        self.computer.install(number, &plan);
        self.show(Screen::Working { share: 0.0 }, CONTINUE);
    }

    fn receive(&mut self, news: News) {
        match news {
            News::Drives(drives) => {
                let mut usable = (0..).zip(&drives).filter(|(_, drive)| drive.is_usable());
                // Con un solo disco non c'è nulla da scegliere.
                let only = usable.next().filter(|_| usable.next().is_none());
                let only = only.map(|(index, _)| index);
                self.drives = Some(drives);
                if let Some(index) = only {
                    self.choose(index);
                }
            }
            News::Progress { done, total } => {
                if let Screen::Working { share } = &mut self.screen {
                    *share = (done as f64 / total.max(1) as f64) as f32;
                }
            }
            News::Installed(version) => self.show(Screen::Installed(version), RESTART),
            News::Failed(failure) => self.show(Screen::Failed(failure), RESTART),
        }
    }

    fn activate(&mut self, id: WidgetId) {
        match (self.screen, id) {
            // Un'operazione in corso non si interrompe: il disco resterebbe a metà.
            (Screen::Working { .. }, _) => {}
            (_, RESTART) => self.computer.end(End::Restart),
            (_, SHUT_DOWN) => self.computer.end(End::ShutDown),
            (Screen::Welcome, CONTINUE) => self.show(Screen::Disks, CONTINUE),
            (Screen::Welcome, KEYBOARD) => self.has_asked_keyboard = true,
            (Screen::Disks, CONTINUE) if self.plan().is_some() => {
                self.show(Screen::Summary, BACK);
            }
            (Screen::Disks, BACK) => self.show(Screen::Welcome, CONTINUE),
            (Screen::Disks, WHOLE) => self.set_mode(Mode::WholeDisk),
            (Screen::Disks, BESIDE) => self.set_mode(Mode::FreeSpace),
            (Screen::Disks, id) => {
                let count = self.drives.as_ref().map_or(0, Vec::len);
                let index = (0..count).find(|index| id == DISK.item(*index as u32));
                if let Some(index) = index {
                    self.choose(index);
                }
            }
            (Screen::Summary, AGREE) => self.has_agreed ^= true,
            (Screen::Summary, INSTALL) => self.install(),
            (Screen::Summary, BACK) => self.show(Screen::Disks, CONTINUE),
            (Screen::Failed(failure), RETRY) if failure != Failure::Medium => self.look(),
            _ => {}
        }
    }
}

impl Application for Setup {
    fn layers(&self, theme: &ResolvedTheme, _width: f32, _height: f32) -> Vec<Layer> {
        vec![self.view(theme)]
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(id) => self.activate(id),
            Action::Scroll(LIST, offset) => self.scroll = offset,
            _ => {}
        }
    }

    fn keyboard_changed(&mut self, layout: KeyboardLayout) {
        self.keyboard = Some(layout);
    }

    fn take_keyboard_request(&mut self) -> bool {
        mem::take(&mut self.has_asked_keyboard)
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        Some(self.focus)
    }

    fn pause(&self) -> Option<Duration> {
        let is_waiting = matches!(self.screen, Screen::Working { .. }) || self.drives.is_none();
        let is_over = matches!(self.screen, Screen::Failed(_) | Screen::Installed(_));
        (is_waiting && !is_over).then_some(CHECK)
    }

    fn work(&mut self) -> bool {
        let mut has_changed = false;
        while let Some(news) = self.computer.take_news() {
            self.receive(news);
            has_changed = true;
        }
        has_changed
    }

    /// Non c'è altro da mostrare.
    fn close(&mut self) -> bool {
        false
    }
}
