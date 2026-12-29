//! Superfici: le parti con cui un programma compone le proprie finestre.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::Cell;

use nova_display_protocol::{Scale, Size, Title, WindowId};

use crate::pixels::{Format, Picture, Rect};

/// Memoria del programma in cui disegna.
pub(crate) struct Pool<F> {
    pub(crate) file: F,
    pub(crate) length: Cell<u64>,
}

/// Immagine nella memoria del programma.
pub(crate) struct Buffer<F> {
    pub(crate) pool: Rc<Pool<F>>,
    pub(crate) offset: u64,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) stride: u64,
    pub(crate) format: Format,
}

/// Zone di una regione, da aggiungere (vero) o da togliere, nell'ordine.
pub(crate) type Region = Vec<(bool, Rect)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    None,
    Window(Box<Window>),
    /// Menu o suggerimento, dentro la finestra di un'altra superficie.
    Popup {
        parent: u32,
        /// Chiede la tastiera, e si chiude con un clic altrove.
        is_grabbing: bool,
        size: (i32, i32),
    },
    Part {
        parent: u32,
    },
    /// Segue il puntatore durante un trascinamento, dentro la finestra in cui è cominciato.
    Icon {
        parent: u32,
    },
    /// La sua immagine non si usa: NOVA OS ha i propri puntatori.
    Cursor,
}

/// Una finestra. Quella di NOVA OS si apre con la prima immagine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    pub(crate) id: WindowId,
    pub(crate) title: Title,
    pub(crate) minimum: Option<Size>,
    pub(crate) is_open: bool,
    /// Dimensioni e ingrandimento decisi da NOVA OS.
    pub(crate) place: Option<(Size, Scale)>,
    /// Ultime dimensioni che il programma ha scelto da sé, già chieste.
    pub(crate) asked: Option<(i32, i32)>,
    pub(crate) is_focused: bool,
}

/// Oggetti con cui il programma gestisce una finestra o un menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shell {
    /// `xdg_surface`.
    pub(crate) surface: u32,
    /// `xdg_toplevel` o `xdg_popup`, zero prima della scelta.
    pub(crate) role: u32,
    /// Il programma ha già ricevuto le prime dimensioni.
    pub(crate) is_configured: bool,
}

/// Cambiamenti che valgono solo da `wl_surface.commit`.
#[derive(Default)]
pub(crate) struct Pending {
    /// Immagine nuova; zero la toglie.
    pub(crate) buffer: Option<u32>,
    pub(crate) scale: Option<i32>,
    pub(crate) offset: (i32, i32),
    pub(crate) geometry: Option<Rect>,
    /// Zone cambiate, in punti e in pixel dell'immagine.
    pub(crate) damage: Rect,
    pub(crate) buffer_damage: Rect,
    /// Da avvisare quando l'immagine è sullo schermo.
    pub(crate) callbacks: Vec<u32>,
    pub(crate) input: Option<Option<Region>>,
}

pub(crate) struct Surface {
    pub(crate) role: Role,
    pub(crate) shell: Option<Shell>,
    pub(crate) pending: Pending,
    pub(crate) picture: Option<Picture>,
    /// Pixel dell'immagine per ogni punto.
    pub(crate) scale: i32,
    /// Parte che conta come finestra, senza le ombre.
    pub(crate) geometry: Option<Rect>,
    pub(crate) callbacks: Vec<u32>,
    /// Dove riceve il puntatore. `None` ovunque.
    pub(crate) input: Option<Region>,
    /// Superfici disegnate sotto e sopra, dalla più lontana.
    pub(crate) below: Vec<u32>,
    pub(crate) above: Vec<u32>,
    /// Posizione rispetto alla superficie che la contiene.
    pub(crate) position: (i32, i32),
    /// Spostamento dell'immagine trascinata rispetto al puntatore.
    pub(crate) offset: (i32, i32),
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            role: Role::None,
            shell: None,
            pending: Pending::default(),
            picture: None,
            scale: 1,
            geometry: None,
            callbacks: Vec::new(),
            input: None,
            below: Vec::new(),
            above: Vec::new(),
            position: (0, 0),
            offset: (0, 0),
        }
    }
}

impl Surface {
    /// Dimensioni in punti.
    pub(crate) fn size(&self) -> (i32, i32) {
        let size = self.picture.as_ref();
        size.map_or((0, 0), |picture| {
            (picture.width / self.scale, picture.height / self.scale)
        })
    }

    /// La parte che conta come finestra. Senza una scelta è tutta l'immagine.
    pub(crate) fn window_geometry(&self) -> Rect {
        let (width, height) = self.size();
        let whole = Rect::sized(width, height);
        let chosen = self.geometry.map(|geometry| geometry.within(whole));
        chosen
            .filter(|geometry| !geometry.is_empty())
            .unwrap_or(whole)
    }

    pub(crate) fn accepts(&self, x: i32, y: i32) -> bool {
        let (width, height) = self.size();
        Rect::sized(width, height).contains(x, y)
            && self.input.as_ref().is_none_or(|region| {
                let last = region.iter().rev().find(|(_, area)| area.contains(x, y));
                last.is_some_and(|(is_added, _)| *is_added)
            })
    }

    pub(crate) fn parent(&self) -> Option<u32> {
        match self.role {
            Role::Popup { parent, .. } | Role::Part { parent } | Role::Icon { parent } => {
                Some(parent)
            }
            _ => None,
        }
    }
}

/// Dove mettere un menu, vedere `xdg_positioner`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Positioner {
    pub(crate) size: (i32, i32),
    pub(crate) anchor_area: Rect,
    pub(crate) anchor: u32,
    pub(crate) gravity: u32,
    pub(crate) adjustment: u32,
    pub(crate) offset: (i32, i32),
}

impl Positioner {
    /// Posizione e dimensioni, dentro `bounds` se è possibile: un menu non può uscire dalla propria finestra.
    pub(crate) fn place(&self, bounds: Rect) -> Rect {
        const FLIP: [u32; 2] = [4, 8];
        let horizontal = self.axis(self.anchor, self.gravity, false);
        let vertical = self.axis(self.anchor, self.gravity, true);
        let fits = |start: i32, length: i32, low: i32, high: i32| {
            start >= low && start.saturating_add(length) <= high
        };
        let choose = |start: i32, length: i32, low: i32, high: i32, flipped: Option<i32>| {
            if fits(start, length, low, high) {
                return start;
            }
            if let Some(flipped) = flipped.filter(|start| fits(*start, length, low, high)) {
                return flipped;
            }
            // Si sposta quanto basta. Se è troppo grande si vede dall'inizio.
            start.min(high.saturating_sub(length)).max(low)
        };
        let flip = |index: usize, is_vertical: bool| {
            (self.adjustment & FLIP[index] != 0).then(|| {
                let (anchor, gravity) = (
                    opposite(self.anchor, is_vertical),
                    opposite(self.gravity, is_vertical),
                );
                self.axis(anchor, gravity, is_vertical)
            })
        };
        let (width, height) = self.size;
        let x = choose(horizontal, width, bounds.x, bounds.right(), flip(0, false));
        let y = choose(vertical, height, bounds.y, bounds.bottom(), flip(1, true));
        Rect::new([x, y, width, height])
    }

    fn axis(&self, anchor: u32, gravity: u32, is_vertical: bool) -> i32 {
        let area = self.anchor_area;
        let (start, length, size, offset) = if is_vertical {
            (area.y, area.height, self.size.1, self.offset.1)
        } else {
            (area.x, area.width, self.size.0, self.offset.0)
        };
        let anchored = match side(anchor, is_vertical) {
            Side::Start => start,
            Side::Middle => start.saturating_add(length / 2),
            Side::End => start.saturating_add(length),
        };
        let shift = match side(gravity, is_vertical) {
            Side::Start => -size,
            Side::Middle => -size / 2,
            Side::End => 0,
        };
        anchored.saturating_add(shift).saturating_add(offset)
    }
}

enum Side {
    Start,
    Middle,
    End,
}

/// Lati di un codice: alto, basso, sinistra, destra e i quattro angoli.
fn side(code: u32, is_vertical: bool) -> Side {
    let (starts, ends) = if is_vertical {
        ([1, 5, 7], [2, 6, 8])
    } else {
        ([3, 5, 6], [4, 7, 8])
    };
    if starts.contains(&code) {
        Side::Start
    } else if ends.contains(&code) {
        Side::End
    } else {
        Side::Middle
    }
}

fn opposite(code: u32, is_vertical: bool) -> u32 {
    let pairs = if is_vertical {
        [(1, 2), (5, 6), (7, 8)]
    } else {
        [(3, 4), (5, 7), (6, 8)]
    };
    let pair = pairs.iter().find(|(a, b)| code == *a || code == *b);
    pair.map_or(code, |(a, b)| if code == *a { *b } else { *a })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_stay_in_their_window() {
        let bounds = Rect::sized(200, 100);
        // Sotto a un pulsante, allineato a sinistra.
        let mut menu = Positioner {
            size: (50, 40),
            anchor_area: Rect::new([10, 10, 30, 20]),
            anchor: 6,
            gravity: 8,
            adjustment: 4 | 8,
            offset: (0, 2),
        };
        assert_eq!(menu.place(bounds), Rect::new([10, 32, 50, 40]));
        // In fondo alla finestra si apre verso l'alto.
        menu.anchor_area.y = 70;
        menu.offset = (0, 0);
        assert_eq!(menu.place(bounds), Rect::new([10, 30, 50, 40]));
        // A destra si sposta quanto serve.
        menu.anchor_area.x = 180;
        menu.adjustment = 0;
        assert_eq!(menu.place(bounds), Rect::new([150, 60, 50, 40]));
        menu.size = (500, 500);
        assert_eq!(menu.place(bounds), Rect::new([0, 0, 500, 500]));
    }

    #[test]
    fn a_region_can_have_holes() {
        let mut surface = Surface {
            picture: Picture::new(20, 20),
            ..Surface::default()
        };
        assert!(surface.accepts(19, 19) && !surface.accepts(20, 0));
        surface.scale = 2;
        assert!(!surface.accepts(10, 0));
        let hole = Rect::sized(5, 5);
        surface.input = Some(alloc::vec![(true, Rect::sized(9, 9)), (false, hole)]);
        assert!(surface.accepts(6, 6) && !surface.accepts(1, 1) && !surface.accepts(9, 9));
        surface.input = Some(Vec::new());
        assert!(!surface.accepts(6, 6));
    }
}
