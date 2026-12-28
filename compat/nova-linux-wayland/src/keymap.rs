//! Tasti e caratteri. I programmi Wayland ricavano il testo da sé, da una descrizione della tastiera.
//!
//! NOVA OS consegna già i caratteri, secondo la disposizione scelta dall'utente. Qui la descrizione contiene i tasti di
//! una tastiera americana e, oltre a quelli, un tasto inesistente per ogni altro carattere: un carattere che non coincide
//! con il tasto americano arriva da lì. Così funziona ogni disposizione, anche una che cambia mentre il programma è aperto.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

/// Primo tasto inesistente, oltre quelli di Linux.
const FIRST: u32 = 0x300;
/// Tra i codici dei tasti e quelli della descrizione.
const OFFSET: u32 = 8;

/// Codice HID, codice di Linux e simboli, senza e con Maiusc.
type Printable = (u16, u16, char, char);

const PRINTABLE: [Printable; 48] = [
    (0x04, 30, 'a', 'A'),
    (0x05, 48, 'b', 'B'),
    (0x06, 46, 'c', 'C'),
    (0x07, 32, 'd', 'D'),
    (0x08, 18, 'e', 'E'),
    (0x09, 33, 'f', 'F'),
    (0x0a, 34, 'g', 'G'),
    (0x0b, 35, 'h', 'H'),
    (0x0c, 23, 'i', 'I'),
    (0x0d, 36, 'j', 'J'),
    (0x0e, 37, 'k', 'K'),
    (0x0f, 38, 'l', 'L'),
    (0x10, 50, 'm', 'M'),
    (0x11, 49, 'n', 'N'),
    (0x12, 24, 'o', 'O'),
    (0x13, 25, 'p', 'P'),
    (0x14, 16, 'q', 'Q'),
    (0x15, 19, 'r', 'R'),
    (0x16, 31, 's', 'S'),
    (0x17, 20, 't', 'T'),
    (0x18, 22, 'u', 'U'),
    (0x19, 47, 'v', 'V'),
    (0x1a, 17, 'w', 'W'),
    (0x1b, 45, 'x', 'X'),
    (0x1c, 21, 'y', 'Y'),
    (0x1d, 44, 'z', 'Z'),
    (0x1e, 2, '1', '!'),
    (0x1f, 3, '2', '@'),
    (0x20, 4, '3', '#'),
    (0x21, 5, '4', '$'),
    (0x22, 6, '5', '%'),
    (0x23, 7, '6', '^'),
    (0x24, 8, '7', '&'),
    (0x25, 9, '8', '*'),
    (0x26, 10, '9', '('),
    (0x27, 11, '0', ')'),
    (0x2c, 57, ' ', ' '),
    (0x2d, 12, '-', '_'),
    (0x2e, 13, '=', '+'),
    (0x2f, 26, '[', '{'),
    (0x30, 27, ']', '}'),
    (0x31, 43, '\\', '|'),
    (0x33, 39, ';', ':'),
    (0x34, 40, '\'', '"'),
    (0x35, 41, '`', '~'),
    (0x36, 51, ',', '<'),
    (0x37, 52, '.', '>'),
    (0x38, 53, '/', '?'),
];

/// Tasti che non producono un carattere: codice HID, codice di Linux e nome del simbolo.
const OTHERS: [(u16, u16, &str); 45] = [
    (0x28, 28, "Return"),
    (0x29, 1, "Escape"),
    (0x2a, 14, "BackSpace"),
    (0x2b, 15, "Tab"),
    (0x39, 58, "Caps_Lock"),
    (0x3a, 59, "F1"),
    (0x3b, 60, "F2"),
    (0x3c, 61, "F3"),
    (0x3d, 62, "F4"),
    (0x3e, 63, "F5"),
    (0x3f, 64, "F6"),
    (0x40, 65, "F7"),
    (0x41, 66, "F8"),
    (0x42, 67, "F9"),
    (0x43, 68, "F10"),
    (0x44, 87, "F11"),
    (0x45, 88, "F12"),
    (0x46, 99, "Print"),
    (0x47, 70, "Scroll_Lock"),
    (0x48, 119, "Pause"),
    (0x49, 110, "Insert"),
    (0x4a, 102, "Home"),
    (0x4b, 104, "Prior"),
    (0x4c, 111, "Delete"),
    (0x4d, 107, "End"),
    (0x4e, 109, "Next"),
    (0x4f, 106, "Right"),
    (0x50, 105, "Left"),
    (0x51, 108, "Down"),
    (0x52, 103, "Up"),
    (0x58, 96, "KP_Enter"),
    (0x65, 127, "Menu"),
    (0x7f, 113, "XF86AudioMute"),
    (0x80, 115, "XF86AudioRaiseVolume"),
    (0x81, 114, "XF86AudioLowerVolume"),
    (0xe0, 29, "Control_L"),
    (0xe1, 42, "Shift_L"),
    (0xe2, 56, "Alt_L"),
    (0xe3, 125, "Super_L"),
    (0xe4, 97, "Control_R"),
    (0xe5, 54, "Shift_R"),
    // Il carattere che produce arriva già composto: per il programma è un tasto senza effetto.
    (0xe6, 100, "NoSymbol"),
    (0xe7, 126, "Super_R"),
    // Tasti delle tastiere giapponesi, che le altre non hanno.
    (0x8a, 92, "Henkan"),
    (0x8b, 94, "Muhenkan"),
];

/// Che cosa inviare al programma per un tasto fisico.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    /// Produce un carattere, che arriva a parte. Il codice serve per le scorciatoie.
    Printable(u32),
    Other(u32),
    /// Il programma non lo conosce. Un carattere arriva comunque.
    Unknown,
}

pub(crate) fn key(code: u16) -> Key {
    let printable = PRINTABLE.iter().find(|(hid, ..)| *hid == code);
    let other = || OTHERS.iter().find(|(hid, ..)| *hid == code);
    match printable {
        Some((_, key, ..)) => Key::Printable((*key).into()),
        None => other().map_or(Key::Unknown, |(_, key, _)| Key::Other((*key).into())),
    }
}

/// Caratteri che hanno un tasto proprio, e la descrizione da consegnare al programma.
pub(crate) struct Keymap(Vec<char>);

impl Default for Keymap {
    /// Quelli delle lingue con caratteri latini. Gli altri si aggiungono quando servono.
    fn default() -> Self {
        let ascii = '!'..='~';
        let latin = '\u{a1}'..='\u{17f}';
        Self(
            ascii
                .chain(latin)
                .chain(['€', '“', '”', '‘', '’', '–', '—', '…'])
                .collect(),
        )
    }
}

impl Keymap {
    /// Il tasto di un carattere, e vero se la descrizione è cambiata.
    pub(crate) fn find(&mut self, wanted: char) -> (u32, bool) {
        /// Caratteri diversi scritti in una finestra: molti più di quelli di una tastiera.
        const MAX: usize = 2048;
        let position = self.0.iter().position(|character| *character == wanted);
        let (position, is_new) = match position {
            Some(position) => (position, false),
            None if self.0.len() < MAX => {
                self.0.push(wanted);
                (self.0.len() - 1, true)
            }
            // Prende il posto dell'ultimo.
            None => {
                self.0[MAX - 1] = wanted;
                (MAX - 1, true)
            }
        };
        (FIRST + position as u32, is_new)
    }

    /// La descrizione, nel formato di XKB, con lo zero finale.
    pub(crate) fn text(&self) -> Vec<u8> {
        let mut codes = String::new();
        let mut symbols = String::new();
        let mut add = |key: u32, text: &str| {
            // Scrivere in una stringa non può fallire.
            let _ = writeln!(codes, "<K{key}> = {};", key + OFFSET);
            let _ = writeln!(symbols, "key <K{key}> {{ [ {text} ] }};");
        };
        for (_, key, plain, shifted) in PRINTABLE {
            let (plain, shifted) = (u32::from(plain), u32::from(shifted));
            add(key.into(), &format!("U{plain:04X}, U{shifted:04X}"));
        }
        for (_, key, name) in OTHERS {
            add(key.into(), name);
        }
        for (key, character) in (FIRST..).zip(&self.0) {
            add(key, &format!("U{:04X}", u32::from(*character)));
        }
        let last = FIRST + OFFSET + self.0.len() as u32;
        format!(
            r#"xkb_keymap {{
xkb_keycodes "nova" {{
minimum = {OFFSET};
maximum = {last};
{codes}}};
xkb_types "nova" {{
type "ONE_LEVEL" {{ modifiers = none; map[none] = Level1; level_name[Level1] = "Any"; }};
type "TWO_LEVEL" {{ modifiers = Shift; map[Shift] = Level2; level_name[Level1] = "Base"; level_name[Level2] = "Shift"; }};
type "ALPHABETIC" {{ modifiers = Shift+Lock; map[Shift] = Level2; map[Lock] = Level2; level_name[Level1] = "Base"; level_name[Level2] = "Caps"; }};
}};
xkb_compatibility "nova" {{
interpret Any+AnyOf(all) {{ action = SetMods(modifiers=modMapMods,clearLocks); }};
}};
xkb_symbols "nova" {{
{symbols}modifier_map Shift {{ <K42>, <K54> }};
modifier_map Lock {{ <K58> }};
modifier_map Control {{ <K29>, <K97> }};
modifier_map Mod1 {{ <K56> }};
modifier_map Mod4 {{ <K125>, <K126> }};
}};
}};
{zero}"#,
            zero = '\0'
        )
        .into_bytes()
    }
}

/// Il carattere di un tasto americano.
pub(crate) fn american(code: u16, shift: bool) -> Option<char> {
    let (_, _, plain, shifted) = PRINTABLE.iter().find(|(hid, ..)| *hid == code)?;
    Some(if shift { *shifted } else { *plain })
}
