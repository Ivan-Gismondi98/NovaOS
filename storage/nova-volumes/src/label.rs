//! Nome di un volume da creare.

/// Il nome che un volume nuovo riceve, vuoto se nessuno lo ha scelto. È breve e semplice abbastanza per ogni formato.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Label {
    data: [u8; Self::MAX_LENGTH],
    length: u8,
}

impl Label {
    /// Byte in UTF-8 che ext4 può conservare.
    pub const MAX_LENGTH: usize = 16;
    /// Unità di UTF-16 che exFAT può conservare.
    pub const MAX_UNITS: usize = 11;

    /// `None` se è troppo lungo, comincia o finisce con uno spazio, o contiene altro che lettere, cifre, spazi e pochi
    /// segni: alcuni sistemi rifiutano gli altri.
    #[must_use]
    pub fn new(name: &str) -> Option<Self> {
        let is_known = |character: char| {
            character.is_alphanumeric() || matches!(character, ' ' | '-' | '_' | '.' | '\'')
        };
        let is_valid = name.trim() == name
            && name.chars().all(is_known)
            && name.encode_utf16().count() <= Self::MAX_UNITS;
        let mut data = [0; _];
        data.get_mut(..name.len())
            .filter(|_| is_valid)?
            .copy_from_slice(name.as_bytes());
        Some(Self {
            data,
            length: name.len() as u8,
        })
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        Self::new(str::from_utf8(data).ok()?)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        str::from_utf8(&self.data[..self.length.into()]).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_names_are_kept() {
        for name in ["", "FOTO", "Città 2026", "l'estate_1.", "Κρήτη"] {
            let label = Label::new(name).unwrap();
            assert_eq!(label.as_str(), name);
            assert_eq!(Label::decode(name.as_bytes()), Some(label));
        }
        assert_eq!(Label::default().as_str(), "");
    }

    #[test]
    fn other_names_are_refused() {
        // Undici lettere stanno in exFAT, ma non sempre in ext4.
        let long = ["dodicicaratt", "Θεσσαλονίκη"];
        let strange = [
            " FOTO",
            "FOTO ",
            "a/b",
            "a:b",
            "a\nb",
            "a\u{202e}b",
            "a\0",
            "😀",
        ];
        for name in long.into_iter().chain(strange) {
            assert_eq!(Label::new(name), None, "{name:?}");
        }
        assert_eq!(Label::decode(&[0xff]), None);
    }
}
