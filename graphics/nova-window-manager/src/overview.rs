//! Anteprime delle finestre nelle superfici della scrivania. La panoramica copre le finestre, il pannello accanto al dock
//! le lascia visibili.

use nova_display_protocol::{Place, Slot};

use crate::{Bounds, Screen, Window, WindowKey, WindowManager};

impl WindowManager {
    /// Superficie che copre le finestre, quando è visibile.
    pub(crate) fn overview(&self) -> Option<&Window> {
        self.windows().find(|window| {
            let panel = window.panel();
            panel.is_some_and(|panel| panel.place == Place::Free)
        })
    }

    /// Le finestre di questo schermo lasciano il posto alla panoramica, che sta sul primo.
    pub fn is_covered(&self, screen: Screen) -> bool {
        self.overview().is_some() && self.screens().first() == Some(&screen)
    }

    /// Anteprime di una superficie: ogni finestra, dove va disegnata, in punti e con le sue proporzioni, e l'angolo del
    /// riquadro che deve restare libero.
    pub fn previews(&self, panel: WindowKey) -> impl Iterator<Item = (&Window, Bounds, Bounds)> {
        let panel = self.windows().find(|window| {
            let place = window.panel().map(|panel| panel.place);
            window.key == panel && place.is_some_and(Place::has_previews)
        });
        let slots = panel.map(|panel| {
            let area = panel.content_bounds();
            let slots = panel.previews.slots();
            slots.filter_map(move |slot| {
                // Anche quelle degli altri desktop.
                let window = self
                    .windows
                    .iter()
                    .find(|window| window.number == slot.number && !window.is_panel())?;
                window.content()?;
                let bounds = fitted(slot, area, window.content_bounds())?;
                Some((window, bounds, corner(slot, area)))
            })
        });
        slots.into_iter().flatten()
    }
}

/// Angolo libero di un riquadro, vuoto se l'anteprima lo copre tutto.
fn corner(slot: Slot, area: Bounds) -> Bounds {
    let [x, y, width, height, corner] =
        [slot.x, slot.y, slot.width, slot.height, slot.corner].map(i32::from);
    let (right, bottom) = (area.x + x + width, area.y + y + height);
    Bounds::new(right - corner, bottom - corner, corner, corner)
}

/// Finestra al centro di un riquadro, senza ingrandirla. `None` se il riquadro esce dalla superficie.
fn fitted(slot: Slot, area: Bounds, window: Bounds) -> Option<Bounds> {
    let [x, y, width, height] = [slot.x, slot.y, slot.width, slot.height].map(i32::from);
    if width == 0 || height == 0 || x + width > area.width || y + height > area.height {
        return None;
    }
    // Lati a un numero intero di punti, mai vuoti.
    let scaled = |side: i32, numerator: i32, denominator: i32| {
        let side = i64::from(side) * i64::from(numerator) / i64::from(denominator.max(1));
        (side as i32).max(1)
    };
    let (mut fit_width, mut fit_height) = (window.width, window.height);
    if fit_width > width {
        fit_height = scaled(fit_height, width, fit_width);
        fit_width = width;
    }
    if fit_height > height {
        fit_width = scaled(fit_width, height, fit_height);
        fit_height = height;
    }
    Some(Bounds::new(
        area.x + x + (width - fit_width) / 2,
        area.y + y + (height - fit_height) / 2,
        fit_width,
        fit_height,
    ))
}
