//! Schermo di un terminale: celle, colori e cursore, dai byte che i programmi scrivono.
//!
//! Riconosce le sequenze di `xterm` che i programmi usano davvero. Non disegna nulla: la finestra legge le righe
//! cambiate. I byte non sono affidabili: ogni sequenza è ammessa, e la memoria ha un limite. Un programma non può
//! leggere il titolo della finestra né gli appunti, perché la risposta arriverebbe come se l'avesse scritta l'utente.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod keys;
mod parser;
mod row;
mod style;
#[cfg(test)]
mod tests;

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem;

use unicode_width::UnicodeWidthChar;

use parser::{Actions, Parser, Sequence};
pub use row::{Cell, Row, Width};
pub use style::{Attributes, Color, Style};

/// Righe e colonne ammesse. Con meno non funzionerebbe nemmeno un carattere largo.
const MIN_COLUMNS: usize = 2;
const MAX_COLUMNS: usize = 1000;
const MAX_ROWS: usize = 1000;
/// Risposte non ancora ritirate: un programma non può farle crescere senza limite.
const MAX_REPLIES: usize = 4096;
const TAB: usize = 8;

/// Forma del cursore scelta dal programma.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Block,
    Underline,
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub row: usize,
    pub column: usize,
    pub shape: Shape,
    pub blinks: bool,
}

/// Quali azioni del mouse vuole ricevere il programma.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mouse {
    #[default]
    Nothing,
    Buttons,
    /// Anche i movimenti con un pulsante premuto.
    Drags,
    /// Tutti i movimenti.
    Movements,
}

/// Come il programma vuole ricevere tasti e azioni.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "sono modalità indipendenti")]
pub struct Modes {
    /// Frecce, Inizio e Fine in un'altra forma.
    pub application_arrows: bool,
    /// Un testo incollato va distinto da quello scritto.
    pub marked_paste: bool,
    pub mouse: Mouse,
    /// Posizione del mouse senza limiti, nella forma `SGR`.
    pub wide_mouse: bool,
    /// Il programma vuole sapere se la finestra è attiva.
    pub focus: bool,
    /// Sulla schermata alternativa la rotella vale come le frecce.
    pub wheel_as_arrows: bool,
}

/// Caratteri che sostituiscono le lettere minuscole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Set {
    #[default]
    Ordinary,
    /// Linee e simboli del VT100.
    Drawing,
}

/// Ciò che `ESC 7` conserva.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    row: usize,
    column: usize,
    style: Style,
    /// L'ultima colonna è già occupata: il prossimo carattere va a capo.
    is_full: bool,
    sets: [Set; 2],
    set: usize,
    /// Le posizioni si contano dal margine superiore, e il cursore non ne esce.
    is_inside_margins: bool,
}

/// Una delle due schermate.
#[derive(Debug)]
struct Page {
    rows: VecDeque<Row>,
    place: Place,
    saved: Place,
}

impl Page {
    fn new(rows: usize) -> Self {
        Self {
            rows: vec![Row::default(); rows].into(),
            place: Place::default(),
            saved: Place::default(),
        }
    }
}

/// Schermo con la sua cronologia.
#[derive(Debug)]
pub struct Screen {
    parser: Parser,
    contents: Contents,
}

#[derive(Debug)]
#[expect(clippy::struct_excessive_bools, reason = "sono modalità indipendenti")]
struct Contents {
    rows: usize,
    columns: usize,
    /// Quella in uso, poi l'altra.
    page: Page,
    other: Page,
    is_alternate: bool,
    history: VecDeque<Row>,
    max_history: usize,
    /// Prima riga che scorre e quella dopo l'ultima.
    margins: (usize, usize),
    tabs: Vec<bool>,
    modes: Modes,
    is_cursor_visible: bool,
    shape: Shape,
    blinks: bool,
    wraps: bool,
    inserts: bool,
    /// Una nuova riga riparte anche dalla prima colonna.
    returns: bool,
    is_reversed: bool,
    /// Il programma sta cambiando più cose insieme.
    is_updating: bool,
    title: String,
    has_rung: bool,
    replies: Vec<u8>,
    changed: Vec<bool>,
    /// Ultimo carattere con una propria cella, per ripeterlo.
    last: Option<char>,
}

impl Screen {
    /// Conserva al massimo `max_history` righe già uscite dallo schermo.
    #[must_use]
    pub fn new(rows: usize, columns: usize, max_history: usize) -> Self {
        let rows = rows.clamp(1, MAX_ROWS);
        let columns = columns.clamp(MIN_COLUMNS, MAX_COLUMNS);
        Self {
            parser: Parser::default(),
            contents: Contents::new(rows, columns, max_history),
        }
    }

    /// Byte scritti dal programma.
    pub fn write(&mut self, bytes: &[u8]) {
        self.parser.advance(bytes, &mut self.contents);
    }

    /// Righe e colonne.
    #[must_use]
    pub const fn size(&self) -> (usize, usize) {
        (self.contents.rows, self.contents.columns)
    }

    pub fn resize(&mut self, rows: usize, columns: usize) {
        let rows = rows.clamp(1, MAX_ROWS);
        let columns = columns.clamp(MIN_COLUMNS, MAX_COLUMNS);
        self.contents.resize(rows, columns);
    }

    /// Righe visibili, dall'alto.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = &Row> + DoubleEndedIterator {
        self.contents.page.rows.iter()
    }

    /// Righe uscite dallo schermo, dalla più vecchia. La schermata alternativa non ne ha.
    #[must_use]
    pub const fn history(&self) -> &VecDeque<Row> {
        &self.contents.history
    }

    /// `None` se il programma lo ha nascosto.
    #[must_use]
    pub fn cursor(&self) -> Option<Cursor> {
        let contents = &self.contents;
        contents.is_cursor_visible.then_some(Cursor {
            row: contents.page.place.row,
            column: contents.page.place.column,
            shape: contents.shape,
            blinks: contents.blinks,
        })
    }

    /// Indici delle righe visibili cambiate dall'ultima volta.
    pub fn take_changed(&mut self) -> Vec<usize> {
        let changed = self.contents.changed.iter_mut().enumerate();
        changed
            .filter_map(|(row, is_changed)| mem::take(is_changed).then_some(row))
            .collect()
    }

    /// Byte da consegnare al programma come se fossero scritti: rispondono alle sue domande.
    pub fn take_replies(&mut self) -> Vec<u8> {
        mem::take(&mut self.contents.replies)
    }

    /// Il programma ha chiesto attenzione.
    pub fn take_bell(&mut self) -> bool {
        mem::take(&mut self.contents.has_rung)
    }

    /// Titolo scelto dal programma, senza caratteri di controllo. Non è affidabile: va mostrato come tale.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.contents.title
    }

    #[must_use]
    pub const fn modes(&self) -> Modes {
        self.contents.modes
    }

    /// È in uso la schermata dei programmi a tutto schermo.
    #[must_use]
    pub const fn is_alternate(&self) -> bool {
        self.contents.is_alternate
    }

    /// Testo e sfondo normali sono scambiati in tutto lo schermo.
    #[must_use]
    pub const fn is_reversed(&self) -> bool {
        self.contents.is_reversed
    }

    /// Conviene attendere prima di disegnare, ma non più di un decimo di secondo.
    #[must_use]
    pub const fn is_updating(&self) -> bool {
        self.contents.is_updating
    }
}

impl Contents {
    fn new(rows: usize, columns: usize, max_history: usize) -> Self {
        Self {
            rows,
            columns,
            page: Page::new(rows),
            other: Page::new(rows),
            is_alternate: false,
            history: VecDeque::new(),
            max_history,
            margins: (0, rows),
            tabs: (0..columns).map(|column| column % TAB == 0).collect(),
            modes: Modes {
                wheel_as_arrows: true,
                ..Modes::default()
            },
            is_cursor_visible: true,
            shape: Shape::default(),
            blinks: false,
            wraps: true,
            inserts: false,
            returns: false,
            is_reversed: false,
            is_updating: false,
            title: String::new(),
            has_rung: false,
            replies: Vec::new(),
            changed: vec![true; rows],
            last: None,
        }
    }

    fn resize(&mut self, rows: usize, columns: usize) {
        if (rows, columns) == (self.rows, self.columns) {
            return;
        }
        let (main, alternate) = match self.is_alternate {
            true => (&mut self.other, &mut self.page),
            false => (&mut self.page, &mut self.other),
        };
        // Il cursore resta visibile: le righe in alto passano nella cronologia, e ne tornano.
        while main.rows.len() > rows && main.place.row >= rows {
            if let Some(row) = main.rows.pop_front() {
                remember(&mut self.history, self.max_history, row);
            }
            main.place.row -= 1;
            main.saved.row = main.saved.row.saturating_sub(1);
        }
        main.rows.truncate(rows);
        while main.rows.len() < rows
            && let Some(row) = self.history.pop_back()
        {
            main.rows.push_front(row);
            main.place.row += 1;
            main.saved.row += 1;
        }
        while alternate.rows.len() > rows && alternate.place.row >= rows {
            alternate.rows.pop_front();
            alternate.place.row -= 1;
        }
        for page in [main, alternate] {
            page.rows.resize(rows, Row::default());
            for place in [&mut page.place, &mut page.saved] {
                place.row = place.row.min(rows - 1);
                if place.column >= columns || columns > self.columns {
                    place.is_full = false;
                }
                place.column = place.column.min(columns - 1);
            }
        }
        self.tabs.truncate(columns);
        let known = self.tabs.len();
        self.tabs
            .extend((known..columns).map(|column| column % TAB == 0));
        (self.rows, self.columns) = (rows, columns);
        self.margins = (0, rows);
        self.changed = vec![true; rows];
    }

    /// Riga del cursore, che sta per cambiare.
    fn row(&mut self) -> &mut Row {
        self.row_at(self.page.place.row)
    }

    fn row_at(&mut self, row: usize) -> &mut Row {
        self.changed[row] = true;
        &mut self.page.rows[row]
    }

    fn move_to(&mut self, row: usize, column: usize) {
        let place = &mut self.page.place;
        let (first, end) = match place.is_inside_margins {
            true => self.margins,
            false => (0, self.rows),
        };
        place.row = first.saturating_add(row).min(end - 1);
        place.column = column.min(self.columns - 1);
        place.is_full = false;
    }

    fn move_column(&mut self, column: usize) {
        self.page.place.column = column.min(self.columns - 1);
        self.page.place.is_full = false;
    }

    /// Si ferma al margine, se parte da dentro.
    fn move_up(&mut self, count: usize) {
        let place = &mut self.page.place;
        let first = match place.row >= self.margins.0 {
            true => self.margins.0,
            false => 0,
        };
        place.row = place.row.saturating_sub(count).max(first);
        place.is_full = false;
    }

    fn move_down(&mut self, count: usize) {
        let place = &mut self.page.place;
        let end = match place.row < self.margins.1 {
            true => self.margins.1,
            false => self.rows,
        };
        place.row = place.row.saturating_add(count).min(end - 1);
        place.is_full = false;
    }

    /// Fa salire le righe tra `first` e il margine inferiore.
    fn scroll_up(&mut self, first: usize, count: usize) {
        let end = self.margins.1;
        let count = count.min(end - first);
        let style = self.page.place.style.blank();
        for _ in 0..count {
            let blank = Row::blank(self.columns, style);
            let row = self.page.rows.remove(first);
            self.page.rows.insert(end - 1, blank);
            if let Some(row) = row
                && first == 0
                && !self.is_alternate
            {
                remember(&mut self.history, self.max_history, row);
            }
        }
        self.changed[first..end].fill(true);
    }

    fn scroll_down(&mut self, first: usize, count: usize) {
        let end = self.margins.1;
        let style = self.page.place.style.blank();
        for _ in 0..count.min(end - first) {
            self.page.rows.remove(end - 1);
            let blank = Row::blank(self.columns, style);
            self.page.rows.insert(first, blank);
        }
        self.changed[first..end].fill(true);
    }

    /// Il cursore scende, e lo schermo scorre se era sull'ultima riga.
    fn feed(&mut self) {
        let row = self.page.place.row;
        if row + 1 == self.margins.1 {
            self.scroll_up(self.margins.0, 1);
        } else if row + 1 < self.rows {
            self.page.place.row += 1;
        }
    }

    fn feed_back(&mut self) {
        let row = self.page.place.row;
        if row == self.margins.0 {
            self.scroll_down(row, 1);
        } else {
            self.page.place.row = row.saturating_sub(1);
        }
    }

    /// Prossima colonna dove si ferma il tabulatore, o l'ultima.
    fn next_tab(&self, column: usize) -> usize {
        let mut next = column + 1..self.columns;
        next.find(|column| self.tabs[*column])
            .unwrap_or(self.columns - 1)
    }

    fn previous_tab(&self, column: usize) -> usize {
        let mut previous = (0..column).rev();
        previous.find(|column| self.tabs[*column]).unwrap_or(0)
    }

    fn put(&mut self, character: char) {
        let width = character.width().unwrap_or(0);
        let place = self.page.place;
        if width == 0 {
            let column = match place.is_full {
                true => place.column,
                false => place.column.saturating_sub(1),
            };
            let columns = self.columns;
            self.row().add_mark(columns, column, character);
            return;
        }
        let is_double = width > 1;
        if place.is_full || is_double && place.column + 1 == self.columns {
            if !self.wraps {
                if is_double {
                    return;
                }
            } else {
                let columns = self.columns;
                let row = self.row();
                if !place.is_full {
                    row.erase(columns, place.column, columns, place.style.blank());
                }
                row.is_wrapped = true;
                self.page.place.is_full = false;
                self.feed();
                self.page.place.column = 0;
            }
        }
        let place = self.page.place;
        let (columns, inserts) = (self.columns, self.inserts);
        let cell = Cell {
            character,
            mark: None,
            width: if is_double {
                Width::Double
            } else {
                Width::Single
            },
            style: place.style,
        };
        let row = self.row();
        if inserts {
            row.insert(columns, place.column, width, Style::default());
        }
        row.put(columns, place.column, cell);
        let next = place.column + if is_double { 2 } else { 1 };
        let place = &mut self.page.place;
        place.is_full = next == columns;
        place.column = next.min(columns - 1);
    }

    fn erase_line(&mut self, part: usize) {
        let place = self.page.place;
        let columns = self.columns;
        let (start, end) = match part {
            // Il cursore è idealmente dopo l'ultimo carattere, che resta: `grep` cancella così ogni riga colorata.
            0 if place.is_full => return,
            0 => (place.column, columns),
            1 => (0, place.column + 1),
            2 => (0, columns),
            _ => return,
        };
        self.row().erase(columns, start, end, place.style.blank());
    }

    fn erase_rows(&mut self, first: usize, end: usize) {
        let style = self.page.place.style.blank();
        for row in first..end {
            *self.row_at(row) = Row::blank(self.columns, style);
        }
    }

    fn erase_screen(&mut self, part: usize) {
        let row = self.page.place.row;
        match part {
            0 => {
                self.erase_line(0);
                self.erase_rows(row + 1, self.rows);
            }
            1 => {
                self.erase_rows(0, row);
                self.erase_line(1);
            }
            2 => self.erase_rows(0, self.rows),
            3 => self.history.clear(),
            _ => {}
        }
    }

    fn reply(&mut self, reply: &str) {
        if self.replies.len() + reply.len() <= MAX_REPLIES {
            self.replies.extend_from_slice(reply.as_bytes());
        }
    }

    fn save(&mut self) {
        self.page.saved = self.page.place;
    }

    fn restore(&mut self) {
        self.page.place = self.page.saved;
    }

    /// Passa all'altra schermata, se non è già in uso.
    fn use_alternate(&mut self, is_alternate: bool) {
        if self.is_alternate == is_alternate {
            return;
        }
        self.is_alternate = is_alternate;
        let place = self.page.place;
        mem::swap(&mut self.page, &mut self.other);
        // Il cursore è uno solo.
        self.page.place = place;
        self.changed.fill(true);
    }

    fn set_mode(&mut self, mode: usize, is_on: bool) {
        match mode {
            4 => self.inserts = is_on,
            20 => self.returns = is_on,
            _ => {}
        }
    }

    fn set_private_mode(&mut self, mode: usize, is_on: bool) {
        let mouse = |kind| if is_on { kind } else { Mouse::Nothing };
        match mode {
            1 => self.modes.application_arrows = is_on,
            5 => {
                self.is_reversed = is_on;
                self.changed.fill(true);
            }
            6 => {
                self.page.place.is_inside_margins = is_on;
                self.move_to(0, 0);
            }
            7 => self.wraps = is_on,
            12 => self.blinks = is_on,
            25 => self.is_cursor_visible = is_on,
            47 => self.use_alternate(is_on),
            1000 => self.modes.mouse = mouse(Mouse::Buttons),
            1002 => self.modes.mouse = mouse(Mouse::Drags),
            1003 => self.modes.mouse = mouse(Mouse::Movements),
            1004 => self.modes.focus = is_on,
            1006 => self.modes.wide_mouse = is_on,
            1007 => self.modes.wheel_as_arrows = is_on,
            1047 => {
                if !is_on && self.is_alternate {
                    self.erase_rows(0, self.rows);
                }
                self.use_alternate(is_on);
            }
            1048 if is_on => self.save(),
            1048 => self.restore(),
            1049 if is_on && !self.is_alternate => {
                self.save();
                self.use_alternate(true);
                self.erase_rows(0, self.rows);
            }
            1049 if !is_on && self.is_alternate => {
                self.use_alternate(false);
                self.restore();
            }
            2004 => self.modes.marked_paste = is_on,
            2026 => self.is_updating = is_on,
            _ => {}
        }
    }

    /// Stato di una modalità, `None` se non esiste.
    fn private_mode(&self, mode: usize) -> Option<bool> {
        let modes = &self.modes;
        Some(match mode {
            1 => modes.application_arrows,
            5 => self.is_reversed,
            6 => self.page.place.is_inside_margins,
            7 => self.wraps,
            12 => self.blinks,
            25 => self.is_cursor_visible,
            47 | 1047 | 1049 => self.is_alternate,
            1000 => modes.mouse == Mouse::Buttons,
            1002 => modes.mouse == Mouse::Drags,
            1003 => modes.mouse == Mouse::Movements,
            1004 => modes.focus,
            1006 => modes.wide_mouse,
            1007 => modes.wheel_as_arrows,
            2004 => modes.marked_paste,
            2026 => self.is_updating,
            _ => return None,
        })
    }

    fn set_margins(&mut self, sequence: &Sequence) {
        let first = sequence.amount(0) - 1;
        let end = match sequence.value(1) {
            0 => self.rows,
            end => end.min(self.rows),
        };
        if first + 1 < end {
            self.margins = (first, end);
            self.move_to(0, 0);
        }
    }

    fn answer_state(&mut self, sequence: &Sequence) {
        let place = self.page.place;
        let first = match place.is_inside_margins {
            true => self.margins.0,
            false => 0,
        };
        let row = place.row.saturating_sub(first) + 1;
        let column = place.column + 1;
        match (sequence.mark, sequence.value(0)) {
            (None, 5) => self.reply("\x1b[0n"),
            (None, 6) => self.reply(&alloc::format!("\x1b[{row};{column}R")),
            (Some(b'?'), 6) => self.reply(&alloc::format!("\x1b[?{row};{column}R")),
            _ => {}
        }
    }

    fn soft_reset(&mut self) {
        self.margins = (0, self.rows);
        self.is_cursor_visible = true;
        self.inserts = false;
        self.wraps = true;
        self.modes.application_arrows = false;
        let place = &mut self.page.place;
        place.is_inside_margins = false;
        place.style = Style::default();
        place.sets = Default::default();
        place.set = 0;
        self.page.saved = Place::default();
    }
}

/// Aggiunge una riga alla cronologia, e toglie la più vecchia se è piena.
fn remember(history: &mut VecDeque<Row>, limit: usize, mut row: Row) {
    if limit == 0 {
        return;
    }
    if history.len() == limit {
        history.pop_front();
    }
    row.shrink();
    history.push_back(row);
}

/// Il simbolo al posto di un carattere, nell'insieme per disegnare linee.
fn drawing(character: char) -> char {
    const SYMBOLS: [char; 32] = [
        ' ', '◆', '▒', '␉', '␌', '␍', '␊', '°', '±', '␤', '␋', '┘', '┐', '┌', '└', '┼', '⎺', '⎻',
        '─', '⎼', '⎽', '├', '┤', '┴', '┬', '│', '≤', '≥', 'π', '≠', '£', '·',
    ];
    match character {
        '_'..='~' => SYMBOLS[character as usize - '_' as usize],
        _ => character,
    }
}

impl Actions for Contents {
    fn print(&mut self, character: char) {
        let place = &self.page.place;
        let character = match place.sets[place.set] {
            Set::Ordinary => character,
            Set::Drawing => drawing(character),
        };
        // I segni che si sovrappongono al precedente non contano.
        if character.width() > Some(0) {
            self.last = Some(character);
        }
        self.put(character);
    }

    fn control(&mut self, byte: u8) {
        let column = self.page.place.column;
        match byte {
            0x07 => self.has_rung = true,
            0x08 => self.move_column(column.saturating_sub(1)),
            b'\t' => self.page.place.column = self.next_tab(column),
            b'\n' | 0x0b | 0x0c => {
                self.feed();
                if self.returns {
                    self.move_column(0);
                }
            }
            b'\r' => self.move_column(0),
            0x0e => self.page.place.set = 1,
            0x0f => self.page.place.set = 0,
            _ => {}
        }
    }

    fn escape(&mut self, intermediates: &[u8], end: u8) {
        let set = match end {
            b'0' => Set::Drawing,
            _ => Set::Ordinary,
        };
        match (intermediates, end) {
            (b"", b'7') => self.save(),
            (b"", b'8') => self.restore(),
            (b"", b'D') => self.feed(),
            (b"", b'E') => {
                self.feed();
                self.move_column(0);
            }
            (b"", b'H') => self.tabs[self.page.place.column] = true,
            (b"", b'M') => self.feed_back(),
            (b"", b'Z') => self.reply(IDENTITY),
            (b"", b'c') => *self = Self::new(self.rows, self.columns, self.max_history),
            (b"(", _) => self.page.place.sets[0] = set,
            (b")", _) => self.page.place.sets[1] = set,
            // Schermo pieno, per regolare un monitor.
            (b"#", b'8') => {
                self.page.place.style = Style::default();
                self.page.place.is_inside_margins = false;
                self.margins = (0, self.rows);
                self.move_to(0, 0);
                let cell = Cell {
                    character: 'E',
                    ..Cell::default()
                };
                let columns = self.columns;
                self.erase_rows(0, self.rows);
                for row in 0..self.rows {
                    for column in 0..columns {
                        self.row_at(row).put(columns, column, cell);
                    }
                }
            }
            _ => {}
        }
    }

    fn sequence(&mut self, sequence: &Sequence, end: u8) {
        let place = self.page.place;
        let count = sequence.amount(0);
        let columns = self.columns;
        let blank = place.style.blank();
        let is_inside = (self.margins.0..self.margins.1).contains(&place.row);
        match (sequence.mark, sequence.intermediates(), end) {
            (None, b"", b'@') => self.row().insert(columns, place.column, count, blank),
            (None, b"", b'A') => self.move_up(count),
            (None, b"", b'B' | b'e') => self.move_down(count),
            (None, b"", b'C' | b'a') => self.move_column(place.column + count),
            (None, b"", b'D') => self.move_column(place.column.saturating_sub(count)),
            (None, b"", b'E') => {
                self.move_down(count);
                self.move_column(0);
            }
            (None, b"", b'F') => {
                self.move_up(count);
                self.move_column(0);
            }
            (None, b"", b'G' | b'`') => self.move_column(count - 1),
            (None, b"", b'H' | b'f') => self.move_to(count - 1, sequence.amount(1) - 1),
            (None, b"", b'I') => {
                for _ in 0..count.min(columns) {
                    self.page.place.column = self.next_tab(self.page.place.column);
                }
            }
            (None | Some(b'?'), b"", b'J') => self.erase_screen(sequence.value(0)),
            (None | Some(b'?'), b"", b'K') => self.erase_line(sequence.value(0)),
            (None, b"", b'L') if is_inside => {
                self.scroll_down(place.row, count);
                self.move_column(0);
            }
            (None, b"", b'M') if is_inside => {
                self.delete_rows(place.row, count);
                self.move_column(0);
            }
            (None, b"", b'P') => self.row().delete(columns, place.column, count, blank),
            (None, b"", b'S') => self.scroll_up(self.margins.0, count),
            (None, b"", b'T') => self.scroll_down(self.margins.0, count),
            (None, b"", b'X') => {
                let end = (place.column + count).min(columns);
                self.row().erase(columns, place.column, end, blank);
            }
            (None, b"", b'Z') => {
                for _ in 0..count.min(columns) {
                    self.move_column(self.previous_tab(self.page.place.column));
                }
            }
            (None, b"", b'b') => {
                if let Some(character) = self.last {
                    // Oltre lo schermo intero conta solo la colonna a cui si arriva.
                    let full = columns * (self.rows + 1);
                    let count = match count > full {
                        true => full + count % columns,
                        false => count,
                    };
                    for _ in 0..count {
                        self.put(character);
                    }
                }
            }
            (None, b"", b'c') if sequence.value(0) == 0 => self.reply(IDENTITY),
            (Some(b'>'), b"", b'c') if sequence.value(0) == 0 => self.reply("\x1b[>0;0;0c"),
            (None, b"", b'd') => self.move_to(count - 1, place.column),
            (None, b"", b'g') => match sequence.value(0) {
                0 => self.tabs[place.column] = false,
                3 => self.tabs.fill(false),
                _ => {}
            },
            (None, b"", b'h' | b'l') => {
                for group in sequence.groups() {
                    self.set_mode(group[0].into(), end == b'h');
                }
            }
            (Some(b'?'), b"", b'h' | b'l') => {
                for group in sequence.groups() {
                    self.set_private_mode(group[0].into(), end == b'h');
                }
            }
            (None, b"", b'm') => self.page.place.style.change(sequence.groups()),
            (None | Some(b'?'), b"", b'n') => self.answer_state(sequence),
            (None, b"", b'r') => self.set_margins(sequence),
            (None, b"", b's') => self.save(),
            (None, b"", b'u') => self.restore(),
            (None, b"", b't') if sequence.value(0) == 18 => {
                self.reply(&alloc::format!("\x1b[8;{};{columns}t", self.rows));
            }
            (None, b" ", b'q') => self.set_shape(sequence.value(0)),
            (None, b"!", b'p') => self.soft_reset(),
            (Some(b'?'), b"$", b'p') => {
                let mode = sequence.value(0);
                let state = match self.private_mode(mode) {
                    Some(true) => 1,
                    Some(false) => 2,
                    None => 0,
                };
                self.reply(&alloc::format!("\x1b[?{mode};{state}$y"));
            }
            _ => {}
        }
    }

    fn command(&mut self, text: &[u8]) {
        let mut parts = text.splitn(2, |byte| *byte == b';');
        let (Some(b"0" | b"2"), Some(title)) = (parts.next(), parts.next()) else {
            return;
        };
        let title = String::from_utf8_lossy(title);
        self.title = title.chars().filter(|c| !c.is_control()).collect();
    }
}

/// Un VT220 con i colori.
const IDENTITY: &str = "\x1b[?62;22c";

impl Contents {
    /// Come lo scorrimento, ma le righe tolte non vanno nella cronologia.
    fn delete_rows(&mut self, first: usize, count: usize) {
        let end = self.margins.1;
        let style = self.page.place.style.blank();
        for _ in 0..count.min(end - first) {
            self.page.rows.remove(first);
            let blank = Row::blank(self.columns, style);
            self.page.rows.insert(end - 1, blank);
        }
        self.changed[first..end].fill(true);
    }

    fn set_shape(&mut self, number: usize) {
        self.shape = match number {
            0..=2 => Shape::Block,
            3 | 4 => Shape::Underline,
            5 | 6 => Shape::Bar,
            _ => return,
        };
        self.blinks = number % 2 == 1;
    }
}
