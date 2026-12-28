use nova_display_protocol::{MAX_SIDE, Point, Scale, Size};

/// Rettangolo in punti.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Bounds {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> i32 {
        self.x + self.width
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.height
    }

    /// Allarga ogni lato di `amount`.
    pub(crate) const fn grown(self, amount: i32) -> Self {
        Self::new(
            self.x - amount,
            self.y - amount,
            self.width + 2 * amount,
            self.height + 2 * amount,
        )
    }

    pub fn contains(self, point: Point) -> bool {
        let (x, y) = whole(point);
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub(crate) fn common_area(self, other: Self) -> i64 {
        let width = self.right().min(other.right()) - self.x.max(other.x);
        let height = self.bottom().min(other.bottom()) - self.y.max(other.y);
        i64::from(width.max(0)) * i64::from(height.max(0))
    }

    /// Distanza al quadrato, zero se il punto è dentro.
    fn distance(self, point: Point) -> i64 {
        let (x, y) = whole(point);
        let outside = |value: i32, start: i32, end: i32| {
            i64::from((start - value).max(value - (end - 1)).max(0))
        };
        let dx = outside(x, self.x, self.right());
        let dy = outside(y, self.y, self.bottom());
        dx * dx + dy * dy
    }
}

/// Punto intero che contiene la posizione.
pub(crate) fn whole(point: Point) -> (i32, i32) {
    (
        point.x.div_euclid(Point::UNIT),
        point.y.div_euclid(Point::UNIT),
    )
}

/// Dimensioni valide più vicine a quelle indicate.
pub(crate) fn size(width: i32, height: i32) -> Size {
    let side = |value: i32| u32::try_from(value).unwrap_or(1).clamp(1, MAX_SIDE);
    Size::new(side(width), side(height)).unwrap_or(SMALLEST)
}

const SMALLEST: Size = match Size::new(1, 1) {
    Some(size) => size,
    None => panic!("dimensioni minime errate"),
};

pub(crate) fn sides(size: Size) -> (i32, i32) {
    (size.width().cast_signed(), size.height().cast_signed())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screen {
    pub area: Bounds,
    pub scale: Scale,
}

/// Schermo che mostra la parte più grande di `bounds`, oppure il più vicino al suo centro.
pub(crate) fn screen_of(screens: &[Screen], bounds: Bounds) -> Option<Screen> {
    let largest = screens
        .iter()
        .max_by_key(|screen| screen.area.common_area(bounds))?;
    if largest.area.common_area(bounds) > 0 {
        return Some(*largest);
    }
    let center = Point {
        x: (bounds.x + bounds.width / 2).saturating_mul(Point::UNIT),
        y: (bounds.y + bounds.height / 2).saturating_mul(Point::UNIT),
    };
    screen_near(screens, center)
}

pub(crate) fn screen_near(screens: &[Screen], point: Point) -> Option<Screen> {
    screens
        .iter()
        .min_by_key(|screen| screen.area.distance(point))
        .copied()
}

/// Misure delle parti disegnate dal servizio, in punti. Vengono dal tema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub title_height: i32,
    /// Larghezza di ciascun pulsante della barra del titolo.
    pub button_width: i32,
    /// Spazio prima e dopo i pulsanti. Appartiene a quello più vicino.
    pub button_margin: i32,
    /// I pulsanti stanno a destra del titolo invece che a sinistra. L'ordine è sempre chiudi, riduci, ingrandisci.
    pub has_buttons_on_right: bool,
    /// Zona attorno alla finestra da cui la si ridimensiona.
    pub grip: i32,
}

impl Style {
    /// Spazio che i pulsanti occupano nella barra del titolo.
    #[must_use]
    pub fn buttons_width(&self) -> i32 {
        3 * self.button_width + 2 * self.button_margin
    }
}
