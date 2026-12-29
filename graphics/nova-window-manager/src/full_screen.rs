//! Finestre a schermo intero: barra, dock e barra del titolo si nascondono e tornano dal bordo. Vedere la ADR 0268.

use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{Place, Point};

use crate::geometry::{screen_of, whole};
use crate::window::Fill;
use crate::{Screen, Window, WindowKey, WindowManager};

/// Quanto il puntatore deve restare fermo sul bordo per richiamare ciò che è nascosto: chi ci passa sopra, o preme
/// qualcosa lì vicino, non lo sta chiedendo.
const REST: Duration = Duration::from_millis(500);
/// Spostamento, in punti, che conta ancora come restare fermi.
const STILL: i32 = 16;
/// Distanza dal bordo, in punti, da cui si richiama ciò che è nascosto. Un dito non ci arriva con precisione.
const REACH: i32 = 2;
const TOUCH_REACH: i32 = 12;
/// Quanto ci si può allontanare da ciò che è tornato prima che si nasconda.
const LEEWAY: i32 = 16;

/// Che cosa si vede sopra a una finestra a schermo intero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Revealed {
    /// Barra e barra del titolo.
    top: bool,
    bottom: bool,
    left: bool,
    /// Barra e dock, perché un menu è aperto o perché li usa la tastiera.
    all: bool,
}

/// Il puntatore si trova su un bordo.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rest {
    place: (i32, i32),
    since: Duration,
    /// Ha premuto o fatto scorrere qualcosa: prima di richiamare ciò che è nascosto deve allontanarsi e tornare.
    is_over: bool,
}

/// Barra o dock.
fn is_edge(window: &Window) -> bool {
    window
        .panel()
        .is_some_and(|panel| matches!(panel.place, Place::Top | Place::Bottom | Place::Left))
}

impl WindowManager {
    /// Fa occupare a una finestra tutto lo schermo, anche il posto di barra e dock, o la fa tornare com'era.
    pub fn toggle_full_screen(&mut self, key: WindowKey) {
        self.toggle_fill(key, Fill::Screen);
    }

    /// Barra e dock non si vedono finché l'utente non li richiama.
    pub(crate) fn is_veiled(&self, window: &Window) -> bool {
        let Some(Some(revealed)) = self.full_screens.first() else {
            return false;
        };
        let is_revealed = match window.panel().map(|panel| panel.place) {
            Some(Place::Top) => revealed.top,
            Some(Place::Bottom) => revealed.bottom,
            Some(Place::Left) => revealed.left,
            _ => true,
        };
        !is_revealed && !revealed.all
    }

    /// Il puntatore si è mosso: può essersi fermato su un bordo, o averlo lasciato.
    pub(crate) fn follow_rest(&mut self) {
        let is_full = self.full_screens.iter().any(Option::is_some);
        let mut screens = self.screens.iter().enumerate();
        let is_near = screens.any(|(index, screen)| {
            self.sides_near(index == 0, *screen, self.hand, REACH) != Revealed::default()
        });
        if !is_full || !is_near || !self.is_pointer_used() || self.is_touched() {
            self.rest = None;
            return;
        }
        let place = whole(self.hand);
        let is_still = |rest: &Rest| {
            let (x, y) = rest.place;
            rest.is_over || (place.0 - x).abs().max((place.1 - y).abs()) <= STILL
        };
        if !self.rest.as_ref().is_some_and(is_still) {
            self.rest = Some(Rest {
                place,
                since: self.now,
                is_over: self.is_pointer_grabbed(),
            });
        }
    }

    /// L'utente sta usando ciò che ha sotto al puntatore.
    pub(crate) fn end_rest(&mut self) {
        if let Some(rest) = &mut self.rest {
            rest.is_over = true;
        }
    }

    fn has_rested(&self) -> bool {
        self.rest
            .is_some_and(|rest| !rest.is_over && self.now >= rest.since + REST)
    }

    /// Quando va chiamata [`Self::show_edges`], se il puntatore resta fermo sul bordo.
    #[must_use]
    pub fn next_edges(&self) -> Option<Duration> {
        let rest = self.rest.filter(|rest| !rest.is_over)?;
        Some(rest.since + REST)
    }

    /// Mostra barra, titolo o dock se il puntatore è fermo sul loro bordo da abbastanza tempo. Vero se qualcosa è
    /// cambiato.
    pub fn show_edges(&mut self, time: Duration) -> bool {
        if self.next_edges().is_none_or(|end| end > time) {
            return false;
        }
        self.now = time;
        let is_changed = self.update_full_screens();
        if is_changed && !self.is_pointer_grabbed() {
            self.hover();
        }
        // Se qualcosa lo impediva, per esempio un menu, non si riprova di continuo.
        self.end_rest();
        is_changed
    }

    /// Come [`Self::update_full_screens`], e il puntatore può trovarsi sopra ad altro.
    pub(crate) fn follow_full_screens(&mut self) {
        if self.update_full_screens() && !self.is_pointer_grabbed() {
            self.hover();
        }
    }

    /// Nasconde e mostra ciò che serve. Vero se qualcosa è cambiato.
    pub(crate) fn update_full_screens(&mut self) -> bool {
        let screens = self.screens.iter().enumerate();
        let next: Vec<_> = screens
            .map(|(index, screen)| self.revealed(index, *screen))
            .collect();
        self.set_revealed(next)
    }

    fn set_revealed(&mut self, next: Vec<Option<Revealed>>) -> bool {
        let is_changed = self.full_screens != next;
        if next.iter().all(Option::is_none) {
            self.rest = None;
        }
        if is_changed {
            let edges = self.windows.iter().filter(|window| is_edge(window));
            let seen = edges.filter(|window| !self.is_veiled(window));
            let seen: Vec<WindowKey> = seen.map(Window::key).collect();
            self.full_screens = next;
            for key in seen {
                if self
                    .window(key)
                    .is_some_and(|window| self.is_veiled(window))
                {
                    self.leave_window(key);
                }
            }
        }
        let titles = self.screens.iter().zip(&self.full_screens);
        let titles = titles.filter(|(_, revealed)| revealed.is_some_and(|revealed| revealed.top));
        let titles: Vec<(WindowKey, i32)> = titles
            .filter_map(|(screen, _)| Some((self.front(*screen)?.key, self.bar_height(*screen))))
            .collect();
        for window in &mut self.windows {
            let title = titles.iter().find(|(key, _)| *key == window.key);
            window.title_drop = title.map(|(_, drop)| *drop);
        }
        is_changed
    }

    /// Finestra più vicina di uno schermo.
    fn front(&self, screen: Screen) -> Option<&Window> {
        let windows = self.windows().filter(|window| !window.is_panel());
        let here = windows.filter(|window| screen_of(&self.screens, window.target) == Some(screen));
        here.last()
    }

    /// Altezza della barra della scrivania, dove c'è.
    fn bar_height(&self, screen: Screen) -> i32 {
        self.work_area(screen).y - screen.area.y
    }

    /// Altezza di barra e barra del titolo.
    fn header(&self, screen: Screen) -> i32 {
        self.bar_height(screen) + self.style.title_height
    }

    /// Che cosa si deve vedere su uno schermo. `None` se davanti non c'è una finestra a schermo intero.
    fn revealed(&self, index: usize, screen: Screen) -> Option<Revealed> {
        if self.is_covered(screen) || self.front(screen)?.fill() != Some(Fill::Screen) {
            return None;
        }
        let old = self.full_screens.get(index).copied().flatten();
        let old = old.unwrap_or_default();
        let is_first = index == 0;
        let has_panel = |is_wanted: fn(Place) -> bool| {
            let mut panels = self.windows().filter_map(Window::panel);
            is_first && panels.any(|panel| is_wanted(panel.place))
        };
        let has_menu =
            has_panel(|place| matches!(place, Place::Menu { .. } | Place::MenuAbove { .. }));
        let has_previews = has_panel(|place| {
            matches!(place, Place::Previews { .. } | Place::PreviewsAbove { .. })
        });
        let focus = self.focus.and_then(|key| self.window(key));
        let all = has_menu || (is_first && focus.is_some_and(is_edge));
        let is_carrying = self.cargo.is_some() || !self.carried.is_empty();
        let is_busy = (self.is_pointer_grabbed() || self.is_touched()) && !is_carrying;
        if has_menu || has_previews || is_busy {
            return Some(Revealed { all, ..old });
        }
        let reach = if self.is_touched() {
            TOUCH_REACH
        } else if self.is_pointer_used() && (is_carrying || self.has_rested()) {
            REACH
        } else {
            // Di passaggio, o dopo un tocco, resta soltanto ciò che era già tornato.
            0
        };
        let near = self.sides_near(is_first, screen, self.hand, reach);
        let (x, y) = whole(self.hand);
        let is_inside = screen.area.contains(self.hand);
        let mut bounds = self
            .windows
            .iter()
            .filter(|_| is_first)
            .filter_map(|window| {
                let place = window.panel()?.place;
                Some((place, window.content_bounds()))
            });
        let above_dock = bounds
            .clone()
            .filter(|(place, _)| *place == Place::Bottom)
            .map(|(_, bounds)| bounds.y)
            .min();
        let beside_dock = bounds
            .find(|(place, _)| *place == Place::Left)
            .map(|(_, bounds)| bounds.right());
        let stays_top = y < screen.area.y + self.header(screen) + LEEWAY;
        let stays_bottom = above_dock.is_some_and(|top| y >= top - LEEWAY);
        let stays_left = beside_dock.is_some_and(|right| x < right + LEEWAY);
        Some(Revealed {
            top: near.top || (old.top && is_inside && stays_top),
            bottom: near.bottom || (old.bottom && is_inside && stays_bottom),
            left: near.left || (old.left && is_inside && stays_left),
            all,
        })
    }

    /// Lati da cui `point` richiama qualcosa.
    fn sides_near(&self, has_panels: bool, screen: Screen, point: Point, reach: i32) -> Revealed {
        let area = screen.area;
        if !area.contains(point) {
            return Revealed::default();
        }
        let (x, y) = whole(point);
        let has = |wanted: Place| {
            let mut panels = self.windows.iter().filter_map(Window::panel);
            has_panels && panels.any(|panel| panel.place == wanted)
        };
        Revealed {
            top: y < area.y + reach,
            bottom: y >= area.bottom() - reach && has(Place::Bottom),
            left: x < area.x + reach && has(Place::Left),
            all: false,
        }
    }

    /// Un dito si è appoggiato sul bordo e ha richiamato ciò che era nascosto: il programma non lo riceve.
    pub(crate) fn touch_reveals(&mut self, position: Point) -> bool {
        let screens = self.screens.iter().zip(&self.full_screens).enumerate();
        let found = screens.into_iter().find_map(|(index, (screen, old))| {
            let old = (*old)?;
            let near = self.sides_near(index == 0, *screen, position, TOUCH_REACH);
            let is_new = near.top && !old.top
                || !old.all && (near.bottom && !old.bottom || near.left && !old.left);
            let revealed = Revealed {
                top: old.top || near.top,
                bottom: old.bottom || near.bottom,
                left: old.left || near.left,
                all: old.all,
            };
            is_new.then_some((index, revealed))
        });
        let Some((index, revealed)) = found else {
            return false;
        };
        let mut next = self.full_screens.clone();
        next[index] = Some(revealed);
        self.set_revealed(next)
    }
}
