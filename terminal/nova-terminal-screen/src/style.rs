//! Aspetto delle celle.

/// Colore scelto da un programma. I primi 16 numeri dipendono dal tema, gli altri sono fissi: vedere [`Color::fixed`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    /// Quello normale del testo o dello sfondo.
    #[default]
    Default,
    Numbered(u8),
    Exact(u8, u8, u8),
}

impl Color {
    /// Rosso, verde e blu, tranne per i colori che dipendono dal tema.
    #[must_use]
    pub const fn fixed(self) -> Option<[u8; 3]> {
        /// Intensità di ogni componente nel cubo di 216 colori.
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        match self {
            Self::Exact(red, green, blue) => Some([red, green, blue]),
            Self::Default | Self::Numbered(0..=15) => None,
            Self::Numbered(number @ 16..=231) => {
                let index = (number - 16) as usize;
                Some([LEVELS[index / 36], LEVELS[index / 6 % 6], LEVELS[index % 6]])
            }
            Self::Numbered(number @ 232..) => {
                let gray = 8 + 10 * (number - 232);
                Some([gray; 3])
            }
        }
    }
}

/// Insieme di attributi.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attributes(u8);

impl Attributes {
    pub const BOLD: Self = Self(1);
    pub const FAINT: Self = Self(2);
    pub const ITALIC: Self = Self(4);
    pub const UNDERLINE: Self = Self(8);
    pub const BLINK: Self = Self(16);
    /// Testo e sfondo scambiati.
    pub const REVERSE: Self = Self(32);
    pub const HIDDEN: Self = Self(64);
    pub const STRIKE: Self = Self(128);

    #[must_use]
    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub text: Color,
    pub background: Color,
    pub attributes: Attributes,
}

impl Style {
    /// Ciò che resta di una cella cancellata: solo lo sfondo.
    pub(crate) fn blank(self) -> Self {
        Self {
            background: self.background,
            ..Self::default()
        }
    }

    /// Applica i valori di una sequenza `m`, ciascuno con quelli che lo completano.
    pub(crate) fn change<'a>(&mut self, mut groups: impl Iterator<Item = &'a [u16]>) {
        while let Some(group) = groups.next() {
            let set = |attributes: &mut Attributes, value| *attributes = attributes.with(value);
            let unset =
                |attributes: &mut Attributes, value| *attributes = attributes.without(value);
            let attributes = &mut self.attributes;
            match group[0] {
                0 => *self = Self::default(),
                1 => set(attributes, Attributes::BOLD),
                2 => set(attributes, Attributes::FAINT),
                3 => set(attributes, Attributes::ITALIC),
                // `4:0` toglie la sottolineatura, gli altri tipi valgono come una sola.
                4 if group.get(1) == Some(&0) => unset(attributes, Attributes::UNDERLINE),
                4 | 21 => set(attributes, Attributes::UNDERLINE),
                5 | 6 => set(attributes, Attributes::BLINK),
                7 => set(attributes, Attributes::REVERSE),
                8 => set(attributes, Attributes::HIDDEN),
                9 => set(attributes, Attributes::STRIKE),
                22 => unset(attributes, Attributes::BOLD.with(Attributes::FAINT)),
                23 => unset(attributes, Attributes::ITALIC),
                24 => unset(attributes, Attributes::UNDERLINE),
                25 => unset(attributes, Attributes::BLINK),
                27 => unset(attributes, Attributes::REVERSE),
                28 => unset(attributes, Attributes::HIDDEN),
                29 => unset(attributes, Attributes::STRIKE),
                number @ 30..=37 => self.text = Color::Numbered(number as u8 - 30),
                number @ 40..=47 => self.background = Color::Numbered(number as u8 - 40),
                number @ 90..=97 => self.text = Color::Numbered(number as u8 - 90 + 8),
                number @ 100..=107 => self.background = Color::Numbered(number as u8 - 100 + 8),
                39 => self.text = Color::Default,
                49 => self.background = Color::Default,
                kind @ (38 | 48 | 58) => {
                    let color = match group {
                        [_] => read_separate(&mut groups),
                        [_, details @ ..] => read_joined(details),
                        [] => None,
                    };
                    match (kind, color) {
                        (38, Some(color)) => self.text = color,
                        (48, Some(color)) => self.background = color,
                        // Il colore della sottolineatura non c'è, ma i suoi valori vanno saltati.
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
}

/// `38;5;n` e `38;2;r;g;b`: i valori sono separati come gli altri.
fn read_separate<'a>(groups: &mut impl Iterator<Item = &'a [u16]>) -> Option<Color> {
    let mut next = || groups.next().map(|group| group[0]);
    match next()? {
        5 => next()?.try_into().ok().map(Color::Numbered),
        2 => {
            let parts = [next()?, next()?, next()?];
            exact(parts)
        }
        _ => None,
    }
}

/// `38:5:n`, `38:2:r:g:b` e `38:2:spazio:r:g:b`.
fn read_joined(details: &[u16]) -> Option<Color> {
    match *details {
        [5, number, ..] => number.try_into().ok().map(Color::Numbered),
        [2, red, green, blue] => exact([red, green, blue]),
        [2, _, red, green, blue, ..] => exact([red, green, blue]),
        _ => None,
    }
}

fn exact(parts: [u16; 3]) -> Option<Color> {
    let [red, green, blue] = parts.map(|part| u8::try_from(part).ok());
    Some(Color::Exact(red?, green?, blue?))
}
