//! La finestra.

use std::cell::Cell as Shared;
use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nova_terminal_screen::keys::{self, Action as MouseAction, Button, Key, Modifiers};
use nova_terminal_screen::{Mouse, Screen};
use nova_ui::core::{
    Action, Align, ButtonStyle, Cell, Layer, Length, Node, Rect, Surface, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};
use nova_ui::{Application, ClipboardRequest, GridEvent, Shortcut};

use crate::input;
use crate::paint::{self, Look};
use crate::selection::{Place, Selection, row};

/// Dimensioni iniziali e minime della finestra: 90 colonne per 28 righe, e 40 per 8.
pub const SIZE: (u32, u32) = (736, 520);
pub const MINIMUM: (u32, u32) = (336, 160);

/// Righe conservate dopo che sono uscite dallo schermo.
const HISTORY: usize = 5000;
/// Un programma può chiedere di attendere mentre cambia più cose, ma non di più.
const UPDATE: Duration = Duration::from_millis(100);
/// Righe per ogni scatto della rotella che riceve un programma.
const LINES: usize = 3;
/// Testo mostrato prima di incollarlo.
const PREVIEW: usize = 6;

const WINDOW: WidgetId = WidgetId::new("terminale");
const GRID: WidgetId = WidgetId::new("schermo");
const DIALOG: WidgetId = WidgetId::new("domanda");
const CONFIRM: WidgetId = WidgetId::new("conferma");
const CANCEL: WidgetId = WidgetId::new("annulla");
const CLOSE: WidgetId = WidgetId::new("chiudi");

/// Com'è finito il programma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Con il codice scelto da lui: zero se è andato tutto bene.
    Exited(i32),
    Interrupted,
}

/// Il programma nella finestra.
pub trait Program {
    /// Byte da mostrare arrivati finora.
    fn take_shown(&mut self) -> Vec<u8>;
    /// Tasti, come byte.
    fn type_bytes(&mut self, bytes: &[u8]);
    fn resize(&mut self, rows: usize, columns: usize, pixels: (u16, u16));
    /// Presente quando è finito e ha già consegnato tutto ciò che ha scritto.
    fn ending(&mut self) -> Option<Ending>;
    /// Chiudendo la finestra si interromperebbe un lavoro.
    fn is_busy(&self) -> bool;
    fn hang_up(&mut self);
    /// Oggetti che avvisano di una novità.
    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle>;
}

enum Question {
    /// Ogni riga verrebbe eseguita subito.
    Paste(String),
    Close,
}

pub struct Terminal {
    program: Box<dyn Program>,
    /// Nome dell'applicazione, dal suo manifesto.
    name: String,
    title: String,
    screen: Screen,
    /// Spazio disponibile nella finestra, e quello già comunicato al programma.
    space: Shared<Space>,
    given: Space,
    /// Righe della cronologia visibili sotto al bordo superiore.
    scrolled: usize,
    /// Resto dello scorrimento, più corto di una riga.
    rest: f32,
    selection: Option<Selection>,
    /// Il programma riceve i movimenti del puntatore premuto.
    is_mouse_taken: bool,
    is_active: bool,
    /// Da quando il programma chiede di attendere, e se nel frattempo si è dovuto mostrare lo stesso.
    updating: Option<(Instant, bool)>,
    question: Option<Question>,
    clipboard: Option<ClipboardRequest>,
    ending: Option<Ending>,
    is_finished: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Space {
    rows: usize,
    columns: usize,
    cell: Cell,
}

impl Space {
    fn new(theme: &ResolvedTheme, width: f32, height: f32) -> Self {
        let cell = Cell::new(theme.text_scale.factor());
        let border = 2.0 * base::SPACE_2;
        let (rows, columns) = cell.fit(width - border, height - border);
        Self {
            rows,
            columns,
            cell,
        }
    }
}

impl Terminal {
    /// `name` è il nome dell'applicazione.
    pub fn new(name: impl Into<String>, program: Box<dyn Program>) -> Self {
        let name = name.into();
        let space = Space {
            rows: 24,
            columns: 80,
            cell: Cell::new(1.0),
        };
        Self {
            program,
            title: name.clone(),
            name,
            screen: Screen::new(space.rows, space.columns, HISTORY),
            space: Shared::new(space),
            given: space,
            scrolled: 0,
            rest: 0.0,
            selection: None,
            is_mouse_taken: false,
            is_active: true,
            updating: None,
            question: None,
            clipboard: None,
            ending: None,
            is_finished: false,
        }
    }

    fn update_size(&mut self) -> bool {
        let space = self.space.get();
        if space == self.given {
            return false;
        }
        self.given = space;
        self.screen.resize(space.rows, space.columns);
        self.scrolled = self.scrolled.min(self.screen.history().len());
        self.selection = None;
        let pixels = |count: usize, length: f32| (count as f32 * length) as u16;
        self.program.resize(
            space.rows,
            space.columns,
            (
                pixels(space.columns, space.cell.width),
                pixels(space.rows, space.cell.height),
            ),
        );
        true
    }

    /// Mostra ciò che il programma ha scritto. Vero se è cambiato qualcosa.
    fn read(&mut self) -> bool {
        let shown = self.program.take_shown();
        if shown.is_empty() {
            return false;
        }
        let before = (self.screen.history().len(), self.screen.is_alternate());
        self.screen.write(&shown);
        let replies = self.screen.take_replies();
        if !replies.is_empty() && self.ending.is_none() {
            self.program.type_bytes(&replies);
        }
        let after = (self.screen.history().len(), self.screen.is_alternate());
        if self.scrolled > 0 {
            // Chi legge la cronologia continua a vedere le stesse righe.
            let added = after.0.saturating_sub(before.0);
            self.scrolled = (self.scrolled + added).min(after.0);
        }
        if before.1 != after.1 || before.0 == HISTORY || after.0 < before.0 {
            self.selection = None;
        }
        if after.1 {
            self.scrolled = 0;
        }
        let title = self.screen.title().trim();
        self.title = if title.is_empty() {
            self.name.clone()
        } else {
            // Prima il nome certo: il resto lo sceglie il programma.
            format!("{}: {title}", self.name)
        };
        true
    }

    fn type_bytes(&mut self, bytes: &[u8]) {
        if self.ending.is_none() && !bytes.is_empty() {
            self.scrolled = 0;
            self.selection = None;
            self.program.type_bytes(bytes);
            self.read();
        }
    }

    fn scroll(&mut self, lines: isize) {
        let most = self.screen.history().len();
        self.scrolled = self.scrolled.saturating_add_signed(lines).min(most);
    }

    /// Vero se c'era qualcosa di selezionato.
    fn copy(&mut self) -> bool {
        let text = self
            .selection
            .map_or_else(String::new, |selection| selection.text(&self.screen));
        let has_text = !text.is_empty();
        if has_text {
            self.clipboard = Some(ClipboardRequest::Copy(text));
        }
        has_text
    }

    /// Il tasto destro copia ciò che è selezionato, altrimenti incolla. Vale anche nei programmi che usano il puntatore,
    /// che non lo ricevono.
    fn copy_or_paste(&mut self) {
        if self.copy() {
            self.selection = None;
        } else {
            self.clipboard = Some(ClipboardRequest::Paste);
        }
    }

    fn press(&mut self, shortcut: Shortcut) {
        let modifiers = shortcut.modifiers;
        let only_shift = modifiers.shift && !modifiers.control && !modifiers.alt;
        let only_control = modifiers.control && !modifiers.shift && !modifiers.alt;
        let page = self.given.rows.saturating_sub(1).max(1) as isize;
        match shortcut.code {
            input::COPY if modifiers.control && modifiers.shift => {
                self.copy();
                return;
            }
            // Senza nulla di selezionato Ctrl+C arriva al programma, che di solito si interrompe. Per questo dopo la copia
            // la selezione sparisce: chi lo preme di nuovo vuole interrompere.
            input::COPY if only_control && self.copy() => {
                self.selection = None;
                return;
            }
            input::PASTE if modifiers.control && !modifiers.alt => {
                self.clipboard = Some(ClipboardRequest::Paste);
                return;
            }
            input::INSERT if only_shift => {
                self.clipboard = Some(ClipboardRequest::Paste);
                return;
            }
            input::PAGE_UP if only_shift => return self.scroll(page),
            input::PAGE_DOWN if only_shift => return self.scroll(-page),
            input::HOME if only_shift => return self.scroll(isize::MAX),
            input::END if only_shift => return self.scroll(isize::MIN + 1),
            _ => {}
        }
        if let Some((key, modifiers)) = input::key(shortcut) {
            self.type_bytes(&keys::key(key, modifiers, self.screen.modes()));
        }
    }

    fn paste(&mut self, text: String) {
        let lines = text.trim_end_matches(['\r', '\n']);
        let has_lines = text.contains(['\r', '\n']);
        if text.is_empty() || self.ending.is_some() {
        } else if has_lines && !self.screen.modes().marked_paste && !lines.is_empty() {
            self.question = Some(Question::Paste(text));
        } else {
            self.type_bytes(&keys::paste(&text, self.screen.modes()));
        }
    }

    fn place(&self, (row, column): (usize, usize)) -> Place {
        let first = self.screen.history().len() - self.scrolled;
        (first + row, column)
    }

    /// Falso se il programma non vuole il puntatore.
    fn send_mouse(&mut self, action: MouseAction, at: (usize, usize)) -> bool {
        if self.ending.is_some() {
            return false;
        }
        let bytes = keys::mouse(action, at, Modifiers::default(), self.screen.modes());
        if let Some(bytes) = &bytes {
            self.program.type_bytes(bytes);
        }
        bytes.is_some()
    }

    fn wheel(&mut self, at: (usize, usize), amount: f32) {
        self.rest += amount / self.given.cell.height;
        let lines = self.rest as isize;
        self.rest -= lines as f32;
        if lines == 0 {
            return;
        }
        let is_up = lines < 0;
        let count = lines.unsigned_abs();
        let modes = self.screen.modes();
        if modes.mouse != Mouse::Nothing {
            let button = if is_up {
                Button::WheelUp
            } else {
                Button::WheelDown
            };
            for _ in 0..count.div_ceil(LINES) {
                self.send_mouse(MouseAction::Press(button), at);
            }
        } else if self.screen.is_alternate() {
            if modes.wheel_as_arrows {
                let arrow = if is_up { Key::Up } else { Key::Down };
                let bytes = keys::key(arrow, Modifiers::default(), modes);
                self.type_bytes(&bytes.repeat(count));
            }
        } else {
            self.scroll(-lines);
        }
    }

    fn look<'a>(&'a self, theme: &'a ResolvedTheme) -> Look<'a> {
        Look {
            theme,
            selection: self.selection.as_ref(),
            scrolled: self.scrolled,
            is_active: self.is_active && self.question.is_none(),
            has_cursor: self.ending.is_none(),
        }
    }

    /// Riga del cursore, per il lettore schermo.
    fn line(&self) -> String {
        let index = self.screen.history().len();
        let cursor = self.screen.cursor().map_or(0, |cursor| cursor.row);
        row(&self.screen, index + cursor).map_or_else(String::new, |row| row.text().collect())
    }

    fn end(&mut self) {
        self.program.hang_up();
        self.is_finished = true;
    }
}

impl Application for Terminal {
    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let grid = paint::grid(&self.screen, &self.look(theme));
        let cell = Cell::new(theme.text_scale.factor());
        let grid = Node::grid(GRID, self.name.as_str(), self.line(), Arc::new(grid), cell);
        let grid = Node::column([grid])
            .align(Align::Stretch)
            .padding(base::SPACE_2)
            .width(Length::Fill)
            .height(Length::Fill);
        let mut children = vec![grid];
        // Il programma finito con un errore lascia leggere perché.
        if let Some(ending) = self.ending {
            let text = match ending {
                Ending::Exited(code) => format!("Il programma è finito con il codice {code}."),
                Ending::Interrupted => "Il programma è stato interrotto.".into(),
            };
            let bar = Node::row([
                Node::paragraph(text, TextRole::Body),
                Node::button(CLOSE, "Chiudi", ButtonStyle::Primary),
            ]);
            children.push(
                bar.gap(base::SPACE_3)
                    .padding(base::SPACE_2)
                    .align(Align::Center)
                    .width(Length::Fill),
            );
        } else {
            self.space.set(Space::new(theme, width, height));
        }
        let root = Node::column(children).align(Align::Stretch);
        let area = Rect::new(0.0, 0.0, width, height);
        let mut layers = vec![Layer::new(WINDOW, self.name.as_str(), area, root)];
        if let Some(question) = &self.question {
            let scale = 0.4 + 0.6 * theme.text_scale.factor();
            let width = (400.0 * scale).min(width - 2.0 * base::SPACE_4);
            layers.push(ask(question, width));
        }
        layers
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(CLOSE) => self.end(),
            Action::Activate(CONFIRM) => match self.question.take() {
                Some(Question::Paste(text)) => {
                    self.type_bytes(&keys::paste(&text, self.screen.modes()));
                }
                Some(Question::Close) => self.end(),
                None => {}
            },
            Action::Activate(CANCEL) | Action::Dismiss(DIALOG) => self.question = None,
            _ => {}
        }
    }

    fn grid(&mut self, event: GridEvent) {
        match event {
            GridEvent::Key(shortcut) => self.press(shortcut),
            GridEvent::Text(character) => {
                self.type_bytes(character.encode_utf8(&mut [0; 4]).as_bytes());
            }
            GridEvent::Pasted(text) => self.paste(text),
            // Con le maiuscole si seleziona anche nei programmi che usano il puntatore.
            GridEvent::Pressed {
                at,
                clicks,
                modifiers,
            } => {
                self.is_mouse_taken =
                    !modifiers.shift && self.send_mouse(MouseAction::Press(Button::Left), at);
                self.selection = (!self.is_mouse_taken)
                    .then(|| Selection::new(&self.screen, self.place(at), clicks));
            }
            GridEvent::Dragged(at) if self.is_mouse_taken => {
                self.send_mouse(MouseAction::Move(Some(Button::Left)), at);
            }
            GridEvent::Dragged(at) => {
                let place = self.place(at);
                if let Some(selection) = &mut self.selection {
                    selection.extend(&self.screen, place);
                }
            }
            GridEvent::Released(at) => {
                if mem::take(&mut self.is_mouse_taken) {
                    self.send_mouse(MouseAction::Release(Button::Left), at);
                }
            }
            GridEvent::SecondaryPressed => self.copy_or_paste(),
            GridEvent::Scrolled { at, amount } => self.wheel(at, amount),
            GridEvent::Focused(is_active) => {
                self.is_active = is_active;
                if self.ending.is_none()
                    && let Some(bytes) = keys::focus(is_active, self.screen.modes())
                {
                    self.program.type_bytes(bytes);
                }
            }
        }
    }

    fn grid_font(&self) -> Option<&'static [u8]> {
        Some(crate::FONT)
    }

    fn take_clipboard_request(&mut self) -> Option<ClipboardRequest> {
        self.clipboard.take()
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        Some(match self.ending {
            None => (1, GRID),
            Some(_) => (2, CLOSE),
        })
    }

    fn title(&self) -> Option<&str> {
        Some(&self.title)
    }

    fn pause(&self) -> Option<Duration> {
        if self.is_finished {
            return None;
        }
        if self.space.get() != self.given {
            return Some(Duration::ZERO);
        }
        let (start, is_shown) = self.updating?;
        (!is_shown).then(|| UPDATE.saturating_sub(start.elapsed()))
    }

    fn work(&mut self) -> bool {
        let mut has_changed = self.update_size();
        has_changed |= self.read();
        if self.ending.is_none()
            && let Some(ending) = self.program.ending()
        {
            self.read();
            self.ending = Some(ending);
            if ending == Ending::Exited(0) {
                self.end();
            }
            self.question = None;
            has_changed = true;
        }
        if self.screen.is_updating() && self.ending.is_none() {
            let (start, is_shown) = self.updating.get_or_insert_with(|| (Instant::now(), false));
            *is_shown |= start.elapsed() >= UPDATE;
            return *is_shown;
        }
        // Ciò che era cambiato mentre si attendeva è ancora da mostrare.
        self.updating.take().is_some() || has_changed
    }

    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle> {
        match self.ending {
            None => self.program.handles(),
            Some(_) => Vec::new(),
        }
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }

    fn close(&mut self) -> bool {
        if self.ending.is_none() && self.program.is_busy() {
            self.question = Some(Question::Close);
            return false;
        }
        self.end();
        true
    }
}

fn ask(question: &Question, width: f32) -> Layer {
    let (title, body, confirm, cancel) = match question {
        Question::Paste(text) => {
            let count = text.lines().count();
            let mut preview: Vec<_> = text.lines().take(PREVIEW).collect();
            if count > PREVIEW {
                preview.push("…");
            }
            let lines = preview.into_iter().map(|line| {
                let line: String = line.chars().filter(|c| !c.is_control()).collect();
                Node::text(line, TextRole::Caption)
            });
            let text =
                "Ogni riga può essere eseguita appena incollata, come se avessi premuto Invio.";
            let mut children = vec![Node::paragraph(text, TextRole::Body)];
            children.extend(lines);
            let body = Node::column(children)
                .align(Align::Stretch)
                .gap(base::SPACE_1);
            let title = match count {
                1 => "Incollare ed eseguire la riga?".into(),
                count => format!("Incollare {count} righe?"),
            };
            (title, body, "Incolla", "Annulla")
        }
        Question::Close => {
            let text =
                "Un programma è ancora in esecuzione. Se chiudi la finestra viene interrotto.";
            let body = Node::paragraph(text, TextRole::Body);
            (
                "Chiudere la finestra?".to_owned(),
                body,
                "Chiudi",
                "Continua",
            )
        }
    };
    let buttons = Node::row([
        Node::spacer().height(Length::Content),
        // La prima riceve il focus: Invio non deve eseguire né interrompere nulla.
        Node::button(CANCEL, cancel, ButtonStyle::Primary),
        Node::button(CONFIRM, confirm, ButtonStyle::Secondary),
    ]);
    let root = Node::column([
        Node::paragraph(title.as_str(), TextRole::Heading),
        body,
        buttons.gap(base::SPACE_2).width(Length::Fill),
    ])
    .padding(base::SPACE_4)
    .gap(base::SPACE_3)
    .surface(Surface::Panel);
    Layer::dialog(DIALOG, title, width, root)
}
