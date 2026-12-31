use alloc::string::String;
use alloc::vec::Vec;

use nova_theme::Color;

/// Griglia di caratteri a larghezza fissa, come quella di un terminale. Ogni riga contiene tratti con lo stesso
/// aspetto.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    pub rows: Vec<Vec<GridRun>>,
    pub cursor: Option<GridCursor>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GridRun {
    pub column: u16,
    /// Celle occupate.
    pub cells: u16,
    /// Un carattere per cella. Un segno che si unisce al precedente non ne occupa una. Un carattere largo va in un
    /// tratto tutto suo.
    pub text: String,
    /// Il tratto è un carattere largo due celle.
    pub is_wide: bool,
    pub color: Color,
    /// Assente se si vede quello della finestra.
    pub background: Option<Color>,
    pub is_bold: bool,
    pub is_underlined: bool,
    pub is_struck: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridCursor {
    pub row: u16,
    pub column: u16,
    pub cells: u16,
    pub shape: GridCursorShape,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridCursorShape {
    /// Dietro al carattere, che deve avere un colore leggibile.
    Block,
    /// Solo il contorno: i tasti vanno altrove.
    Outline,
    Underline,
    Bar,
}

/// Dimensioni di una cella, in punti.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub width: f32,
    pub height: f32,
}

impl Cell {
    /// Con larghezza intera, quindi con le lettere tutte uguali. L'altezza è quella del carattere: i tratti delle
    /// cornici si toccano.
    #[must_use]
    pub fn new(text_scale: f32) -> Self {
        let width = whole(8.0 * text_scale + 0.5).max(4.0);
        Self {
            width,
            height: whole(width * 2.27 + 0.5),
        }
    }

    /// Dimensione del carattere, largo sei decimi della sua altezza.
    #[must_use]
    pub fn font_size(self) -> f32 {
        self.width / 0.6
    }

    /// Righe e colonne intere in una zona.
    #[must_use]
    pub fn fit(self, width: f32, height: f32) -> (usize, usize) {
        let count = |length: f32, cell: f32| ((length / cell) as usize).max(1);
        (count(height, self.height), count(width, self.width))
    }
}

pub(crate) fn whole(length: f32) -> f32 {
    length as u32 as f32
}

#[cfg(test)]
mod tests {
    use super::Cell;

    #[test]
    fn cells_are_whole_and_never_missing() {
        let cell = Cell::new(1.0);
        assert_eq!((cell.width, cell.height), (8.0, 18.0));
        assert_eq!(cell.fit(100.0, 40.0), (2, 12));
        // Una finestra minuscola ha comunque una cella.
        assert_eq!(cell.fit(3.0, -5.0), (1, 1));
        let large = Cell::new(2.0);
        assert_eq!((large.width, large.height), (16.0, 36.0));
    }
}
