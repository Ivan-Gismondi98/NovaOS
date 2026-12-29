use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::KeyboardLayout;
use nova_display_protocol::Shortcut;
use nova_interaction::{Engine, Interaction, Key, Modifiers, Operation, Preset, Target};
use nova_window_manager::{Bounds, Fill, WindowKey, WindowManager};

use crate::layout::{Layout, State, code, compose, is_accent, ligature};

/// Attesa prima di ripetere un tasto tenuto premuto, e tra una ripetizione e l'altra.
const REPEAT_DELAY: Duration = Duration::from_millis(500);
const REPEAT_INTERVAL: Duration = Duration::from_millis(33);
/// Punti di ogni passo quando si sposta o si ridimensiona una finestra, e con Maiusc.
const STEP: i32 = 16;
const SMALL_STEP: i32 = 1;

struct Repeat {
    code: u16,
    next: Duration,
    /// Se il focus cambia la ripetizione finisce.
    focus: Option<WindowKey>,
}

/// Le frecce cambiano una finestra, invece di arrivare al programma.
struct Mode {
    window: WindowKey,
    is_resizing: bool,
    /// Com'era, per annullare.
    start: Bounds,
    fill: Option<Fill>,
}

pub(crate) struct Keyboard {
    layout: &'static Layout,
    /// Tasti premuti su tutte le tastiere: ognuna può premere lo stesso.
    pressed: Vec<u16>,
    caps_lock: bool,
    num_lock: bool,
    repeat: Option<Repeat>,
    /// Accento di un tasto morto, e finestra in cui aspetta la sua lettera.
    accent: Option<(char, Option<WindowKey>)>,
    mode: Option<Mode>,
    is_restored: bool,
    is_reader_asked: bool,
}

impl Keyboard {
    pub(crate) fn new() -> Self {
        Self {
            layout: KeyboardLayout::default().into(),
            pressed: Vec::new(),
            caps_lock: false,
            num_lock: true,
            repeat: None,
            accent: None,
            mode: None,
            is_restored: false,
            is_reader_asked: false,
        }
    }

    /// Vale dal prossimo tasto: quelli premuti restano tali.
    pub(crate) fn set_layout(&mut self, layout: &'static Layout) {
        self.layout = layout;
    }

    fn holds(&self, codes: &[u16]) -> bool {
        self.pressed.iter().any(|code| codes.contains(code))
    }

    /// AltGr serve a scrivere: non conta come Alt.
    fn modifiers(&self) -> Modifiers {
        Modifiers {
            control: self.holds(&code::CONTROL),
            alt: self.holds(&[code::ALT]),
            shift: self.holds(&code::SHIFT),
            system: self.holds(&code::SYSTEM),
        }
    }

    pub(crate) fn next_repeat(&self) -> Option<Duration> {
        self.repeat.as_ref().map(|repeat| repeat.next)
    }

    /// Vero se una scorciatoia ha appena ristabilito il profilo Standard.
    pub(crate) fn take_restored(&mut self) -> bool {
        core::mem::take(&mut self.is_restored)
    }

    /// Vero se una scorciatoia ha appena acceso o spento il lettore dello schermo.
    pub(crate) fn take_reader_request(&mut self) -> bool {
        core::mem::take(&mut self.is_reader_asked)
    }

    /// Restituisce un'operazione che non riguarda le finestre.
    pub(crate) fn press(
        &mut self,
        engine: &mut Engine,
        windows: &mut WindowManager,
        code: u16,
        time: Duration,
    ) -> Option<Operation> {
        self.pressed.push(code);
        match code {
            code::CAPS_LOCK => self.caps_lock = !self.caps_lock,
            code::NUM_LOCK => self.num_lock = !self.num_lock,
            _ => {}
        }
        if !is_modifier(code) {
            self.repeat = Some(Repeat {
                code,
                next: time + REPEAT_DELAY,
                focus: windows.focused(),
            });
        }
        if self.follow_mode(windows, code) {
            return None;
        }
        if let Some(key) = self.layout.key(code) {
            let shortcut = Interaction::shortcut(self.modifiers(), key);
            if let Some(operation) = self.shortcut(engine, windows, shortcut) {
                self.repeat = None;
                return self.perform(operation, windows, time);
            }
        }
        self.write(windows, code, false, time);
        None
    }

    /// Operazione di una scorciatoia del sistema. Quelle che riguardano il contenuto di una finestra
    /// spettano al programma, che riceve i tasti.
    fn shortcut(
        &mut self,
        engine: &mut Engine,
        windows: &mut WindowManager,
        shortcut: Interaction,
    ) -> Option<Operation> {
        let control_system = Modifiers {
            control: true,
            system: true,
            ..Modifiers::NONE
        };
        if shortcut == Interaction::shortcut(control_system, Key::Enter) {
            // Riservata: chi non vede deve poterla usare anche prima dell'accesso, quando nessuno ha ancora scelto.
            self.is_reader_asked = true;
            return Some(Operation::Nothing);
        }
        if shortcut == Interaction::shortcut(control_system, Key::Space)
            && windows.switch_keyboard()
        {
            // Riservata quando le lettere latine non ci sono, altrimenti è libera.
            self.set_layout(windows.keyboard().into());
            self.accent = None;
            return Some(Operation::Nothing);
        }
        let control_alt = |key| {
            let modifiers = Modifiers {
                control: true,
                alt: true,
                ..Modifiers::NONE
            };
            shortcut == Interaction::shortcut(modifiers, key)
        };
        if control_alt(Key::Escape) {
            // Rimedio a un profilo che non si riesce a usare.
            if let Ok(standard) = Engine::new(Preset::Standard.profile(), engine.assistance()) {
                *engine = standard;
                self.is_restored = true;
            }
            return Some(Operation::Nothing);
        }
        if control_alt(Key::Delete) {
            // Riservata alla schermata protetta: nessun programma deve poterla imitare.
            return Some(Operation::LockScreen);
        }
        let operation = engine.resolve(Target::default(), shortcut)?.operation;
        let is_of_content = matches!(
            operation,
            Operation::Select
                | Operation::Open
                | Operation::Preview
                | Operation::ContextMenu
                | Operation::SelectMany
                | Operation::Scroll
                | Operation::Zoom
                | Operation::Rotate
                | Operation::Back
                | Operation::Forward
                | Operation::MoveToTrash
                | Operation::DeletePermanently
        );
        (!is_of_content).then_some(operation)
    }

    /// Esegue un'operazione sulla finestra in uso, o la restituisce.
    pub(crate) fn perform(
        &mut self,
        operation: Operation,
        windows: &mut WindowManager,
        time: Duration,
    ) -> Option<Operation> {
        // La schermata di accesso riceve i tasti; le operazioni riguardano ciò che è nascosto.
        if windows.is_locked() {
            return None;
        }
        let focused = windows.active();
        match (operation, focused) {
            (Operation::NextWindow, _) => windows.focus_next(),
            (Operation::NextDesktop, _) => windows.next_desktop(),
            (Operation::PreviousDesktop, _) => windows.previous_desktop(),
            (Operation::MaximizeWindow, Some(window)) => windows.toggle_maximized(window),
            (Operation::FullScreen, Some(window)) => windows.toggle_full_screen(window),
            (Operation::MinimizeWindow, Some(window)) => windows.minimize(window),
            (Operation::TileLeft, Some(window)) => windows.toggle_fill(window, Fill::LeftHalf),
            (Operation::TileRight, Some(window)) => windows.toggle_fill(window, Fill::RightHalf),
            (Operation::CloseWindow, Some(window)) => windows.close_requested(window, time),
            (Operation::MoveWindow | Operation::ResizeWindow, Some(window)) => {
                self.mode = windows.window(window).map(|state| Mode {
                    window,
                    is_resizing: operation == Operation::ResizeWindow,
                    start: state.normal_bounds(),
                    fill: state.fill(),
                });
            }
            (
                Operation::Nothing
                | Operation::MaximizeWindow
                | Operation::FullScreen
                | Operation::MinimizeWindow
                | Operation::TileLeft
                | Operation::TileRight
                | Operation::CloseWindow
                | Operation::MoveWindow
                | Operation::ResizeWindow,
                _,
            ) => {}
            (Operation::TopBar, _) if windows.call_desktop(Shortcut::Bar) => {}
            (Operation::Launcher, _) if windows.call_desktop(Shortcut::Launcher) => {}
            (Operation::Search, _) if windows.call_desktop(Shortcut::Search) => {}
            (Operation::ClipboardHistory, _) if windows.call_desktop(Shortcut::Copies) => {}
            (Operation::Dock, _) if windows.call_desktop(Shortcut::Dock) => {}
            (Operation::Settings, _) if windows.call_desktop(Shortcut::Settings) => {}
            (Operation::Screenshot, _) if windows.call_desktop(Shortcut::Screenshot) => {}
            (Operation::Notifications, _) if windows.call_desktop(Shortcut::Notifications) => {}
            (Operation::QuickControls, _) if windows.call_desktop(Shortcut::Controls) => {}
            (Operation::EditMode, _) if windows.call_desktop(Shortcut::Edit) => {}
            (Operation::LockScreen, _) if windows.ask_lock() => {}
            (Operation::WindowOverview, _) if windows.call_desktop(Shortcut::Overview) => {}
            _ => return Some(operation),
        }
        None
    }

    pub(crate) fn release(&mut self, windows: &mut WindowManager, code: u16, time: Duration) {
        // Un'altra tastiera può tenerlo ancora premuto.
        if let Some(index) = self.pressed.iter().position(|pressed| *pressed == code) {
            self.pressed.swap_remove(index);
        }
        if self
            .repeat
            .as_ref()
            .is_some_and(|repeat| repeat.code == code)
        {
            self.repeat = None;
        }
        if !self.pressed.contains(&code) {
            windows.key(code, false, false, convert(self.modifiers()), time);
        }
    }

    pub(crate) fn repeat(&mut self, windows: &mut WindowManager, now: Duration) {
        let Some(repeat) = &mut self.repeat else {
            return;
        };
        if now < repeat.next {
            return;
        }
        if repeat.focus != windows.focused() {
            self.repeat = None;
            return;
        }
        // Dopo un ritardo non si recuperano le ripetizioni mancate.
        repeat.next = now + REPEAT_INTERVAL;
        let code = repeat.code;
        if !self.follow_mode(windows, code) {
            self.write(windows, code, true, now);
        }
    }

    fn write(&mut self, windows: &mut WindowManager, code: u16, is_repeated: bool, time: Duration) {
        let modifiers = self.modifiers();
        windows.key(code, true, is_repeated, convert(modifiers), time);
        if is_modifier(code) {
            return;
        }
        // Un tasto che non scrive nulla lo annulla.
        let accent = self.accent.take();
        if modifiers.control || modifiers.alt || modifiers.system {
            return;
        }
        let state = State {
            shift: modifiers.shift,
            alt_gr: self.holds(&[code::ALT_GR]),
            caps_lock: self.caps_lock,
            num_lock: self.num_lock,
        };
        let Some(character) = self.layout.character(code, state) else {
            return;
        };
        let focus = windows.focused();
        let accent = accent.filter(|(_, window)| *window == focus);
        match accent {
            Some((accent, _)) => {
                for character in compose(accent, character).into_iter().flatten() {
                    windows.text(character);
                }
            }
            None if is_accent(character) => {
                if !is_repeated {
                    self.accent = Some((character, focus));
                }
            }
            None => match ligature(character) {
                Some(letters) => letters.into_iter().for_each(|letter| windows.text(letter)),
                None => windows.text(character),
            },
        }
    }

    pub(crate) fn end_mode(&mut self) {
        self.mode = None;
    }

    /// Vero se il tasto riguarda la finestra che si sta spostando o ridimensionando.
    fn follow_mode(&mut self, windows: &mut WindowManager, code: u16) -> bool {
        let Some(mode) = &self.mode else {
            return false;
        };
        let window = mode.window;
        if windows.focused() != Some(window) {
            self.mode = None;
            return false;
        }
        let step = if self.modifiers().shift {
            SMALL_STEP
        } else {
            STEP
        };
        let (x, y) = match code {
            code::LEFT => (-step, 0),
            code::RIGHT => (step, 0),
            code::UP => (0, -step),
            code::DOWN => (0, step),
            code::ENTER | code::KEYPAD_ENTER => {
                self.mode = None;
                return true;
            }
            code::ESCAPE => {
                windows.put_back(window, mode.start, mode.fill);
                self.mode = None;
                return true;
            }
            // Gli altri tasti non devono finire in un testo che l'utente non sta guardando.
            _ => return true,
        };
        if mode.is_resizing {
            windows.resize_by(window, x, y);
        } else {
            windows.move_by(window, x, y);
        }
        true
    }
}

fn is_modifier(code: u16) -> bool {
    code >= code::CONTROL[0] || code == code::CAPS_LOCK || code == code::NUM_LOCK
}

fn convert(modifiers: Modifiers) -> nova_display_protocol::Modifiers {
    let Modifiers {
        control,
        alt,
        shift,
        system,
    } = modifiers;
    nova_display_protocol::Modifiers {
        shift,
        control,
        alt,
        system,
    }
}
