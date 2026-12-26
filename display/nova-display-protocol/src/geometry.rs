use crate::word;

/// Lato massimo di una finestra e di un'immagine, in pixel: basta per uno schermo 8K.
pub const MAX_SIDE: u32 = 8192;

/// Dimensioni, mai nulle e mai oltre [`MAX_SIDE`]. L'unità dipende dall'uso: punti, uguali per ogni
/// ingrandimento, oppure pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    width: u32,
    height: u32,
}

impl Size {
    pub(crate) const LENGTH: usize = 8;

    #[must_use]
    pub const fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return None;
        }
        Some(Self { width, height })
    }

    #[must_use]
    pub const fn width(self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(self) -> u32 {
        self.height
    }

    /// Pixel di una finestra di queste dimensioni in punti. `None` se sono troppi.
    #[must_use]
    pub fn scaled(self, scale: Scale) -> Option<Self> {
        Self::new(scale.pixels(self.width), scale.pixels(self.height))
    }

    pub(crate) fn encode(self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..4].copy_from_slice(&self.width.to_le_bytes());
        data[4..].copy_from_slice(&self.height.to_le_bytes());
        data
    }

    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        Self::new(word(data, 0)?, word(data, 4)?)
    }
}

/// Ingrandimento, in percentuale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale(u16);

impl Scale {
    pub const MIN: u16 = 100;
    pub const MAX: u16 = 400;
    pub const NORMAL: Self = Self(100);

    /// `None` se fuori da [`Self::MIN`] e [`Self::MAX`].
    #[must_use]
    pub const fn new(percent: u16) -> Option<Self> {
        if percent < Self::MIN || percent > Self::MAX {
            return None;
        }
        Some(Self(percent))
    }

    #[must_use]
    pub const fn percent(self) -> u16 {
        self.0
    }

    /// Arrotonda al pixel più vicino.
    fn pixels(self, points: u32) -> u32 {
        (points * u32::from(self.0) + 50) / 100
    }
}

/// Posizione nella finestra, in 256esimi di punto dall'angolo in alto a sinistra. Può essere fuori dalla
/// finestra, per esempio durante un trascinamento.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    /// Parti in cui è diviso un punto.
    pub const UNIT: i32 = 256;
}

/// Parte di un'immagine, in pixel, mai vuota.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub size: Size,
}

impl Area {
    pub(crate) const LENGTH: usize = 16;

    #[must_use]
    pub const fn whole(size: Size) -> Self {
        Self { x: 0, y: 0, size }
    }

    /// La parte che cade dentro un'immagine di dimensioni `size`.
    #[must_use]
    pub fn within(self, size: Size) -> Option<Self> {
        let width = size.width.checked_sub(self.x)?.min(self.size.width);
        let height = size.height.checked_sub(self.y)?.min(self.size.height);
        Some(Self {
            size: Size::new(width, height)?,
            ..self
        })
    }

    pub(crate) fn encode(self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..4].copy_from_slice(&self.x.to_le_bytes());
        data[4..8].copy_from_slice(&self.y.to_le_bytes());
        data[8..].copy_from_slice(&self.size.encode());
        data
    }

    pub(crate) fn decode(data: &[u8; Self::LENGTH]) -> Option<Self> {
        Some(Self {
            x: word(data, 0)?,
            y: word(data, 4)?,
            size: Size::decode(&data[8..])?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(width: u32, height: u32) -> Size {
        Size::new(width, height).unwrap()
    }

    #[test]
    fn sizes_and_scales_have_limits() {
        assert_eq!(Size::new(0, 1), None);
        assert_eq!(Size::new(1, MAX_SIDE + 1), None);
        assert_eq!(Scale::new(99), None);
        assert_eq!(Scale::new(401), None);
        let scale = |percent| Scale::new(percent).unwrap();
        assert_eq!(size(3, 5).scaled(scale(150)), Some(size(5, 8)));
        assert_eq!(size(1, 1).scaled(scale(100)), Some(size(1, 1)));
        assert_eq!(size(MAX_SIDE, 1).scaled(scale(101)), None);
        assert_eq!(size(MAX_SIDE, 1).scaled(scale(400)), None);
    }

    #[test]
    fn areas_are_cut_to_the_image() {
        let image = size(100, 50);
        let area = |x, y, width, height| Area {
            x,
            y,
            size: size(width, height),
        };
        assert_eq!(area(90, 40, 20, 5).within(image), Some(area(90, 40, 10, 5)));
        assert_eq!(area(0, 0, 100, 50).within(image), Some(Area::whole(image)));
        assert_eq!(area(100, 0, 1, 1).within(image), None);
        assert_eq!(area(u32::MAX, 0, 1, 1).within(image), None);
    }
}
