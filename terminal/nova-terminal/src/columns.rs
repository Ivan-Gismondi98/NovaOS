//! Ciò che un terminale mostra e la colonna a cui è arrivato, che serve per le tabulazioni.

use alloc::vec::Vec;

use crate::settings::{Settings, input, output};

const TAB: usize = 8;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Columns {
    column: usize,
    /// Dove inizia la riga scritta dall'utente.
    start: usize,
}

impl Columns {
    pub(crate) fn start_line(&mut self) {
        self.start = self.column;
    }

    pub(crate) fn move_back(&mut self) {
        self.column = self.column.saturating_sub(1);
    }

    pub(crate) fn write(&mut self, byte: u8, settings: &Settings, shown: &mut Vec<u8>) {
        if !settings.has_output(output::CHANGES) {
            shown.push(byte);
            return;
        }
        match byte {
            b'\n' => {
                if settings.has_output(output::LINE_RETURNS) {
                    self.column = 0;
                }
                if settings.has_output(output::ADDS_RETURN) {
                    self.column = 0;
                    shown.push(b'\r');
                }
                self.start = self.column;
            }
            b'\r' => {
                if settings.has_output(output::NO_RETURN_AT_START) && self.column == 0 {
                    return;
                }
                if settings.has_output(output::RETURN_BECOMES_LINE) {
                    if settings.has_output(output::LINE_RETURNS) {
                        self.column = 0;
                        self.start = 0;
                    }
                    shown.push(b'\n');
                    return;
                }
                self.column = 0;
                self.start = 0;
            }
            b'\t' => {
                let width = TAB - self.column % TAB;
                self.column += width;
                if settings.has_output(output::EXPANDS_TABS) {
                    shown.extend((0..width).map(|_| b' '));
                    return;
                }
            }
            0x08 => self.move_back(),
            _ if byte.is_ascii_control() => {}
            _ => {
                let continues = settings.has_input(input::UTF8) && byte & 0xc0 == 0x80;
                self.column += usize::from(!continues);
            }
        }
        shown.push(byte);
    }

    pub(crate) fn show_control(&mut self, byte: u8, shown: &mut Vec<u8>) {
        shown.extend([b'^', byte ^ 0x40]);
        self.column += 2;
    }

    /// Torna alla posizione prima di una tabulazione. `width` è lo spazio dei caratteri che la precedono, fino a
    /// un'altra tabulazione o all'inizio della riga.
    pub(crate) fn erase_tab(&mut self, width: usize, follows_tab: bool, shown: &mut Vec<u8>) {
        let start = if follows_tab { 0 } else { self.start };
        for _ in 0..TAB - (width + start) % TAB {
            shown.push(0x08);
            self.move_back();
        }
    }
}
