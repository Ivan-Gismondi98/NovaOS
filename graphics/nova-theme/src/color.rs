use crate::generated::SRGB_TO_LINEAR;

/// Colore sRGB a 8 bit con opacità non premoltiplicata.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Moltiplica l'opacità per `factor`, limitato fra 0 e 1.
    pub fn with_opacity(self, factor: f32) -> Self {
        Self {
            a: channel(f32::from(self.a) * factor.clamp(0.0, 1.0)),
            ..self
        }
    }

    /// Colore opaco che si vede quando `self` copre `behind`.
    pub fn over(self, behind: Self) -> Self {
        let alpha = f32::from(self.a) / 255.0;
        let mix = |front: u8, back: u8| {
            channel(f32::from(front) * alpha + f32::from(back) * (1.0 - alpha))
        };
        Self::rgb(
            mix(self.r, behind.r),
            mix(self.g, behind.g),
            mix(self.b, behind.b),
        )
    }

    /// Luminanza relativa WCAG 2; l'opacità viene ignorata.
    pub fn luminance(self) -> f32 {
        let linear = |value: u8| SRGB_TO_LINEAR[usize::from(value)];
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// Rapporto di contrasto WCAG 2, da 1 a 21.
    pub fn contrast(self, other: Self) -> f32 {
        let (first, second) = (self.luminance(), other.luminance());
        (first.max(second) + 0.05) / (first.min(second) + 0.05)
    }

    /// Bianco o nero, secondo quale si legge meglio sopra questo colore.
    pub fn readable_foreground(self) -> Self {
        if self.contrast(Self::WHITE) >= 4.5 {
            Self::WHITE
        } else {
            Self::BLACK
        }
    }
}

fn channel(value: f32) -> u8 {
    // La conversione satura fra 0 e 255.
    (value + 0.5) as u8
}
