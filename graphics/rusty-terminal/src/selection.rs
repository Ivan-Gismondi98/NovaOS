//! Testo selezionato con il puntatore.

use nova_terminal_screen::{Row, Screen, Width};

/// Riga, dalla più vecchia della cronologia, e colonna.
pub(crate) type Place = (usize, usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Cell,
    Word,
    Line,
}

/// Selezione, che può proseguire in entrambe le direzioni.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Selection {
    /// Prima e ultima cella di ciò che è stato premuto.
    start: (Place, Place),
    end: (Place, Place),
    unit: Unit,
    /// Un clic da solo non seleziona nulla.
    is_shown: bool,
}

pub(crate) fn row(screen: &Screen, index: usize) -> Option<&Row> {
    let history = screen.history();
    match index.checked_sub(history.len()) {
        None => history.get(index),
        Some(index) => screen.rows().nth(index),
    }
}

/// Un doppio clic prende anche percorsi e indirizzi.
fn is_word(character: char) -> bool {
    character.is_alphanumeric() || "_-./~:@%+?&=#".contains(character)
}

impl Selection {
    pub(crate) fn new(screen: &Screen, place: Place, clicks: u8) -> Self {
        let unit = match clicks {
            0 | 1 => Unit::Cell,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        let start = around(screen, place, unit);
        Self {
            start,
            end: start,
            unit,
            is_shown: unit != Unit::Cell,
        }
    }

    pub(crate) fn extend(&mut self, screen: &Screen, place: Place) {
        self.end = around(screen, place, self.unit);
        self.is_shown = true;
    }

    /// Prima e ultima cella, comprese.
    fn range(&self) -> Option<(Place, Place)> {
        let first = self.start.0.min(self.end.0);
        self.is_shown.then(|| (first, self.start.1.max(self.end.1)))
    }

    /// Colonne selezionate di una riga, con l'ultima compresa.
    pub(crate) fn columns(&self, row: usize) -> Option<(usize, usize)> {
        let (first, last) = self.range()?;
        if row < first.0 || row > last.0 {
            return None;
        }
        let start = if row == first.0 { first.1 } else { 0 };
        let end = if row == last.0 { last.1 } else { usize::MAX };
        Some((start, end))
    }

    /// Il testo, senza gli spazi vuoti alla fine delle righe. Una riga andata a capo per mancanza di spazio resta unita.
    pub(crate) fn text(&self, screen: &Screen) -> String {
        let Some((first, last)) = self.range() else {
            return String::new();
        };
        let mut text = String::new();
        for index in first.0..=last.0 {
            let (Some(row), Some((start, end))) = (row(screen, index), self.columns(index)) else {
                break;
            };
            let begin = text.len();
            let cells = row.cells().iter().enumerate();
            for (_, cell) in cells.filter(|(column, _)| (start..=end).contains(column)) {
                if cell.width != Width::Rest {
                    text.push(cell.character);
                    text.extend(cell.mark);
                }
            }
            if !row.is_wrapped() {
                let kept = text[begin..].trim_end_matches(' ').len();
                text.truncate(begin + kept);
                if index < last.0 {
                    text.push('\n');
                }
            }
        }
        text
    }
}

/// Prima e ultima cella della cella, parola o riga in un punto.
fn around(screen: &Screen, (index, column): Place, unit: Unit) -> (Place, Place) {
    let cells = row(screen, index).map_or(&[][..], Row::cells);
    let (start, end) = match unit {
        Unit::Cell => {
            let is_rest = cells
                .get(column)
                .is_some_and(|cell| cell.width == Width::Rest);
            let start = column - usize::from(is_rest);
            let is_double = cells
                .get(start)
                .is_some_and(|cell| cell.width == Width::Double);
            (start, start + usize::from(is_double))
        }
        Unit::Word => {
            let has_word = |column: usize| {
                cells
                    .get(column)
                    .is_some_and(|cell| cell.width != Width::Single || is_word(cell.character))
            };
            if has_word(column) {
                let start = (0..column).rev().take_while(|c| has_word(*c)).last();
                let end = (column + 1..).take_while(|c| has_word(*c)).last();
                (start.unwrap_or(column), end.unwrap_or(column))
            } else {
                (column, column)
            }
        }
        Unit::Line => (0, usize::MAX),
    };
    ((index, start), (index, end))
}
