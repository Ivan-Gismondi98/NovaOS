use core::fmt;

/// Titolo di una finestra.
pub type Title = Text<256>;
/// Ciò che un lettore dello schermo dice in una volta: anche l'elenco di ciò che una conferma cancella.
pub type Speech = Text<750>;

/// Testo lungo al massimo `N` byte. Non contiene caratteri di controllo né quelli che cambiano il verso della
/// scrittura: un titolo non deve potersi mostrare diverso da com'è.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Text<const N: usize> {
    data: [u8; N],
    length: usize,
}

impl<const N: usize> Text<N> {
    /// Byte, al massimo.
    pub const MAX_LENGTH: usize = N;

    /// Toglie i caratteri non ammessi e ciò che supera la lunghezza massima.
    #[must_use]
    pub fn new(text: &str) -> Self {
        let mut title = Self {
            data: [0; N],
            length: 0,
        };
        for character in text.chars().filter(|character| is_allowed(*character)) {
            let end = title.length + character.len_utf8();
            let Some(target) = title.data.get_mut(title.length..end) else {
                break;
            };
            character.encode_utf8(target);
            title.length = end;
        }
        title
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        // I byte provengono sempre da una stringa.
        str::from_utf8(self.as_bytes()).unwrap_or_default()
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.data[..self.length]
    }

    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let title = Self::new(str::from_utf8(data).ok()?);
        (title.as_bytes() == data).then_some(title)
    }
}

impl<const N: usize> fmt::Debug for Text<N> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(formatter)
    }
}

fn is_allowed(character: char) -> bool {
    let is_direction = matches!(
        character,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    );
    let is_line_end = matches!(character, '\u{2028}' | '\u{2029}');
    !character.is_control() && !is_direction && !is_line_end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misleading_characters_disappear() {
        let title = Title::new("Fattura\u{202e}fdp.exe\n\u{2066}è 日本\0");
        assert_eq!(title.as_str(), "Fatturafdp.exeè 日本");
        assert_eq!(Title::decode(title.as_bytes()), Some(title));
        assert_eq!(Title::decode("a\u{202e}b".as_bytes()), None);
        assert_eq!(Title::decode(b"a\nb"), None);
        assert_eq!(Title::decode(&[0xff]), None);
    }

    #[test]
    fn long_titles_end_with_a_whole_character() {
        let data = [b'a'; Title::MAX_LENGTH + 1];
        assert_eq!(Title::decode(&data), None);
        let full = Title::decode(&data[1..]).unwrap();
        assert_eq!(full.as_str().len(), Title::MAX_LENGTH);

        // 255 byte, poi un carattere che ne occupa 2.
        let mut text = [b'a'; Title::MAX_LENGTH + 1];
        text[255..].copy_from_slice("è".as_bytes());
        let title = Title::new(str::from_utf8(&text).unwrap());
        assert_eq!(title.as_str().len(), 255);
    }
}
