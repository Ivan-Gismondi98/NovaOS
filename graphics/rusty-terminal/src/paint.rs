//! Dallo schermo alla griglia mostrata.

use nova_terminal_screen::{Attributes, Row, Screen, Shape, Width};
use nova_ui::core::{Grid, GridCursor, GridCursorShape, GridRun};
use nova_ui::theme::ResolvedTheme;

use crate::colors::{opaque, resolve};
use crate::selection::{Selection, row};

/// Il carattere del terminale contiene questi, tutti larghi una cella. Gli altri vengono da un altro carattere, forse
/// con una larghezza diversa: ognuno va in un tratto a parte, perché non sposti i successivi.
fn is_regular(character: char) -> bool {
    matches!(character, ' '..='~' | '\u{a0}'..='\u{24f}' | '\u{391}'..='\u{3a1}' | '\u{3a3}'..='\u{3ff}'
        | '\u{400}'..='\u{45f}' | '\u{2010}'..='\u{2027}' | '\u{2500}'..='\u{259f}')
}

pub(crate) struct Look<'a> {
    pub(crate) theme: &'a ResolvedTheme,
    pub(crate) selection: Option<&'a Selection>,
    /// Righe della cronologia visibili.
    pub(crate) scrolled: usize,
    /// I tasti arrivano al programma.
    pub(crate) is_active: bool,
    pub(crate) has_cursor: bool,
}

pub(crate) fn grid(screen: &Screen, look: &Look<'_>) -> Grid {
    let (rows, columns) = screen.size();
    let first = screen.history().len().saturating_sub(look.scrolled);
    let cursor = screen
        .cursor()
        .filter(|cursor| look.has_cursor && cursor.row + look.scrolled < rows);
    let mut shown = None;
    let mut lines = Vec::with_capacity(rows);
    for line in 0..rows {
        let index = first + line;
        let here = cursor.filter(|cursor| cursor.row + look.scrolled == line);
        let block = here
            .filter(|cursor| look.is_active && cursor.shape == Shape::Block)
            .map(|cursor| cursor.column);
        let cells = row(screen, index);
        lines.push(runs(cells, index, columns, block, screen, look));
        if let Some(cursor) = here {
            let cell = cells.and_then(|row| row.cells().get(cursor.column));
            let is_double = cell.is_some_and(|cell| cell.width == Width::Double);
            shown = Some(GridCursor {
                row: line as u16,
                column: cursor.column as u16,
                cells: 1 + u16::from(is_double),
                shape: match cursor.shape {
                    _ if !look.is_active => GridCursorShape::Outline,
                    Shape::Block => GridCursorShape::Block,
                    Shape::Underline => GridCursorShape::Underline,
                    Shape::Bar => GridCursorShape::Bar,
                },
                color: look.theme.theme.colors.text,
            });
        }
    }
    Grid {
        rows: lines,
        cursor: shown,
    }
}

fn runs(
    row: Option<&Row>,
    index: usize,
    columns: usize,
    block: Option<usize>,
    screen: &Screen,
    look: &Look<'_>,
) -> Vec<GridRun> {
    let colors = &look.theme.theme.colors;
    let selected = look
        .selection
        .and_then(|selection| selection.columns(index));
    let mut runs: Vec<GridRun> = Vec::new();
    let mut can_join = false;
    let cells = row.map_or(&[][..], Row::cells);
    // Anche dove non c'è testo si vedono la selezione e i colori scambiati.
    let length = if selected.is_some() || screen.is_reversed() {
        columns
    } else {
        cells.len().min(columns)
    };
    for column in 0..length {
        let cell = cells.get(column).copied().unwrap_or_default();
        if cell.width == Width::Rest {
            continue;
        }
        let style = cell.style;
        let mut look = resolve(style, screen.is_reversed(), look.theme);
        if selected.is_some_and(|(start, end)| (start..=end).contains(&column)) {
            look.background = Some(colors.selection);
            look.text = colors.text;
        }
        if block == Some(column) {
            look.text = opaque(colors.surface);
        }
        let is_hidden = style.attributes.has(Attributes::HIDDEN);
        let character = if is_hidden { ' ' } else { cell.character };
        let is_double = cell.width == Width::Double;
        let is_regular = is_regular(character) && !is_double;
        let run = GridRun {
            column: column as u16,
            cells: 1 + u16::from(is_double),
            text: String::new(),
            is_wide: is_double,
            color: look.text,
            background: look.background,
            is_bold: style.attributes.has(Attributes::BOLD),
            is_underlined: style.attributes.has(Attributes::UNDERLINE),
            is_struck: style.attributes.has(Attributes::STRIKE),
        };
        let is_same = |last: &GridRun| {
            (last.color, last.background) == (run.color, run.background)
                && (last.is_bold, last.is_underlined, last.is_struck)
                    == (run.is_bold, run.is_underlined, run.is_struck)
        };
        if !(can_join && is_regular && runs.last().is_some_and(is_same)) {
            runs.push(run);
        } else if let Some(last) = runs.last_mut() {
            last.cells += 1;
        }
        if let Some(last) = runs.last_mut() {
            last.text.push(character);
            last.text.extend(cell.mark.filter(|_| !is_hidden));
        }
        can_join = is_regular;
    }
    runs
}
