//! Testo a larghezza fissa sullo schermo, per quando non c'è altro modo di mostrare un messaggio.

use nova_boot_protocol::ColorMask;

use crate::{BACKGROUND, Colors, LARGE_SCREEN};

/// Quanto ogni punto è coperto, carattere per carattere. Da Noto Sans Mono: si rigenera con il comando
/// `caratteri-avvio` del prototipo grafico, che conosce le stesse dimensioni e lo stesso elenco.
const GLYPHS: &[u8] = include_bytes!("../assets/caratteri.bin");
const WIDTH: u32 = 10;
const HEIGHT: u32 = 20;
const GLYPH: usize = (WIDTH * HEIGHT) as usize;

/// Titolo dei messaggi di avvio.
pub const MESSAGES: &str = "NOVA OS: messaggi di avvio";
/// Titolo mostrato quando il kernel si è fermato.
pub const STOPPED: &str = "NOVA OS si è fermato";

pub const NORMAL: [u8; 3] = [0xc8, 0xd2, 0xe6];
pub const TITLE: [u8; 3] = [0xff, 0xff, 0xff];
pub const PROBLEM: [u8; 3] = [0xff, 0xb4, 0x8c];

/// Griglia di caratteri che occupa lo schermo, con un margine.
#[derive(Clone, Copy, Debug)]
pub struct TextScreen {
    colors: Colors,
    scale: u32,
    margin: u32,
    pub columns: u32,
    pub rows: u32,
}

impl TextScreen {
    /// `colors` indica dove stanno rosso, verde e blu.
    #[must_use]
    pub fn new(width: u32, height: u32, colors: [ColorMask; 3]) -> Self {
        let scale = 1 + u32::from(width.min(height) >= LARGE_SCREEN);
        let margin = WIDTH * scale;
        let room = |length: u32, cell: u32| length.saturating_sub(2 * margin) / (cell * scale);
        Self {
            colors: Colors(colors),
            scale,
            margin,
            columns: room(width, WIDTH),
            rows: room(height, HEIGHT),
        }
    }

    /// Valore dello sfondo nella memoria video.
    #[must_use]
    pub fn background(&self) -> u32 {
        self.colors.encode(BACKGROUND)
    }

    /// Disegna un carattere: `put` riceve posizione e valore di ogni punto. Fuori dalla griglia non fa nulla.
    pub fn draw(
        &self,
        (column, row): (u32, u32),
        character: char,
        color: [u8; 3],
        mut put: impl FnMut(u32, u32, u32),
    ) {
        if column >= self.columns || row >= self.rows {
            return;
        }
        let glyph = glyph(character);
        let left = self.margin + column * WIDTH * self.scale;
        let top = self.margin + row * HEIGHT * self.scale;
        for y in 0..HEIGHT * self.scale {
            for x in 0..WIDTH * self.scale {
                let index = y / self.scale * WIDTH + x / self.scale;
                let cover = u32::from(glyph[index as usize]);
                let mixed = core::array::from_fn(|channel| {
                    let [front, back] = [color, BACKGROUND].map(|color| u32::from(color[channel]));
                    ((front * cover + back * (255 - cover) + 127) / 255) as u8
                });
                put(left + x, top + y, self.colors.encode(mixed));
            }
        }
    }
}

/// Un carattere sconosciuto diventa un punto interrogativo.
fn glyph(character: char) -> &'static [u8] {
    let index = match character {
        ' '..='~' => character as usize - ' ' as usize,
        '\u{a0}'..='ÿ' => character as usize - 0xa0 + 95,
        '’' | '‘' => '\'' as usize - ' ' as usize,
        _ => '?' as usize - ' ' as usize,
    };
    &GLYPHS[index * GLYPH..][..GLYPH]
}

/// Divide un testo in righe che stanno in `columns` caratteri, senza spezzare le parole quando è possibile.
pub fn wrap(text: &str, columns: u32) -> impl Iterator<Item = &str> {
    text.lines()
        .flat_map(move |line| Wrapped(Some(line), columns.max(1) as usize))
}

struct Wrapped<'a>(Option<&'a str>, usize);

impl<'a> Iterator for Wrapped<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let line = self.0.take()?;
        let Some((end, _)) = line.char_indices().nth(self.1) else {
            return Some(line);
        };
        // Lo spazio può essere anche subito dopo l'ultima colonna. Quelli iniziali sono un rientro.
        let start = line.len() - line.trim_start().len();
        let fits = |place: &usize| *place > start && *place <= end;
        let space = line.match_indices(' ').map(|(place, _)| place);
        let (row, rest) = match space.take_while(|place| *place <= end).filter(fits).last() {
            Some(space) => (&line[..space], &line[space + 1..]),
            None => line.split_at(end),
        };
        self.0 = Some(rest).filter(|rest| !rest.is_empty());
        Some(row)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;
    use crate::tests::screen;

    fn grid(width: u32, height: u32) -> TextScreen {
        let screen = screen(width, height);
        TextScreen::new(width, height, [screen.red, screen.green, screen.blue])
    }

    #[test]
    fn every_character_has_a_glyph() {
        assert_eq!(GLYPHS.len(), 191 * GLYPH);
        assert!(glyph(' ').iter().all(|cover| *cover == 0));
        assert!(glyph('è').iter().any(|cover| *cover > 200));
        assert_eq!(glyph('中'), glyph('?'));
        assert_eq!(glyph('ÿ').len(), GLYPH);
    }

    #[test]
    fn the_grid_stays_inside_the_screen() {
        for (width, height) in [(3840, 2160), (1366, 768), (640, 480), (25, 45), (5, 5)] {
            let grid = grid(width, height);
            let mut points = 0;
            for row in 0..=grid.rows {
                for column in 0..=grid.columns {
                    grid.draw((column, row), '@', NORMAL, |x, y, _| {
                        assert!(x < width && y < height);
                        points += 1;
                    });
                }
            }
            let cell = grid.scale * grid.scale * WIDTH * HEIGHT;
            assert_eq!(points, grid.columns * grid.rows * cell);
        }
        assert_eq!(grid(5, 5).columns, 0);
        assert_eq!(grid(3840, 2160).scale, 2);
    }

    #[test]
    fn lines_break_between_words() {
        let rows = |text, columns| wrap(text, columns).collect::<Vec<_>>();
        assert_eq!(rows("uno due tre", 7), ["uno due", "tre"]);
        assert_eq!(rows("uno due tre", 6), ["uno", "due", "tre"]);
        assert_eq!(rows("a\n\nperché così", 6), ["a", "", "perché", "così"]);
        assert_eq!(rows("lunghissima", 4), ["lung", "hiss", "ima"]);
        assert_eq!(rows("  0123456789", 6), ["  0123", "456789"]);
        assert_eq!(rows("ab", 0), ["a", "b"]);
    }
}
