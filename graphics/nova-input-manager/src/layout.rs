//! Disposizioni di tastiera: dal codice fisico di un tasto al carattere.

use nova_display_protocol::KeyboardLayout;
use nova_interaction::Key;

pub(crate) mod code {
    pub(crate) const ENTER: u16 = 0x28;
    pub(crate) const ESCAPE: u16 = 0x29;
    pub(crate) const CAPS_LOCK: u16 = 0x39;
    pub(crate) const RIGHT: u16 = 0x4f;
    pub(crate) const LEFT: u16 = 0x50;
    pub(crate) const DOWN: u16 = 0x51;
    pub(crate) const UP: u16 = 0x52;
    pub(crate) const NUM_LOCK: u16 = 0x53;
    pub(crate) const KEYPAD_ENTER: u16 = 0x58;
    /// Ctrl, Maiusc, Alt e Sistema a sinistra, poi gli stessi a destra.
    pub(crate) const CONTROL: [u16; 2] = [0xe0, 0xe4];
    pub(crate) const SHIFT: [u16; 2] = [0xe1, 0xe5];
    pub(crate) const ALT: u16 = 0xe2;
    pub(crate) const ALT_GR: u16 = 0xe6;
    pub(crate) const SYSTEM: [u16; 2] = [0xe3, 0xe7];
}

const LETTERS: u16 = 0x04;
const DIGITS: u16 = 0x1e;
const SPACE: u16 = 0x2c;
/// Dal tasto dopo lo zero fino a quello accanto al Maiusc destro.
const SYMBOLS: u16 = 0x2d;
/// Tasto tra Maiusc e Z, assente nelle tastiere americane.
const EXTRA: u16 = 0x64;
const KEYPAD: u16 = 0x54;
const KEYPAD_ONE: u16 = 0x59;

/// Carattere semplice, con Maiusc, con AltGr e con entrambi. Lo spazio indica che non c'è.
type Levels = [char; 4];

/// Disposizione di tastiera.
#[derive(Debug)]
pub struct Layout {
    /// Dal tasto 1 al tasto 0.
    digits: [Levels; 10],
    /// Dal codice 0x2d al codice 0x38.
    symbols: [Levels; 12],
    extra: Levels,
    /// Lettere con un carattere su AltGr.
    third: &'static [(char, char)],
}

const fn two(plain: char, shifted: char) -> Levels {
    [plain, shifted, ' ', ' ']
}

const NONE: Levels = [' '; 4];

impl From<KeyboardLayout> for &'static Layout {
    fn from(layout: KeyboardLayout) -> Self {
        match layout {
            KeyboardLayout::Italian => &Layout::ITALIAN,
            KeyboardLayout::American => &Layout::AMERICAN,
        }
    }
}

impl Layout {
    pub const ITALIAN: Self = Self {
        digits: [
            two('1', '!'),
            two('2', '"'),
            two('3', '£'),
            two('4', '$'),
            ['5', '%', '€', ' '],
            two('6', '&'),
            two('7', '/'),
            two('8', '('),
            two('9', ')'),
            two('0', '='),
        ],
        symbols: [
            // Accento grave e tilde non hanno un tasto: si trovano dove li mette Linux.
            ['\'', '?', '`', ' '],
            ['ì', '^', '~', ' '],
            ['è', 'é', '[', '{'],
            ['+', '*', ']', '}'],
            two('ù', '§'),
            two('ù', '§'),
            ['ò', 'ç', '@', ' '],
            ['à', '°', '#', ' '],
            two('\\', '|'),
            two(',', ';'),
            two('.', ':'),
            two('-', '_'),
        ],
        extra: two('<', '>'),
        third: &[('e', '€')],
    };

    pub const AMERICAN: Self = Self {
        digits: [
            two('1', '!'),
            two('2', '@'),
            two('3', '#'),
            two('4', '$'),
            two('5', '%'),
            two('6', '^'),
            two('7', '&'),
            two('8', '*'),
            two('9', '('),
            two('0', ')'),
        ],
        symbols: [
            two('-', '_'),
            two('=', '+'),
            two('[', '{'),
            two(']', '}'),
            two('\\', '|'),
            two('\\', '|'),
            two(';', ':'),
            two('\'', '"'),
            two('`', '~'),
            two(',', '<'),
            two('.', '>'),
            two('/', '?'),
        ],
        extra: NONE,
        third: &[],
    };

    fn levels(&self, code: u16) -> Levels {
        let at = |first: u16, list: &[Levels]| {
            let index = usize::from(code.checked_sub(first)?);
            list.get(index).copied()
        };
        if let Some(letter) = letter(code) {
            let third = self.third.iter().find(|(plain, _)| *plain == letter);
            let third = third.map_or(' ', |(_, third)| *third);
            return [letter, letter.to_ascii_uppercase(), third, ' '];
        }
        if code == EXTRA {
            return self.extra;
        }
        at(DIGITS, &self.digits)
            .or_else(|| at(SYMBOLS, &self.symbols))
            .unwrap_or(NONE)
    }

    /// Carattere prodotto da un tasto, se ne produce uno.
    pub(crate) fn character(&self, code: u16, state: State) -> Option<char> {
        if code == SPACE {
            return Some(' ');
        }
        if let Some(character) = keypad(code, state.num_lock) {
            return Some(character);
        }
        let level = usize::from(state.shift) + 2 * usize::from(state.alt_gr);
        let character = self.levels(code)[level];
        if character == ' ' {
            return None;
        }
        if !state.caps_lock {
            return Some(character);
        }
        // Con le lettere Maiusc e Bloc Maiusc si annullano; con le accentate, che sotto a Maiusc hanno un
        // altro segno, Bloc Maiusc è l'unico modo per scriverle maiuscole.
        if character.is_ascii_uppercase() {
            return Some(character.to_ascii_lowercase());
        }
        let mut upper = character.to_uppercase();
        match (upper.next(), upper.next()) {
            (Some(upper), None) => Some(upper),
            _ => Some(character),
        }
    }

    /// Tasto di una scorciatoia, che non dipende da Maiusc.
    pub(crate) fn key(&self, code: u16) -> Option<Key> {
        let function = |first: u16, number: u16| Key::Function((code - first + number) as u8);
        Some(match code {
            code::ENTER | code::KEYPAD_ENTER => Key::Enter,
            code::ESCAPE => Key::Escape,
            0x2a => Key::Backspace,
            0x2b => Key::Tab,
            SPACE => Key::Space,
            0x46 => Key::Print,
            0x4c => Key::Delete,
            code::RIGHT => Key::Right,
            code::LEFT => Key::Left,
            code::DOWN => Key::Down,
            code::UP => Key::Up,
            0x3a..=0x45 => function(0x3a, 1),
            0x68..=0x73 => function(0x68, 13),
            _ => {
                let [plain, ..] = self.levels(code);
                return plain.is_alphanumeric().then_some(Key::Character(plain));
            }
        })
    }
}

/// Tasti che cambiano il carattere prodotto dagli altri.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct State {
    pub(crate) shift: bool,
    pub(crate) alt_gr: bool,
    pub(crate) caps_lock: bool,
    pub(crate) num_lock: bool,
}

fn letter(code: u16) -> Option<char> {
    let index = u8::try_from(code.checked_sub(LETTERS)?).ok()?;
    (index < 26).then(|| char::from(b'a' + index))
}

/// Tastierino. Senza Bloc Num le cifre sono tasti di spostamento.
fn keypad(code: u16, num_lock: bool) -> Option<char> {
    let index = usize::from(code.checked_sub(KEYPAD)?);
    if let Some(sign) = ['/', '*', '-', '+'].get(index) {
        return Some(*sign);
    }
    let index = usize::from(code.checked_sub(KEYPAD_ONE)?);
    let digit = "1234567890.".chars().nth(index)?;
    num_lock.then_some(digit)
}
