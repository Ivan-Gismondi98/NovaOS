/// Nome di una scheda, scelto dal produttore: non è affidabile e può mancare.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    bytes: [u8; Self::MAX],
    /// Sempre alla fine di un carattere.
    length: usize,
}

impl Name {
    /// Byte, al massimo.
    pub const MAX: usize = 64;
    pub const EMPTY: Self = Self {
        bytes: [0; Self::MAX],
        length: 0,
    };

    /// Tiene i caratteri che si possono mostrare, finché c'è posto.
    pub fn new(characters: impl IntoIterator<Item = char>) -> Self {
        let mut name = Self::EMPTY;
        for character in characters {
            // Senza spazi all'inizio.
            if !is_visible(character) || (name.length == 0 && character.is_whitespace()) {
                continue;
            }
            let end = name.length + character.len_utf8();
            let Some(place) = name.bytes.get_mut(name.length..end) else {
                break;
            };
            character.encode_utf8(place);
            name.length = end;
        }
        name.length = name.as_str().trim_end().len();
        // Due nomi uguali devono avere gli stessi byte.
        name.bytes[name.length..].fill(0);
        name
    }

    /// Un testo non valido diventa un nome vuoto.
    #[must_use]
    pub fn decode(data: &[u8]) -> Self {
        let text = str::from_utf8(data).unwrap_or_default();
        Self::new(text.chars())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        str::from_utf8(&self.bytes[..self.length]).unwrap_or_default()
    }
}

/// Esclude i caratteri di controllo e quelli che cambiano il verso del testo che segue.
fn is_visible(character: char) -> bool {
    let changes_direction = matches!(
        character,
        '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    );
    !character.is_control() && !changes_direction
}

impl core::fmt::Debug for Name {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.as_str().fmt(formatter)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    #[test]
    fn names_are_cleaned() {
        let name = |text: &str| std::string::String::from(Name::new(text.chars()).as_str());
        assert_eq!(name(" Cuffie\0 di\n prova  "), "Cuffie di prova");
        assert_eq!(name("a\u{202e}b\u{2066}c"), "abc");
        assert_eq!(name(""), "");
        // Un carattere che non entra tutto resta fuori.
        let long = "x".repeat(Name::MAX - 1);
        assert_eq!(name(&(long.clone() + "è")), long);
        assert_eq!(name(&"x".repeat(100)).len(), Name::MAX);
    }

    #[test]
    fn names_survive_the_round_trip() {
        let name = Name::new("Casse è".chars());
        assert_eq!(Name::decode(name.as_str().as_bytes()), name);
        assert_eq!(Name::decode(&[0xff, b'a']), Name::EMPTY);
        assert_eq!(Name::decode(b"Casse  "), Name::decode(b"Casse"));
    }
}
