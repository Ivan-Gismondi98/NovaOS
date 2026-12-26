//! Disposizione della Desktop Shell scelta dall'utente e sua modifica.

use nova_theme::base;
use nova_ui_core::{Layer, LayerColor, LayerStyle, Point, Rect, WidgetId};

use crate::desktop::{DOCK, QUICK, SIDE_DOCK};

/// Passo della griglia di allineamento, in pixel logici.
const GRID: f32 = 8.0;
/// Quanto un componente si può allargare rispetto alla misura del tema.
pub const MAX_GROWTH: f32 = 1.6;
const COMPONENTS: [WidgetId; 3] = [DOCK, SIDE_DOCK, QUICK];

/// Scelte per un componente. `None` segue il tema.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adjustment {
    pub position: Option<Point>,
    /// Rapporto con la larghezza del tema, da 1 a [`MAX_GROWTH`].
    pub growth: Option<f32>,
    pub opacity: Option<f32>,
    pub radius: Option<f32>,
    pub color: Option<LayerColor>,
    pub hidden: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Arrangement {
    items: [Adjustment; COMPONENTS.len()],
}

impl Arrangement {
    pub fn get(&self, id: WidgetId) -> Adjustment {
        index(id).map_or_else(Adjustment::default, |index| self.items[index])
    }

    pub fn is_hidden(&self, id: WidgetId) -> bool {
        self.get(id).hidden
    }

    /// Larghezza minima e massima del componente, che ora è largo `width`.
    pub fn width_limits(width: f32, adjustment: Adjustment) -> (f32, f32) {
        let natural = width / adjustment.growth.unwrap_or(1.0);
        (natural, natural * MAX_GROWTH)
    }

    /// Applica le scelte a un livello disposto secondo il tema, senza farlo uscire dallo schermo.
    pub fn apply(&self, layer: &mut Layer, width: f32, height: f32, top: f32) {
        if index(layer.id).is_none() {
            return;
        }
        let adjustment = self.get(layer.id);
        let center = layer.rect.center().x;
        if let Some(growth) = adjustment.growth {
            layer.rect.width = (layer.rect.width * growth).min(width - 2.0 * GRID);
            layer.rect.x = center - layer.rect.width / 2.0;
        }
        if let Some(position) = adjustment.position {
            layer.rect.x = position.x;
            layer.rect.y = position.y.clamp(top, height - base::SIZE_HIT_MIN);
        }
        layer.rect.x = layer.rect.x.min(width - layer.rect.width - GRID).max(GRID);
        layer.style = LayerStyle {
            radius: adjustment.radius,
            opacity: adjustment.opacity,
            color: adjustment.color,
        };
    }
}

fn index(id: WidgetId) -> Option<usize> {
    COMPONENTS.iter().position(|component| *component == id)
}

/// Che cosa si sta trascinando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Body,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    handle: Handle,
    start: Rect,
    /// Larghezza minima e massima, calcolate all'inizio.
    limits: (f32, f32),
    /// Da ripristinare se il trascinamento viene annullato.
    before: Arrangement,
}

/// Modifica in corso: la disposizione attiva cambia solo alla conferma.
#[derive(Clone, Copy, Debug)]
pub struct Editor {
    pub arrangement: Arrangement,
    pub selected: WidgetId,
    drag: Option<Drag>,
}

impl Editor {
    pub fn new(arrangement: Arrangement, selected: WidgetId) -> Self {
        Self {
            arrangement,
            selected,
            drag: None,
        }
    }

    pub fn current(&self) -> Adjustment {
        self.arrangement.get(self.selected)
    }

    pub fn current_mut(&mut self) -> &mut Adjustment {
        let index = index(self.selected).unwrap_or_default();
        &mut self.arrangement.items[index]
    }

    /// Inizia a trascinare il componente scelto, che occupa `start`.
    pub fn grab(&mut self, origin: Point, start: Rect) {
        let reach = base::SIZE_HIT_MIN / 2.0;
        let handle = if (origin.x - start.x).abs() <= reach {
            Handle::Left
        } else if (origin.x - start.right()).abs() <= reach {
            Handle::Right
        } else {
            Handle::Body
        };
        self.drag = Some(Drag {
            handle,
            start,
            limits: Arrangement::width_limits(start.width, self.current()),
            before: self.arrangement,
        });
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn drag(&mut self, offset: Point, screen: Rect) {
        if let Some(drag) = self.drag {
            self.shift(drag.handle, drag.start, drag.limits, offset, screen);
        }
    }

    pub fn finish_drag(&mut self) {
        self.drag = None;
    }

    pub fn cancel_drag(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.arrangement = drag.before;
        }
    }

    /// Sposta o ridimensiona il componente scelto, che all'inizio occupa `start`, senza
    /// farlo uscire da `screen`.
    pub fn shift(
        &mut self,
        handle: Handle,
        start: Rect,
        (minimum, maximum): (f32, f32),
        offset: Point,
        screen: Rect,
    ) {
        let mut rect = start;
        let area = screen.inset(GRID);
        match handle {
            Handle::Body => {
                rect.x = align(start.x + offset.x)
                    .min(area.right() - start.width)
                    .max(area.x);
                rect.y = align(start.y + offset.y)
                    .min(area.bottom() - start.height)
                    .max(area.y);
            }
            Handle::Right => {
                rect.width = (start.width + offset.x)
                    .min(area.right() - start.x)
                    .clamp(minimum, maximum);
            }
            Handle::Left => {
                rect.width = (start.width - offset.x)
                    .min(start.right() - area.x)
                    .clamp(minimum, maximum);
                rect.x = start.right() - rect.width;
            }
        }
        let current = self.current_mut();
        current.position = Some(Point {
            x: rect.x,
            y: rect.y,
        });
        if handle != Handle::Body {
            current.growth = Some(rect.width / minimum);
        }
    }
}

fn align(value: f32) -> f32 {
    (value / GRID).round() * GRID
}

pub fn overlaps(first: Rect, second: Rect) -> bool {
    first.x < second.right()
        && second.x < first.right()
        && first.y < second.bottom()
        && second.y < first.bottom()
}
