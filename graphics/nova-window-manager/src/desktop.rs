//! Superfici della scrivania, spazio che riservano ed elenco delle finestre per chi la mostra.

use alloc::vec::Vec;

use nova_display_protocol::{
    Desktops, EventKind, Margins, Message, News, Notification, OpenWindow, Panel, Place, Shortcut,
    Size, WindowId,
};

use crate::geometry::{Screen, sides, whole};
use crate::{Bounds, ClientId, Window, WindowKey, WindowManager};

/// Ogni lato può riservare al massimo questa parte dello schermo: alle finestre deve restare posto.
const MAX_SHARE: i32 = 4;
/// Notifiche che attendono la scrivania. Le altre si perdono.
const MAX_NOTIFICATIONS: usize = 32;

impl WindowManager {
    pub(crate) fn is_desktop(&self, client: ClientId) -> bool {
        self.program(client)
            .is_some_and(|program| program.rights.is_desktop)
    }

    /// Parte di uno schermo libera per le finestre: il primo ha le superfici della scrivania.
    pub(crate) fn work_area(&self, screen: Screen) -> Bounds {
        let area = screen.area;
        if self.screens().first() != Some(&screen) {
            return area;
        }
        let Margins { top, bottom, left } = self.margins;
        let limit = |margin: u16, side: i32| i32::from(margin).min(side / MAX_SHARE);
        let (top, bottom) = (limit(top, area.height), limit(bottom, area.height));
        let left = limit(left, area.width);
        Bounds::new(
            area.x + left,
            area.y + top,
            area.width - left,
            area.height - top - bottom,
        )
    }

    /// Le finestre ingrandite seguono subito lo spazio libero. Quelle aperte prima della scrivania, come
    /// quando il servizio grafico è appena ripartito, prendono il posto che avrebbero avuto.
    pub(crate) fn reserve(&mut self, margins: Margins) {
        if self.margins != margins {
            let is_first = self.margins == Margins::default();
            self.margins = margins;
            if is_first {
                for window in &mut self.windows {
                    window.needs_place |= core::mem::take(&mut window.precedes_desktop);
                }
                self.opened = 0;
                self.place_waiting();
            }
            self.settle_all();
        }
    }

    /// Chi usava il computer è uscito: la sua scrivania non tornerà.
    pub fn end_session(&mut self) {
        self.clear_clipboard();
        self.notifications.clear();
        self.desktops = Desktops::default();
        self.reserve(Margins::default());
    }

    /// Posto di una superficie larga e alta `size`, bordo compreso.
    pub(crate) fn panel_place(&self, panel: Panel, size: Size) -> Bounds {
        let (width, height) = sides(size);
        let Some(screen) = self.screens().first() else {
            return Bounds::new(0, 0, width, height);
        };
        let area = screen.area;
        let border = i32::from(panel.border);
        let gap = i32::from(panel.gap) - border;
        let bottom = area.bottom() - gap - height;
        match panel.place {
            Place::Top => Bounds::new(
                area.x - border,
                area.y + gap,
                area.width + 2 * border,
                height,
            ),
            Place::Bottom => Bounds::new(area.x + (area.width - width) / 2, bottom, width, height),
            Place::Left => {
                let top = self.work_area(*screen).y + gap;
                Bounds::new(area.x + gap, top, width, height)
            }
            Place::Corner => {
                let free = self.work_area(*screen);
                let left = free.right() - gap - width;
                Bounds::new(left, free.bottom() - gap - height, width, height)
            }
            Place::Carried => {
                let (x, y) = whole(self.hand);
                Bounds::new(x - width / 2, y - height / 2, width, height)
            }
            Place::Center => Bounds::new(
                area.x + (area.width - width) / 2,
                area.y + (area.height - height) / 2,
                width,
                height,
            ),
            Place::Free => {
                let free = self.work_area(*screen);
                Bounds::new(
                    free.x + gap,
                    free.y + gap,
                    free.width - 2 * gap,
                    free.height - 2 * gap,
                )
            }
            Place::Menu { x, y }
            | Place::MenuAbove { x, y }
            | Place::Note { x, y }
            | Place::NoteAbove { x, y }
            | Place::Previews { x, y }
            | Place::PreviewsAbove { x, y } => {
                let (x, y) = (i32::from(x), i32::from(y));
                let above = area.height - y - (height - 2 * border);
                let (x, y) = match panel.place {
                    Place::NoteAbove { .. } | Place::PreviewsAbove { .. } => {
                        (x - (width - 2 * border) / 2, above)
                    }
                    Place::MenuAbove { .. } => (x, above),
                    _ => (x, y),
                };
                let right = area.right() + border - width;
                let bottom = area.bottom() + border - height;
                Bounds::new(
                    (area.x + x - border).min(right).max(area.x - border),
                    (area.y + y - border).min(bottom).max(area.y - border),
                    width,
                    height,
                )
            }
        }
    }

    /// Mette una superficie al suo posto, con dimensioni nuove o quelle di prima.
    pub(crate) fn place_panel(&mut self, key: WindowKey, size: Option<Size>) {
        let Some((panel, wanted)) = self.window(key).and_then(|window| window.panel) else {
            return;
        };
        let size = size.unwrap_or(wanted);
        let target = self.panel_place(panel, size);
        if let Some(window) = self.window_mut(key) {
            window.panel = Some((panel, size));
            window.target = target;
        }
        self.configure(key);
    }

    /// Ciò che l'utente trascina segue il puntatore o il dito, e dock e barra sanno dove si trova.
    pub(crate) fn follow_hand(&mut self) {
        self.follow_cargo();
        let is_carried = |window: &Window| {
            let panel = window.panel();
            panel.is_some_and(|panel| panel.place == Place::Carried)
        };
        let carried: Vec<WindowKey> = (self.windows.iter())
            .filter(|window| is_carried(window))
            .map(Window::key)
            .collect();
        let Some(first) = carried.first().copied() else {
            self.carried.clear();
            return;
        };
        for key in carried {
            let place = self.window(key).and_then(|window| window.panel);
            let Some(target) = place.map(|(panel, size)| self.panel_place(panel, size)) else {
                continue;
            };
            if let Some(window) = self.window_mut(key) {
                window.target = target;
            }
        }
        let is_edge = |window: &Window| {
            let panel = window.panel();
            panel.is_some_and(|panel| {
                matches!(panel.place, Place::Top | Place::Bottom | Place::Left)
            })
        };
        let edges = self.windows.iter().filter(|window| is_edge(window));
        let edges = edges.map(Window::key);
        let edges: Vec<WindowKey> = edges.filter(|key| key.client == first.client).collect();
        for key in edges {
            let Some(position) = self.inside(key, self.hand) else {
                continue;
            };
            if self.carried.insert(key, position) != Some(position) {
                self.send_input(key, EventKind::CarriedMoved(position));
            }
        }
    }

    /// Finestra in uso. Una superficie della scrivania non lo è, anche quando ha la tastiera.
    pub fn active(&self) -> Option<WindowKey> {
        self.focus
            .filter(|key| self.window(*key).is_some_and(|window| !window.is_panel()))
    }

    /// L'utente vuole usare la scrivania con la tastiera. Falso se non c'è.
    pub fn call_desktop(&mut self, shortcut: Shortcut) -> bool {
        if self.is_locked {
            return false;
        }
        let desktop = self.clients().find(|client| self.is_desktop(*client));
        let Some(client) = desktop else {
            return false;
        };
        let window = WindowKey {
            client,
            window: WindowId(0),
        };
        self.send_once(window, EventKind::Called(shortcut));
        true
    }

    /// La tastiera torna all'ultima finestra usata.
    pub(crate) fn return_keyboard(&mut self) {
        if self.is_locked {
            self.set_focus(self.guard_window());
            return;
        }
        let last = self.windows().filter(|window| !window.is_panel()).last();
        let last = last.map(Window::key);
        self.set_focus(last);
    }

    pub(crate) fn activate(&mut self, number: u64) {
        let window = self.windows.iter().find(|window| window.number == number);
        if let Some(key) = window.filter(|window| !window.is_panel()).map(Window::key) {
            self.reveal(key);
        }
    }

    /// Chiede a una finestra di chiudersi. A differenza di [`Self::close_requested`] non scollega un programma che non
    /// risponde: lo decide la scrivania con l'utente.
    pub(crate) fn ask_to_close(&mut self, number: u64) {
        let window = self.windows.iter().find(|window| window.number == number);
        if let Some(key) = window.filter(|window| !window.is_panel()).map(Window::key) {
            self.send_once(key, EventKind::CloseRequested);
        }
    }

    /// Un programma ha qualcosa da dire all'utente.
    pub(crate) fn notify(&mut self, client: ClientId, message: Message) {
        let Some(program) = self.program(client) else {
            return;
        };
        if program.rights.can_notify && self.notifications.len() < MAX_NOTIFICATIONS {
            self.notifications.push_back(Notification {
                application: program.number,
                name: program.name,
                message,
            });
        }
    }

    fn describe(&self, window: &Window) -> OpenWindow {
        OpenWindow {
            number: window.number,
            application: self
                .program(window.key.client)
                .map_or(0, |program| program.number),
            is_focused: self.focus == Some(window.key),
            is_maximized: window.is_maximized(),
            is_minimized: window.is_minimized,
            desktop: window.desktop,
            scale: window.scale(),
            title: window.title,
        }
    }

    /// Prossima novità da inviare a un programma: `None` se le conosce tutte, o se non è la
    /// scrivania. Dopo l'invio serve [`Self::news_sent`].
    pub fn news(&self, client: ClientId) -> Option<News> {
        if !self.is_desktop(client) {
            return None;
        }
        let known = self.known(client)?;
        // Anche quelle degli altri desktop.
        let mut current = self
            .windows
            .iter()
            .filter(|window| !window.is_panel() && window.content().is_some());
        let closed = known
            .keys()
            .find(|number| !self.windows.iter().any(|window| window.number == **number));
        if let Some(number) = closed {
            return Some(News::Closed(*number));
        }
        if let Some((_, cargo)) = self.accepted.filter(|(desktop, _)| *desktop == client) {
            return Some(News::Cargo(cargo));
        }
        if let Some(copied) = self.next_copied(client) {
            return Some(News::Copied(copied));
        }
        if self.known_desktops != self.desktops {
            return Some(News::Desktops(self.desktops));
        }
        let changed = current.find_map(|window| {
            let window = self.describe(window);
            (known.get(&window.number) != Some(&window)).then_some(News::Open(window))
        });
        changed.or_else(|| self.notifications.front().copied().map(News::Notified))
    }

    pub fn news_sent(&mut self, client: ClientId, news: &News) {
        let Some(known) = self.known_mut(client) else {
            return;
        };
        match news {
            News::Open(window) => drop(known.insert(window.number, *window)),
            News::Closed(number) => drop(known.remove(number)),
            News::Desktops(desktops) => self.known_desktops = *desktops,
            News::Cargo(_) => self.accepted = None,
            News::Copied(copied) => self.copied_sent(copied.is_some()),
            News::Notified(_) => drop(self.notifications.pop_front()),
        }
    }
}
