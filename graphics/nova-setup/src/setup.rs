//! I passi dell'installazione.

use std::mem;
use std::time::Duration;

use nova_boot_slots::Version;
use nova_install_plan::{Mode, Plan, Refusal, Step};
use nova_ui::core::{Action, Layer, WidgetId};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{Application, KeyboardLayout};
use zeroize::Zeroizing;

use crate::repair::{Documents, Existing, Fix, Trouble};
use crate::save::{Place, Save, Saved};
use crate::secrets::{Choice, Secrets};
use crate::unlock::Unlock;
use crate::view::{
    AGREE, BACK, BESIDE, CONTINUE, DISK, ENCRYPT, INSTALL, KEYBOARD, LIST, REPAIR, RESTART, RETRY,
    SHUT_DOWN, WHOLE,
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
    /// Presente se si può riparare.
    pub existing: Option<Existing>,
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
    /// Esito di [`Computer::check_documents`].
    Checked(Result<Documents, Trouble>),
    /// Esito di [`Computer::fix`], con il disco com'è adesso.
    Fixed(Result<Fix, Trouble>, Box<Drive>),
    /// Esito di [`Computer::unlock_documents`], con il disco com'è adesso.
    Unlocked(Result<(), Trouble>, Box<Drive>),
    /// Esito di [`Computer::find_places`].
    Places(Vec<Place>),
    /// Byte copiati da [`Computer::save_documents`] dopo l'ultimo avviso.
    Copied(u64),
    /// Esito di [`Computer::save_documents`]. Le destinazioni vanno cercate di nuovo.
    Saved(Result<Saved, Trouble>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Restart,
    ShutDown,
}

/// Ciò che serve all'installazione e alla riparazione.
pub trait Computer {
    /// Esamina di nuovo i dischi.
    fn look(&mut self);

    fn take_news(&mut self) -> Option<News>;

    /// Crea una chiave di recupero. `None` se il computer non fornisce numeri casuali.
    fn recovery_key(&mut self) -> Option<Zeroizing<String>>;

    /// Esegue un piano di [`Drive`]. **Solo dopo la conferma dell'utente.** Con `secrets` i dati vengono cifrati.
    fn install(&mut self, number: usize, plan: &Plan, secrets: Option<Secrets>);

    /// Prova ad aprire i documenti cifrati, senza modificare il disco. `secret` è la frase o la chiave di recupero.
    fn unlock_documents(&mut self, number: usize, secret: Zeroizing<String>);

    /// Legge tutto ciò che descrive i documenti, senza modificare il disco.
    fn check_documents(&mut self, number: usize);

    /// Esegue una sola riparazione. **Solo dopo la conferma dell'utente.**
    fn fix(&mut self, number: usize, fix: Fix);

    /// Cerca i dischi USB su cui si può copiare, senza modificarli.
    fn find_places(&mut self);

    /// Copia i documenti del disco `number` nella destinazione `place`, contata come in [`News::Places`]. Il primo disco
    /// viene soltanto letto.
    fn save_documents(&mut self, number: usize, place: usize);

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
    /// Scelta del disco da riparare.
    Broken,
    Health,
    /// Richiesta della frase dei documenti cifrati.
    Unlock,
    Unlocking,
    Checking,
    Checked,
    Confirm(Fix),
    Fixing(Fix, f32),
    /// Scelta del disco USB su cui copiare i documenti.
    Places,
    Saving,
    Saved,
    /// Scelta della frase dei dati cifrati.
    Phrase,
    /// La chiave di recupero, da copiare.
    Recovery,
    /// Riscrittura della chiave.
    Copy,
}

pub struct Setup {
    pub(crate) computer: Box<dyn Computer>,
    pub(crate) screen: Screen,
    /// Assenti finché non sono stati esaminati.
    pub(crate) drives: Option<Vec<Drive>>,
    /// Posizione tra [`Self::drives`].
    pub(crate) chosen: Option<usize>,
    pub(crate) mode: Mode,
    /// L'utente sa che perderà i dati elencati.
    pub(crate) has_agreed: bool,
    pub(crate) scroll: f32,
    /// Esito dell'ultimo controllo dei documenti di [`Self::chosen`]. Assente se intanto il disco è cambiato.
    pub(crate) documents: Option<Documents>,
    /// Esito dell'ultima operazione.
    pub(crate) message: Option<&'static str>,
    pub(crate) save: Save,
    pub(crate) choice: Choice,
    pub(crate) unlock: Unlock,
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
            documents: None,
            message: None,
            save: Save::default(),
            choice: Choice::default(),
            unlock: Unlock::default(),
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

    pub(crate) fn show(&mut self, screen: Screen, focus: WidgetId) {
        self.screen = screen;
        self.scroll = 0.0;
        // Una conferma vale solo per il riepilogo in cui è stata data.
        self.has_agreed = false;
        self.focus_on(focus);
    }

    pub(crate) fn focus_on(&mut self, id: WidgetId) {
        self.focus = (self.focus.0.wrapping_add(1), id);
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

    /// Con un solo disco adatto non c'è nulla da scegliere.
    fn choose_only(&mut self) {
        self.chosen = None;
        let drives = self.drives.as_deref().unwrap_or_default();
        let mut usable = (0..).zip(drives).filter(|(_, drive)| drive.is_usable());
        if let (Some((index, _)), None) = (usable.next(), usable.next()) {
            self.choose(index);
        }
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
        if self.choice.is_wanted {
            self.begin_encryption();
        } else {
            self.start(None);
        }
    }

    /// L'utente ha confermato tutto.
    pub(crate) fn start(&mut self, secrets: Option<Secrets>) {
        let Some((drive, plan)) = self.drive().zip(self.plan()) else {
            return;
        };
        let (number, plan) = (drive.number, plan.clone());
        self.computer.install(number, &plan, secrets);
        self.show(Screen::Working { share: 0.0 }, CONTINUE);
    }

    fn receive(&mut self, news: News) {
        match news {
            News::Drives(drives) => {
                self.drives = Some(drives);
                if self.screen == Screen::Broken {
                    // Come per l'elenco di `Disks`: finora si poteva solo tornare indietro.
                    self.begin_repair();
                } else {
                    self.choose_only();
                    if self.screen == Screen::Disks && self.plan().is_some() {
                        // Chi ha aperto l'elenco prima dell'esame aveva a disposizione solo «Indietro».
                        self.show(Screen::Disks, CONTINUE);
                    }
                }
            }
            News::Progress { done, total } => {
                if let Screen::Working { share } | Screen::Fixing(_, share) = &mut self.screen {
                    *share = (done as f64 / total.max(1) as f64) as f32;
                }
            }
            News::Installed(version) => self.show(Screen::Installed(version), RESTART),
            News::Failed(failure) => self.show(Screen::Failed(failure), RESTART),
            News::Checked(result) => self.end_check(result),
            News::Fixed(result, drive) => self.end_fix(result, *drive),
            News::Unlocked(result, drive) => self.end_unlock(result, *drive),
            News::Places(places) => self.end_search(places),
            News::Copied(bytes) => self.save.add(bytes),
            News::Saved(result) => self.end_save(result),
        }
    }

    /// Posizione del disco che corrisponde a una riga dell'elenco.
    pub(crate) fn find_disk(&self, id: WidgetId) -> Option<usize> {
        let count = self.drives.as_ref().map_or(0, Vec::len);
        (0..count).find(|index| id == DISK.item(*index as u32))
    }

    fn activate(&mut self, id: WidgetId) {
        match (self.screen, id) {
            // Un'operazione in corso non si interrompe: il disco resterebbe a metà.
            (Screen::Working { .. } | Screen::Fixing(..) | Screen::Saving, _) => {}
            (_, RESTART) => self.computer.end(End::Restart),
            (_, SHUT_DOWN) => self.computer.end(End::ShutDown),
            (Screen::Welcome, CONTINUE) => {
                self.choose_only();
                self.show(Screen::Disks, CONTINUE);
            }
            (Screen::Welcome, REPAIR) => self.begin_repair(),
            (Screen::Welcome | Screen::Phrase | Screen::Unlock, KEYBOARD) => {
                self.has_asked_keyboard = true
            }
            (Screen::Disks, CONTINUE) if self.plan().is_some() => {
                self.show(Screen::Summary, BACK);
            }
            (Screen::Disks, BACK) => self.show(Screen::Welcome, CONTINUE),
            (Screen::Disks, WHOLE) => self.set_mode(Mode::WholeDisk),
            (Screen::Disks, BESIDE) => self.set_mode(Mode::FreeSpace),
            (Screen::Disks, id) => {
                if let Some(index) = self.find_disk(id) {
                    self.choose(index);
                }
            }
            (Screen::Summary, ENCRYPT) => self.choice.is_wanted ^= true,
            (Screen::Phrase | Screen::Recovery | Screen::Copy, id) => self.activate_choice(id),
            (Screen::Summary, AGREE) => self.has_agreed ^= true,
            (Screen::Summary, INSTALL) => self.install(),
            (Screen::Summary, BACK) => self.show(Screen::Disks, CONTINUE),
            (Screen::Failed(failure), RETRY) if failure != Failure::Medium => self.look(),
            (Screen::Places | Screen::Saved, id) => self.activate_save(id),
            (_, id) => self.activate_repair(id),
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
            Action::Edit(id, command) => self.edit(id, command),
            Action::Submit(id) => self.submit(id),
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
        let is_waiting = matches!(
            self.screen,
            Screen::Working { .. }
                | Screen::Checking
                | Screen::Unlocking
                | Screen::Fixing(..)
                | Screen::Saving
        ) || self.drives.is_none()
            || self.screen == Screen::Places && self.save.is_searching();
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
