//! Celle e righe.

use alloc::vec::Vec;

use crate::style::Style;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Width {
    #[default]
    Single,
    /// Il carattere occupa anche la cella successiva.
    Double,
    /// Seconda metà di un carattere: non contiene nulla.
    Rest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub character: char,
    /// Segno sopra o sotto il carattere, come un accento separato. Oltre al primo si ignorano.
    pub mark: Option<char>,
    pub width: Width,
    pub style: Style,
}

impl Default for Cell {
    fn default() -> Self {
        Self::blank(Style::default())
    }
}

impl Cell {
    pub(crate) const fn blank(style: Style) -> Self {
        Self {
            character: ' ',
            mark: None,
            width: Width::Single,
            style,
        }
    }
}

/// Riga dello schermo o della cronologia. Può contenere più o meno celle delle colonne: quelle assenti sono vuote, e
/// quelle oltre il bordo tornano visibili se la finestra si allarga.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    cells: Vec<Cell>,
    /// Il testo prosegue nella riga successiva perché era finito lo spazio.
    pub(crate) is_wrapped: bool,
}

impl Row {
    #[must_use]
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// Vero se va unita alla riga successiva, per esempio copiando il testo.
    #[must_use]
    pub const fn is_wrapped(&self) -> bool {
        self.is_wrapped
    }

    /// Caratteri della riga, senza gli spazi vuoti alla fine.
    pub fn text(&self) -> impl Iterator<Item = char> {
        let is_used = |cell: &Cell| cell.character != ' ' || cell.width != Width::Single;
        let length = match self.is_wrapped {
            true => self.cells.len(),
            false => self
                .cells
                .iter()
                .rposition(is_used)
                .map_or(0, |last| last + 1),
        };
        let cells = self.cells[..length].iter();
        cells
            .filter(|cell| cell.width != Width::Rest)
            .flat_map(|cell| [Some(cell.character), cell.mark])
            .flatten()
    }

    /// Riga vuota, con lo sfondo indicato.
    pub(crate) fn blank(columns: usize, style: Style) -> Self {
        let mut row = Self::default();
        if style != Style::default() {
            row.cells.resize(columns, Cell::blank(style));
        }
        row
    }

    pub(crate) fn get(&self, column: usize) -> Cell {
        self.cells.get(column).copied().unwrap_or_default()
    }

    /// Prima di una modifica: la riga ha esattamente `columns` celle.
    fn prepare(&mut self, columns: usize) -> &mut [Cell] {
        self.cells.resize(columns, Cell::default());
        // Il bordo può aver tagliato un carattere a metà.
        if let Some(last) = self.cells.last_mut()
            && last.width == Width::Double
        {
            *last = Cell::blank(last.style);
        }
        &mut self.cells
    }

    /// Toglie la metà rimasta di un carattere diviso tra `column - 1` e `column`.
    fn split(cells: &mut [Cell], column: usize) {
        if cells
            .get(column)
            .is_some_and(|cell| cell.width == Width::Rest)
        {
            for cell in &mut cells[column - 1..=column] {
                *cell = Cell::blank(cell.style);
            }
        }
    }

    pub(crate) fn put(&mut self, columns: usize, column: usize, cell: Cell) {
        let length = if cell.width == Width::Double { 2 } else { 1 };
        let cells = self.prepare(columns);
        Self::split(cells, column);
        Self::split(cells, column + length);
        cells[column] = cell;
        if length == 2 {
            cells[column + 1] = Cell {
                character: ' ',
                mark: None,
                width: Width::Rest,
                ..cell
            };
        }
    }

    /// Aggiunge un segno al carattere in `column`.
    pub(crate) fn add_mark(&mut self, columns: usize, column: usize, mark: char) {
        let column = match self.get(column).width {
            Width::Rest => column - 1,
            _ => column,
        };
        self.prepare(columns)[column].mark.get_or_insert(mark);
    }

    pub(crate) fn erase(&mut self, columns: usize, start: usize, end: usize, style: Style) {
        let cells = self.prepare(columns);
        Self::split(cells, start);
        Self::split(cells, end);
        cells[start..end].fill(Cell::blank(style));
        if end == columns {
            self.is_wrapped = false;
        }
    }

    /// Sposta a destra le celle da `column` e ne lascia `count` vuote.
    pub(crate) fn insert(&mut self, columns: usize, column: usize, count: usize, style: Style) {
        let cells = self.prepare(columns);
        Self::split(cells, column);
        let count = count.min(columns - column);
        Self::split(cells, columns - count);
        cells[column..].rotate_right(count);
        cells[column..column + count].fill(Cell::blank(style));
        self.is_wrapped = false;
    }

    /// Toglie `count` celle da `column` e sposta a sinistra le successive.
    pub(crate) fn delete(&mut self, columns: usize, column: usize, count: usize, style: Style) {
        let cells = self.prepare(columns);
        let count = count.min(columns - column);
        Self::split(cells, column);
        Self::split(cells, column + count);
        cells[column..].rotate_left(count);
        cells[columns - count..].fill(Cell::blank(style));
        self.is_wrapped = false;
    }

    /// Prima di finire nella cronologia: occupa solo la memoria necessaria.
    pub(crate) fn shrink(&mut self) {
        let blank = Cell::default();
        let length = self.cells.iter().rposition(|cell| *cell != blank);
        self.cells.truncate(length.map_or(0, |last| last + 1));
        self.cells.shrink_to_fit();
    }
}
