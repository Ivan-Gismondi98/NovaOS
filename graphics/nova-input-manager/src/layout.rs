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

/// Carattere semplice, con Maiusc, con AltGr e con entrambi. Lo spazio indica che non c'è, un accento combinante che
/// il tasto è morto: l'accento va sul carattere seguente.
type Levels = [char; 4];

const GRAVE: char = '\u{300}';
const ACUTE: char = '\u{301}';
const CIRCUMFLEX: char = '\u{302}';
const DIAERESIS: char = '\u{308}';

/// Accento di un tasto morto, lo stesso scritto da solo, e le lettere che lo possono avere.
const ACCENTS: [(char, char, &str, &str); 4] = [
    (GRAVE, '`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
    (
        ACUTE,
        '´',
        "aeiouyAEIOUYαεηιουωΑΕΗΙΟΥΩ",
        "áéíóúýÁÉÍÓÚÝάέήίόύώΆΈΉΊΌΎΏ",
    ),
    (CIRCUMFLEX, '^', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
    (DIAERESIS, '¨', "aeiouyAEIOUYιυΙΥ", "äëïöüÿÄËÏÖÜŸϊϋΪΫ"),
];

pub(crate) fn is_accent(character: char) -> bool {
    ACCENTS.iter().any(|(accent, ..)| *accent == character)
}

/// Ciò che si scrive dopo un tasto morto. Se la lettera non ha quell'accento si scrivono entrambi; con lo spazio, il
/// solo accento.
pub(crate) fn compose(accent: char, character: char) -> [Option<char>; 2] {
    let alone = |accent| {
        let mut accents = ACCENTS.iter();
        accents.find_map(|(dead, alone, ..)| (*dead == accent).then_some(*alone))
    };
    if character == ' ' {
        return [alone(accent), None];
    }
    let mut accents = ACCENTS.iter();
    let composed = accents
        .find(|(dead, ..)| *dead == accent)
        .and_then(|(.., plain, accented)| {
            let mut pairs = plain.chars().zip(accented.chars());
            pairs.find_map(|(plain, accented)| (plain == character).then_some(accented))
        });
    match composed {
        Some(composed) => [Some(composed), None],
        None => [alone(accent), alone(character).or(Some(character))],
    }
}

/// Le tastiere arabe scrivono con un solo tasto una lam seguita da un'alef. Nel testo vanno le due lettere: il segno
/// unico serve solo a chi disegna, e cercando la parola non si troverebbe.
pub(crate) fn ligature(character: char) -> Option<[char; 2]> {
    let alef = match character {
        '\u{fef5}' => 'آ',
        '\u{fef7}' => 'أ',
        '\u{fef9}' => 'إ',
        '\u{fefb}' => 'ا',
        _ => return None,
    };
    Some(['ل', alef])
}

/// Disposizione di tastiera.
#[derive(Debug)]
pub struct Layout {
    /// Dal tasto 1 al tasto 0.
    digits: [Levels; 10],
    /// Dal codice 0x2d al codice 0x38.
    symbols: [Levels; 12],
    extra: Levels,
    /// Lettere con un carattere su AltGr, e con Maiusc e AltGr.
    third: &'static [(char, char, char)],
    /// Tasti delle lettere che ne scrivono altre. Le prime sono quelle della tastiera americana.
    moved: &'static [(char, Levels)],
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
            KeyboardLayout::British => &Layout::BRITISH,
            KeyboardLayout::French => &Layout::FRENCH,
            KeyboardLayout::Spanish => &Layout::SPANISH,
            KeyboardLayout::German => &Layout::GERMAN,
            KeyboardLayout::Polish => &Layout::POLISH,
            KeyboardLayout::Greek => &Layout::GREEK,
            KeyboardLayout::Russian => &Layout::RUSSIAN,
            KeyboardLayout::Ukrainian => &Layout::UKRAINIAN,
            KeyboardLayout::Hebrew => &Layout::HEBREW,
            KeyboardLayout::Arabic => &Layout::ARABIC,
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
        third: &[('e', '€', ' ')],
        moved: &[],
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
        moved: &[],
    };

    pub const BRITISH: Self = Self {
        digits: [
            two('1', '!'),
            two('2', '"'),
            two('3', '£'),
            ['4', '$', '€', ' '],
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
            two('#', '~'),
            two('#', '~'),
            two(';', ':'),
            two('\'', '@'),
            ['`', '¬', '¦', ' '],
            two(',', '<'),
            two('.', '>'),
            two('/', '?'),
        ],
        extra: two('\\', '|'),
        third: &[
            ('a', 'á', 'Á'),
            ('e', 'é', 'É'),
            ('i', 'í', 'Í'),
            ('o', 'ó', 'Ó'),
            ('u', 'ú', 'Ú'),
        ],
        moved: &[],
    };

    pub const FRENCH: Self = Self {
        digits: [
            two('&', '1'),
            ['é', '2', '~', ' '],
            ['"', '3', '#', ' '],
            ['\'', '4', '{', ' '],
            ['(', '5', '[', ' '],
            ['-', '6', '|', ' '],
            ['è', '7', '`', ' '],
            ['_', '8', '\\', ' '],
            ['ç', '9', '^', ' '],
            ['à', '0', '@', ' '],
        ],
        symbols: [
            [')', '°', ']', ' '],
            ['=', '+', '}', ' '],
            two(CIRCUMFLEX, DIAERESIS),
            ['$', '£', '¤', ' '],
            two('*', 'µ'),
            two('*', 'µ'),
            two('m', 'M'),
            two('ù', '%'),
            ['²', ' ', ' ', ' '],
            two(';', '.'),
            two(':', '/'),
            two('!', '§'),
        ],
        extra: two('<', '>'),
        third: &[('e', '€', ' ')],
        moved: &[
            ('q', two('a', 'A')),
            ('w', two('z', 'Z')),
            ('a', two('q', 'Q')),
            ('z', two('w', 'W')),
            ('m', two(',', '?')),
        ],
    };

    pub const SPANISH: Self = Self {
        digits: [
            ['1', '!', '|', ' '],
            ['2', '"', '@', ' '],
            ['3', '·', '#', ' '],
            ['4', '$', '~', ' '],
            ['5', '%', '€', ' '],
            ['6', '&', '¬', ' '],
            two('7', '/'),
            two('8', '('),
            two('9', ')'),
            two('0', '='),
        ],
        symbols: [
            two('\'', '?'),
            two('¡', '¿'),
            [GRAVE, CIRCUMFLEX, '[', ' '],
            ['+', '*', ']', ' '],
            ['ç', 'Ç', '}', ' '],
            ['ç', 'Ç', '}', ' '],
            two('ñ', 'Ñ'),
            [ACUTE, DIAERESIS, '{', ' '],
            ['º', 'ª', '\\', ' '],
            two(',', ';'),
            two('.', ':'),
            two('-', '_'),
        ],
        extra: two('<', '>'),
        third: &[('e', '€', ' ')],
        moved: &[],
    };

    pub const GERMAN: Self = Self {
        digits: [
            two('1', '!'),
            ['2', '"', '²', ' '],
            ['3', '§', '³', ' '],
            two('4', '$'),
            two('5', '%'),
            two('6', '&'),
            ['7', '/', '{', ' '],
            ['8', '(', '[', ' '],
            ['9', ')', ']', ' '],
            ['0', '=', '}', ' '],
        ],
        symbols: [
            ['ß', '?', '\\', ' '],
            two(ACUTE, GRAVE),
            two('ü', 'Ü'),
            ['+', '*', '~', ' '],
            two('#', '\''),
            two('#', '\''),
            two('ö', 'Ö'),
            two('ä', 'Ä'),
            two(CIRCUMFLEX, '°'),
            two(',', ';'),
            two('.', ':'),
            two('-', '_'),
        ],
        extra: ['<', '>', '|', ' '],
        third: &[('q', '@', ' '), ('e', '€', ' '), ('m', 'µ', ' ')],
        moved: &[('y', two('z', 'Z')), ('z', two('y', 'Y'))],
    };

    /// Quella «da programmatore»: è l'americana, con le lettere polacche su AltGr.
    pub const POLISH: Self = Self {
        third: &[
            ('a', 'ą', 'Ą'),
            ('c', 'ć', 'Ć'),
            ('e', 'ę', 'Ę'),
            ('l', 'ł', 'Ł'),
            ('n', 'ń', 'Ń'),
            ('o', 'ó', 'Ó'),
            ('s', 'ś', 'Ś'),
            ('u', '€', ' '),
            ('x', 'ź', 'Ź'),
            ('z', 'ż', 'Ż'),
        ],
        ..Self::AMERICAN
    };

    pub const GREEK: Self = Self {
        digits: Self::AMERICAN.digits,
        symbols: [
            two('-', '_'),
            two('=', '+'),
            two('[', '{'),
            two(']', '}'),
            two('\\', '|'),
            two('\\', '|'),
            two(ACUTE, DIAERESIS),
            two('\'', '"'),
            two('`', '~'),
            two(',', '<'),
            two('.', '>'),
            two('/', '?'),
        ],
        extra: two('<', '>'),
        third: &[],
        // Sulle tastiere greche le due vocali con entrambi i segni non hanno un tasto: sono su AltGr.
        moved: &[
            ('q', two(';', ':')),
            ('w', two('ς', 'Σ')),
            ('e', ['ε', 'Ε', '€', ' ']),
            ('r', two('ρ', 'Ρ')),
            ('t', two('τ', 'Τ')),
            ('y', ['υ', 'Υ', 'ΰ', ' ']),
            ('u', two('θ', 'Θ')),
            ('i', ['ι', 'Ι', 'ΐ', ' ']),
            ('o', two('ο', 'Ο')),
            ('p', two('π', 'Π')),
            ('a', two('α', 'Α')),
            ('s', two('σ', 'Σ')),
            ('d', two('δ', 'Δ')),
            ('f', two('φ', 'Φ')),
            ('g', two('γ', 'Γ')),
            ('h', two('η', 'Η')),
            ('j', two('ξ', 'Ξ')),
            ('k', two('κ', 'Κ')),
            ('l', two('λ', 'Λ')),
            ('z', two('ζ', 'Ζ')),
            ('x', two('χ', 'Χ')),
            ('c', two('ψ', 'Ψ')),
            ('v', two('ω', 'Ω')),
            ('b', two('β', 'Β')),
            ('n', two('ν', 'Ν')),
            ('m', two('μ', 'Μ')),
        ],
    };

    pub const RUSSIAN: Self = Self {
        digits: [
            two('1', '!'),
            two('2', '"'),
            two('3', '№'),
            two('4', ';'),
            two('5', '%'),
            two('6', ':'),
            two('7', '?'),
            ['8', '*', '₽', ' '],
            two('9', '('),
            two('0', ')'),
        ],
        symbols: [
            two('-', '_'),
            two('=', '+'),
            two('х', 'Х'),
            two('ъ', 'Ъ'),
            two('\\', '/'),
            two('\\', '/'),
            two('ж', 'Ж'),
            two('э', 'Э'),
            two('ё', 'Ё'),
            two('б', 'Б'),
            two('ю', 'Ю'),
            two('.', ','),
        ],
        extra: two('/', '|'),
        third: &[],
        moved: &[
            ('q', two('й', 'Й')),
            ('w', two('ц', 'Ц')),
            ('e', two('у', 'У')),
            ('r', two('к', 'К')),
            ('t', two('е', 'Е')),
            ('y', two('н', 'Н')),
            ('u', two('г', 'Г')),
            ('i', two('ш', 'Ш')),
            ('o', two('щ', 'Щ')),
            ('p', two('з', 'З')),
            ('a', two('ф', 'Ф')),
            ('s', two('ы', 'Ы')),
            ('d', two('в', 'В')),
            ('f', two('а', 'А')),
            ('g', two('п', 'П')),
            ('h', two('р', 'Р')),
            ('j', two('о', 'О')),
            ('k', two('л', 'Л')),
            ('l', two('д', 'Д')),
            ('z', two('я', 'Я')),
            ('x', two('ч', 'Ч')),
            ('c', two('с', 'С')),
            ('v', two('м', 'М')),
            ('b', two('и', 'И')),
            ('n', two('т', 'Т')),
            ('m', two('ь', 'Ь')),
        ],
    };

    pub const UKRAINIAN: Self = Self {
        digits: [
            two('1', '!'),
            two('2', '"'),
            ['3', '№', ' ', '₴'],
            two('4', ';'),
            two('5', '%'),
            two('6', ':'),
            two('7', '?'),
            two('8', '*'),
            two('9', '('),
            two('0', ')'),
        ],
        symbols: [
            two('-', '_'),
            two('=', '+'),
            two('х', 'Х'),
            two('ї', 'Ї'),
            ['ґ', 'Ґ', '\\', '|'],
            ['ґ', 'Ґ', '\\', '|'],
            two('ж', 'Ж'),
            two('є', 'Є'),
            two('\'', 'ʼ'),
            two('б', 'Б'),
            two('ю', 'Ю'),
            ['.', ',', '/', ' '],
        ],
        extra: two('/', '|'),
        third: &[],
        moved: &[
            ('q', two('й', 'Й')),
            ('w', two('ц', 'Ц')),
            ('e', two('у', 'У')),
            ('r', two('к', 'К')),
            ('t', two('е', 'Е')),
            ('y', two('н', 'Н')),
            ('u', two('г', 'Г')),
            ('i', two('ш', 'Ш')),
            ('o', two('щ', 'Щ')),
            ('p', two('з', 'З')),
            ('a', two('ф', 'Ф')),
            ('s', two('і', 'І')),
            ('d', two('в', 'В')),
            ('f', two('а', 'А')),
            ('g', two('п', 'П')),
            ('h', two('р', 'Р')),
            ('j', two('о', 'О')),
            ('k', two('л', 'Л')),
            ('l', two('д', 'Д')),
            ('z', two('я', 'Я')),
            ('x', two('ч', 'Ч')),
            ('c', two('с', 'С')),
            ('v', two('м', 'М')),
            ('b', two('и', 'И')),
            ('n', two('т', 'Т')),
            ('m', two('ь', 'Ь')),
        ],
    };

    /// Con Maiusc le lettere sono quelle latine.
    pub const HEBREW: Self = Self {
        digits: [
            two('1', '!'),
            two('2', '@'),
            ['3', '#', '€', ' '],
            ['4', '$', '₪', ' '],
            two('5', '%'),
            two('6', '^'),
            two('7', '&'),
            two('8', '*'),
            two('9', ')'),
            two('0', '('),
        ],
        symbols: [
            two('-', '_'),
            two('=', '+'),
            two(']', '}'),
            two('[', '{'),
            two('\\', '|'),
            two('\\', '|'),
            two('ף', ':'),
            two(',', '"'),
            two(';', '~'),
            two('ת', '>'),
            two('ץ', '<'),
            two('.', '?'),
        ],
        extra: two('<', '>'),
        third: &[],
        moved: &[
            ('q', two('/', 'Q')),
            ('w', two('\'', 'W')),
            ('e', two('ק', 'E')),
            ('r', two('ר', 'R')),
            ('t', two('א', 'T')),
            ('y', two('ט', 'Y')),
            ('u', two('ו', 'U')),
            ('i', two('ן', 'I')),
            ('o', two('ם', 'O')),
            ('p', two('פ', 'P')),
            ('a', two('ש', 'A')),
            ('s', two('ד', 'S')),
            ('d', two('ג', 'D')),
            ('f', two('כ', 'F')),
            ('g', two('ע', 'G')),
            ('h', two('י', 'H')),
            ('j', two('ח', 'J')),
            ('k', two('ל', 'K')),
            ('l', two('ך', 'L')),
            ('z', two('ז', 'Z')),
            ('x', two('ס', 'X')),
            ('c', two('ב', 'C')),
            ('v', two('ה', 'V')),
            ('b', two('נ', 'B')),
            ('n', two('מ', 'N')),
            ('m', two('צ', 'M')),
        ],
    };

    /// Su AltGr le cifre arabe e le lettere di altre lingue. Alcuni tasti scrivono due lettere, vedere [`ligature`].
    pub const ARABIC: Self = Self {
        digits: [
            ['1', '!', '١', ' '],
            ['2', '@', '٢', ' '],
            ['3', '#', '٣', ' '],
            ['4', '$', '٤', ' '],
            ['5', '%', '٥', ' '],
            ['6', '^', '٦', ' '],
            ['7', '&', '٧', ' '],
            ['8', '*', '٨', ' '],
            ['9', ')', '٩', ' '],
            ['0', '(', '٠', ' '],
        ],
        symbols: [
            two('-', '_'),
            two('=', '+'),
            ['ج', '<', 'چ', ' '],
            two('د', '>'),
            two('\\', '|'),
            two('\\', '|'),
            ['ك', ':', 'گ', ' '],
            two('ط', '"'),
            two('ذ', '\u{651}'),
            two('و', ','),
            ['ز', '.', 'ژ', ' '],
            two('ظ', '؟'),
        ],
        extra: two('|', '…'),
        third: &[],
        moved: &[
            ('q', two('ض', '\u{64e}')),
            ('w', two('ص', '\u{64b}')),
            ('e', two('ث', '\u{64f}')),
            ('r', two('ق', '\u{64c}')),
            ('t', ['ف', '\u{fef9}', 'ڤ', ' ']),
            ('y', two('غ', 'إ')),
            ('u', two('ع', '`')),
            ('i', two('ه', '÷')),
            ('o', two('خ', '×')),
            ('p', two('ح', '؛')),
            ('a', two('ش', '\u{650}')),
            ('s', two('س', '\u{64d}')),
            ('d', two('ي', ']')),
            ('f', ['ب', '[', 'پ', ' ']),
            ('g', two('ل', '\u{fef7}')),
            ('h', ['ا', 'أ', 'ٱ', ' ']),
            ('j', two('ت', 'ـ')),
            ('k', two('ن', '،')),
            ('l', two('م', '/')),
            ('z', ['ئ', '~', '»', ' ']),
            ('x', ['ء', '\u{652}', '«', ' ']),
            ('c', two('ؤ', '}')),
            ('v', two('ر', '{')),
            ('b', two('\u{fefb}', '\u{fef5}')),
            ('n', ['ى', 'آ', '\u{670}', ' ']),
            ('m', two('ة', '\'')),
        ],
    };

    fn levels(&self, code: u16) -> Levels {
        let at = |first: u16, list: &[Levels]| {
            let index = usize::from(code.checked_sub(first)?);
            list.get(index).copied()
        };
        if let Some(letter) = letter(code) {
            if let Some((_, levels)) = self.moved.iter().find(|(place, _)| *place == letter) {
                return *levels;
            }
            let third = self.third.iter().find(|(plain, ..)| *plain == letter);
            let (_, third, fourth) = third.copied().unwrap_or((letter, ' ', ' '));
            return [letter, letter.to_ascii_uppercase(), third, fourth];
        }
        if code == EXTRA {
            return self.extra;
        }
        at(DIGITS, &self.digits)
            .or_else(|| at(SYMBOLS, &self.symbols))
            .unwrap_or(NONE)
    }

    /// Carattere prodotto da un tasto, se ne produce uno, o accento combinante di un tasto morto.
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
        if !state.caps_lock || state.alt_gr {
            return Some(character);
        }
        // Dove Maiusc dà la maiuscola, con Bloc Maiusc si annullano; con le accentate, che sotto a Maiusc hanno un
        // altro segno, Bloc Maiusc è l'unico modo per scriverle maiuscole.
        let [plain, shifted, ..] = self.levels(code);
        if state.shift && plain != shifted && plain.to_uppercase().eq([shifted]) {
            return Some(plain);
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
            // Anche dove le cifre si scrivono con Maiusc.
            0x1e..=0x26 => Key::Character(char::from(b'1' + (code - DIGITS) as u8)),
            0x27 => Key::Character('0'),
            _ => {
                // Le scorciatoie si imparano con le lettere latine, e così le mostrano i menu.
                let [a, ..] = self.levels(LETTERS);
                let layout = if a < 'α' { self } else { &Self::AMERICAN };
                let [plain, ..] = layout.levels(code);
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
