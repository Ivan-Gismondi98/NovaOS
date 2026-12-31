use alloc::string::String;
use alloc::vec::Vec;

use nova_theme::{Color, Shadow, TextStyle};

use crate::{Bitmap, Cell, Point, Rect, Writing};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// Sfumatura lineare da sinistra a destra.
    Horizontal(Color, Color),
    /// Sfumatura lineare dall'alto in basso.
    Vertical(Color, Color),
}

/// Operazione di disegno, in pixel logici e nell'ordine di esecuzione.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Ombra o bagliore, solo all'esterno del rettangolo: sotto al vetro non deve vedersi.
    Shadow {
        rect: Rect,
        radius: f32,
        shadow: Shadow,
    },
    /// Sfoca ciò che è già stato disegnato dentro il rettangolo.
    Backdrop {
        rect: Rect,
        radius: f32,
        blur: f32,
    },
    Fill {
        rect: Rect,
        radius: f32,
        paint: Paint,
    },
    /// Contorno interno al rettangolo.
    Stroke {
        rect: Rect,
        radius: f32,
        width: f32,
        color: Color,
    },
    /// Icona per nome. `color` vale per quelle monocromatiche; `None` lascia i colori propri.
    Icon {
        name: &'static str,
        rect: Rect,
        color: Option<Color>,
    },
    /// Icona a colori che cambia dimensione a ogni immagine: si prepara una volta sola, con il lato `side`, e poi si
    /// adatta al rettangolo.
    ScaledIcon {
        name: &'static str,
        rect: Rect,
        side: f32,
    },
    /// Immagine che riempie il rettangolo.
    Image {
        bitmap: Bitmap,
        rect: Rect,
    },
    /// Riga di testo già adattata: il testo è centrato in verticale nell'interlinea.
    Text {
        text: String,
        x: f32,
        y: f32,
        style: TextStyle,
        color: Color,
    },
    /// Tratto di una griglia, con un carattere per ogni cella. `rect` comprende tutte le celle.
    Cells {
        text: String,
        rect: Rect,
        cell: Cell,
        is_bold: bool,
        /// Presente per un solo carattere largo due celle, con la scrittura della sua riga.
        wide: Option<Writing>,
        color: Color,
    },
    /// Riga di testo centrata in orizzontale nel rettangolo.
    CenteredText {
        text: String,
        rect: Rect,
        style: TextStyle,
        color: Color,
    },
    /// Arco di cerchio dentro al quadrato `rect`, in senso orario dall'alto. `share` va da 0 a 1.
    Ring {
        rect: Rect,
        share: f32,
        width: f32,
        color: Color,
    },
    /// Segmento con le estremità arrotondate.
    Line {
        from: Point,
        to: Point,
        width: f32,
        color: Color,
    },
    /// Interno di un poligono. L'ultimo punto si collega al primo.
    Polygon {
        points: Vec<Point>,
        color: Color,
    },
    PushClip {
        rect: Rect,
        radius: f32,
    },
    PopClip,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub commands: Vec<Command>,
}
