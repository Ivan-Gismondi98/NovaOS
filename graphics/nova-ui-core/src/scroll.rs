//! Zone che scorrono in verticale.

use nova_theme::base;

use crate::frame::{Element, snap};
use crate::node::Kind;
use crate::{Action, Frame, Point, Rect, WidgetId};

/// Larghezza riservata alla barra di scorrimento.
pub(crate) const SCROLL_BAR: f32 = 12.0;
const THUMB_WIDTH: f32 = 6.0;
const MINIMUM_THUMB: f32 = 32.0;
/// Spazio lasciato attorno al componente portato in vista, anche per il contorno del focus.
const REVEAL_MARGIN: f32 = base::SPACE_2;

impl Element {
    /// Parte nascosta in alto. Zero per gli altri componenti.
    pub(crate) fn scroll_offset(&self) -> f32 {
        match self.kind {
            Kind::Scroll { offset, .. } => offset,
            _ => 0.0,
        }
    }

    fn scroll_maximum(&self) -> f32 {
        (self.extent - self.rect.height).max(0.0)
    }

    pub(crate) fn is_on_bar(&self, point: Point) -> bool {
        self.scroll_maximum() > 0.0 && point.x >= self.rect.right() - SCROLL_BAR
    }

    /// Cursore della barra di scorrimento. Assente se tutto il contenuto è visibile.
    pub(crate) fn scroll_thumb(&self) -> Option<Rect> {
        let maximum = self.scroll_maximum();
        if maximum <= 0.0 {
            return None;
        }
        let rect = self.rect;
        let height = (rect.height * rect.height / self.extent)
            .max(MINIMUM_THUMB)
            .min(rect.height);
        let height = snap(height);
        Some(Rect::new(
            rect.right() - (SCROLL_BAR + THUMB_WIDTH) / 2.0,
            snap(rect.y + (rect.height - height) * self.scroll_offset() / maximum),
            THUMB_WIDTH,
            height,
        ))
    }

    /// Scorrimento che porta in `top` l'inizio del cursore della barra.
    pub(crate) fn scroll_for_thumb(&self, top: f32) -> Option<Action> {
        let thumb = self.scroll_thumb()?;
        let free = self.rect.height - thumb.height;
        let share = if free > 0.0 {
            (top - self.rect.y) / free
        } else {
            0.0
        };
        self.scroll_to(share * self.scroll_maximum())
    }

    /// `None` se non cambia nulla.
    fn scroll_to(&self, offset: f32) -> Option<Action> {
        let offset = offset.clamp(0.0, self.scroll_maximum());
        (offset != self.scroll_offset()).then_some(Action::Scroll(self.id?, offset))
    }
}

impl Frame {
    /// Scorre la zona sotto a un punto. Un valore positivo mostra ciò che sta in basso.
    pub fn scroll_at(&self, point: Point, amount: f32) -> Option<Action> {
        let layer = self
            .layer_at(point)
            .filter(|layer| self.is_reachable(*layer))?;
        // La zona più interna che può ancora muoversi.
        self.elements.iter().rev().find_map(|element| {
            let is_under = element.layer == layer
                && matches!(element.kind, Kind::Scroll { .. })
                && element.rect.contains(point)
                && element.clip.is_none_or(|clip| clip.contains(point));
            is_under.then(|| element.scroll_to(element.scroll_offset() + amount))?
        })
    }

    /// Scorre quanto basta a mostrare un componente, per esempio quello che ha ricevuto il focus.
    pub fn reveal(&self, id: WidgetId) -> Option<Action> {
        let element = self.find(id)?;
        let area = self.scroll_around(element)?;
        let (view, offset) = (area.rect, area.scroll_offset());
        let (top, bottom) = (
            element.rect.y - REVEAL_MARGIN - view.y,
            element.rect.bottom() + REVEAL_MARGIN - view.bottom(),
        );
        if top < 0.0 {
            area.scroll_to(offset + top)
        } else if bottom > 0.0 {
            // Di un componente più alto della zona si mostra l'inizio.
            area.scroll_to(offset + bottom.min(top))
        } else {
            None
        }
    }

    /// Scorre di una pagina la zona che contiene il focus, oppure la prima.
    pub(crate) fn scroll_page(&self, focus: Option<WidgetId>, backward: bool) -> Option<Action> {
        let area = focus
            .and_then(|id| self.scroll_around(self.find(id)?))
            .or_else(|| {
                self.elements.iter().find(|element| {
                    matches!(element.kind, Kind::Scroll { .. }) && self.is_reachable(element.layer)
                })
            })?;
        // Una riga resta visibile, per non perdere il segno.
        let page = (area.rect.height - base::SIZE_CONTROL).max(base::SIZE_CONTROL);
        area.scroll_to(area.scroll_offset() + if backward { -page } else { page })
    }

    fn scroll_around(&self, element: &Element) -> Option<&Element> {
        let mut parent = element.parent;
        while let Some(other) = parent.and_then(|index| self.elements.get(index)) {
            if matches!(other.kind, Kind::Scroll { .. }) {
                return Some(other);
            }
            parent = other.parent;
        }
        None
    }
}
