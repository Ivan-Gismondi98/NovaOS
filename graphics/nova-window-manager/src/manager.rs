use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::control::Program;
use nova_display_protocol::{
    Appearance, Area, Event, EventKind, Point, Refusal, Request, Size, WindowId,
};

use crate::geometry::{screen_near, screen_of, sides};
use crate::input::{Pointer, Touch};
use crate::outbox::{MAX_WAITING, Outbox};
use crate::sharing::Sharing;
use crate::window::{Misuse, Released};
use crate::{Bounds, ClientId, Edges, MemoryId, Screen, Style, Window, WindowKey};

pub const MAX_CLIENTS: usize = 16;
/// Finestre di tutti i programmi.
pub const MAX_WINDOWS: usize = 64;
/// Finestre di un programma: uno solo non deve occupare tutti i posti.
const MAX_CLIENT_WINDOWS: usize = 32;
/// Parte della barra del titolo che resta sempre raggiungibile, in punti, senza contare i pulsanti.
const REACHABLE: i32 = 48;
/// Distanza tra due finestre aperte una dopo l'altra, in punti.
const CASCADE: i32 = 32;
/// Eventi in attesa di un programma, di qualunque tipo. Chi rispetta il protocollo resta molto sotto.
const MAX_BACKLOG: usize = 2 * MAX_WAITING;
/// Tempo per rispondere a un controllo.
const RESPONSE_LIMIT: Duration = Duration::from_secs(5);

/// Il programma non ha rispettato il protocollo: va chiamato [`WindowManager::disconnect`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Violation;

impl From<Misuse> for Violation {
    fn from(_: Misuse) -> Self {
        Self
    }
}

/// Finestra con una nuova immagine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    pub window: WindowKey,
    /// Zone cambiate, in pixel dell'immagine.
    pub areas: Vec<Area>,
}

#[derive(Debug)]
struct Client {
    program: Program,
    outbox: Outbox,
    /// Istante dell'ultimo controllo senza risposta.
    pinged: Option<Duration>,
}

#[derive(Debug)]
pub struct WindowManager {
    pub(crate) style: Style,
    screens: Vec<Screen>,
    /// Aspetto comunicato ai programmi.
    appearance: Option<Appearance>,
    clients: BTreeMap<ClientId, Client>,
    /// Dalla più lontana alla più vicina.
    pub(crate) windows: Vec<Window>,
    pub(crate) focus: Option<WindowKey>,
    /// Tasti premuti nella finestra con il focus.
    pub(crate) keys: Vec<u16>,
    pub(crate) pointer: Pointer,
    pub(crate) touch: Touch,
    pub(crate) sharing: Sharing,
    disconnected: Vec<ClientId>,
    /// Ultimo numero assegnato a un programma o a una memoria.
    last_number: u64,
    /// Ultimo istante comunicato.
    pub(crate) now: Duration,
    opened: i32,
}

impl WindowManager {
    pub fn new(style: Style, screens: Vec<Screen>) -> Self {
        Self {
            style,
            screens,
            appearance: None,
            clients: BTreeMap::new(),
            windows: Vec::new(),
            focus: None,
            keys: Vec::new(),
            pointer: Pointer::default(),
            touch: Touch::default(),
            sharing: Sharing::default(),
            disconnected: Vec::new(),
            last_number: 0,
            now: Duration::ZERO,
            opened: 0,
        }
    }

    fn number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    /// `None` se i programmi sono già [`MAX_CLIENTS`].
    pub fn connect(&mut self, program: Program) -> Option<ClientId> {
        if self.clients.len() >= MAX_CLIENTS {
            return None;
        }
        let client = ClientId(self.number());
        let mut outbox = Outbox::default();
        if let Some(appearance) = self.appearance {
            outbox.style(appearance);
        }
        let new = Client {
            program,
            outbox,
            pinged: None,
        };
        self.clients.insert(client, new);
        Some(client)
    }

    pub(crate) fn program(&self, client: ClientId) -> Option<&Program> {
        self.clients.get(&client).map(|client| &client.program)
    }

    /// Il programma è terminato oppure ha violato il protocollo.
    pub fn disconnect(&mut self, client: ClientId) {
        self.clients.remove(&client);
        self.sharing.disconnect(client);
        let mut keys = self.windows_of(client);
        // Dalla più lontana, così il focus non passa da una all'altra.
        for key in keys.drain(..) {
            self.remove(key);
        }
    }

    fn windows_of(&self, client: ClientId) -> Vec<WindowKey> {
        self.windows
            .iter()
            .map(Window::key)
            .filter(|key| key.client == client)
            .collect()
    }

    /// Esegue una richiesta. Quelle con una memoria passano da [`Self::attach`], [`Self::copy`],
    /// [`Self::paste`] e [`Self::request_capture`].
    pub fn request(&mut self, client: ClientId, request: &Request) -> Result<(), Violation> {
        if !self.clients.contains_key(&client) {
            return Ok(());
        }
        let key = |window: WindowId| WindowKey { client, window };
        match *request {
            Request::Open {
                window,
                size,
                minimum,
                title,
            } => {
                let key = key(window);
                if self.window(key).is_some() {
                    return Err(Violation);
                }
                if self.windows.len() >= MAX_WINDOWS
                    || self.windows_of(client).len() >= MAX_CLIENT_WINDOWS
                {
                    self.send(key, EventKind::Refused(Refusal::Full));
                    return Ok(());
                }
                // Barra e pulsanti devono restare utilizzabili.
                let least = REACHABLE + 2 * self.style.button_width;
                let (width, height) = sides(minimum);
                let minimum = crate::geometry::size(width.max(least), height);
                let target = self.first_place(size, minimum);
                let mut window = Window::new(key, title, minimum, target);
                window.needs_place = self.screens.is_empty();
                self.windows.push(window);
                self.configure(key);
            }
            Request::Close(window) => self.remove(key(window)),
            Request::SetTitle(window, title) => {
                if let Some(window) = self.window_mut(key(window)) {
                    window.title = title;
                }
            }
            Request::Resize(window, size) => {
                let key = key(window);
                if let Some(window) = self.window_mut(key)
                    && !window.is_maximized()
                {
                    let (width, height) = sides(size);
                    let (least_width, least_height) = sides(window.minimum);
                    window.target.width = width.max(least_width);
                    window.target.height = height.max(least_height);
                    window.holds_right = false;
                    window.holds_bottom = false;
                    self.configure(key);
                }
            }
            Request::Attach(..) | Request::Copy(_) | Request::Paste | Request::Capture(_) => {
                return Err(Violation);
            }
            Request::Present(window, image, ref damage) => {
                let key = key(window);
                if let Some(window) = self.window_mut(key)
                    && let Some(replaced) = window.present(image, damage)?
                {
                    self.return_image(key, replaced);
                }
            }
            Request::SetCursor(window, cursor) => {
                if let Some(window) = self.window_mut(key(window)) {
                    window.cursor = cursor;
                }
            }
            Request::Pong => {
                if let Some(client) = self.clients.get_mut(&client) {
                    client.pinged = None;
                }
            }
        }
        self.check_backlog(client)
    }

    /// Un programma che continua a chiedere senza leggere le risposte non deve occupare altra memoria.
    pub(crate) fn check_backlog(&self, client: ClientId) -> Result<(), Violation> {
        match self.clients.get(&client) {
            Some(client) if client.outbox.length() > MAX_BACKLOG => Err(Violation),
            _ => Ok(()),
        }
    }

    /// Accetta una memoria lunga `length` byte. `None` se la finestra non esiste più.
    pub fn attach(
        &mut self,
        client: ClientId,
        window: WindowId,
        configuration: u32,
        length: usize,
    ) -> Result<Option<MemoryId>, Violation> {
        let key = WindowKey { client, window };
        let memory = MemoryId(self.number());
        let Some(window) = self.window_mut(key) else {
            return Ok(None);
        };
        window.attach(configuration, memory, length)?;
        // Nel frattempo le dimensioni possono essere cambiate ancora.
        self.configure(key);
        self.check_backlog(client)?;
        Ok(Some(memory))
    }

    /// Quando diventa falso la memoria si può togliere: vale dopo [`Self::attach`], [`Self::compose`],
    /// la chiusura di una finestra o la fine di un programma.
    pub fn is_used(&self, memory: MemoryId) -> bool {
        self.windows.iter().any(|window| window.uses(memory))
    }

    /// Rende visibili le ultime immagini presentate. Le precedenti tornano ai programmi, quindi chi
    /// disegna non deve più leggerle.
    pub fn compose(&mut self, time: Duration) -> Vec<Changed> {
        self.now = time;
        let mut changed = Vec::new();
        let mut released = Vec::new();
        let mut appeared = Vec::new();
        for window in &mut self.windows {
            let is_new = window.content().is_none();
            let Some((areas, image)) = window.compose() else {
                continue;
            };
            changed.push(Changed {
                window: window.key,
                areas,
            });
            released.extend(image.map(|image| (window.key, image)));
            if is_new {
                appeared.push(window.key);
            }
        }
        for (window, image) in released {
            self.return_image(window, image);
        }
        for window in appeared {
            self.appear(window);
        }
        if !changed.is_empty() {
            // Le finestre possono essere comparse o aver cambiato dimensioni sotto il puntatore.
            self.hover_if_idle();
        }
        changed
    }

    /// Le immagini rese visibili da [`Self::compose`] sono arrivate sullo schermo.
    pub fn shown(&mut self, time: Duration) {
        for key in self.windows.iter().map(Window::key).collect::<Vec<_>>() {
            if let Some(window) = self.window_mut(key)
                && core::mem::take(&mut window.awaits_shown)
            {
                self.send(key, EventKind::Shown(time));
            }
        }
    }

    /// Finestre visibili, dalla più lontana alla più vicina.
    pub fn windows(&self) -> impl Iterator<Item = &Window> {
        self.windows
            .iter()
            .filter(|window| window.content().is_some())
    }

    pub fn window(&self, key: WindowKey) -> Option<&Window> {
        self.windows.iter().find(|window| window.key == key)
    }

    fn window_mut(&mut self, key: WindowKey) -> Option<&mut Window> {
        self.windows.iter_mut().find(|window| window.key == key)
    }

    pub fn focused(&self) -> Option<WindowKey> {
        self.focus
    }

    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }

    /// L'utente ha cambiato aspetto. Il contenuto delle finestre resta dov'è: cambia la barra del titolo.
    pub fn set_style(&mut self, style: Style, appearance: Appearance) {
        if self.appearance != Some(appearance) {
            self.appearance = Some(appearance);
            for client in self.clients.values_mut() {
                client.outbox.style(appearance);
            }
        }
        if self.style != style {
            self.style = style;
            for key in self.windows.iter().map(Window::key).collect::<Vec<_>>() {
                self.settle(key);
            }
            self.hover_if_idle();
        }
    }

    /// Schermi collegati, scollegati o cambiati. Le finestre rimaste fuori tornano raggiungibili.
    pub fn set_screens(&mut self, screens: Vec<Screen>) {
        self.screens = screens;
        self.place_waiting();
        for key in self.windows.iter().map(Window::key).collect::<Vec<_>>() {
            self.settle(key);
        }
    }

    /// Eventi da inviare in un solo messaggio. Dopo l'invio serve [`Self::sent`]; se il canale è pieno
    /// si riprova più tardi.
    pub fn events(&self, client: ClientId) -> Vec<Event> {
        self.clients
            .get(&client)
            .map(|client| client.outbox.next())
            .unwrap_or_default()
    }

    pub fn sent(&mut self, client: ClientId, count: usize) {
        let has_recovered = self
            .clients
            .get_mut(&client)
            .is_some_and(|client| client.outbox.sent(count));
        if has_recovered {
            for key in self.windows_of(client) {
                self.interrupt_input(key);
            }
            self.hover_if_idle();
        }
    }

    /// Programmi scollegati su richiesta dell'utente perché non rispondevano. Il loro canale va chiuso.
    pub fn take_disconnected(&mut self) -> Vec<ClientId> {
        core::mem::take(&mut self.disconnected)
    }

    /// Falso se il programma non ha risposto in tempo a una richiesta di chiusura.
    pub fn is_responding(&self, client: ClientId, time: Duration) -> bool {
        self.clients
            .get(&client)
            .and_then(|client| client.pinged)
            .is_none_or(|pinged| time.saturating_sub(pinged) < RESPONSE_LIMIT)
    }

    /// L'utente chiude una finestra. Il programma decide, tranne quando non risponde: allora la seconda
    /// richiesta lo scollega.
    pub fn close_requested(&mut self, window: WindowKey, time: Duration) {
        if !self.is_responding(window.client, time) {
            self.disconnect(window.client);
            self.disconnected.push(window.client);
            return;
        }
        self.send_once(window, EventKind::CloseRequested);
        if let Some(client) = self.clients.get_mut(&window.client)
            && client.pinged.is_none()
        {
            client.pinged = Some(time);
            self.send_once(window, EventKind::Ping);
        }
    }

    /// Porta una finestra in primo piano e le assegna la tastiera.
    pub fn focus(&mut self, window: WindowKey) {
        let Some(index) = self
            .windows
            .iter()
            .position(|other| other.key == window && other.content().is_some())
        else {
            return;
        };
        let raised = self.windows.remove(index);
        self.windows.push(raised);
        self.set_focus(Some(window));
    }

    /// Passa alla finestra usata meno di recente, per chi usa solo la tastiera.
    pub fn focus_next(&mut self) {
        let next = self.windows().next().map(Window::key);
        if let Some(next) = next {
            self.focus(next);
            self.hover_if_idle();
        }
    }

    fn set_focus(&mut self, focus: Option<WindowKey>) {
        if self.focus == focus {
            return;
        }
        self.keys.clear();
        if let Some(previous) = self.focus {
            self.send_input(previous, EventKind::Focused(false));
        }
        self.focus = focus;
        if let Some(window) = focus {
            self.send_input(window, EventKind::Focused(true));
        }
    }

    pub fn toggle_maximized(&mut self, key: WindowKey) {
        if self.restore(key) {
            return;
        }
        let bounds = self.window(key).map(Window::content_bounds);
        let Some(screen) = bounds.and_then(|bounds| screen_of(&self.screens, bounds)) else {
            return;
        };
        let title = self.style.title_height;
        if let Some(window) = self.window_mut(key) {
            let area = screen.area;
            window.restored = bounds;
            window.holds_right = false;
            window.holds_bottom = false;
            window.target = Bounds::new(area.x, area.y + title, area.width, area.height - title);
        }
        self.configure(key);
    }

    /// Restituisce `false` se la finestra non era ingrandita.
    pub(crate) fn restore(&mut self, key: WindowKey) -> bool {
        let Some(window) = self.window_mut(key) else {
            return false;
        };
        let Some(restored) = window.restored.take() else {
            return false;
        };
        window.target = restored;
        self.settle(key);
        true
    }

    /// Sposta una finestra, per chi usa solo la tastiera.
    pub fn move_by(&mut self, key: WindowKey, dx: i32, dy: i32) {
        self.restore(key);
        if let Some(window) = self.window(key) {
            let bounds = window.content_bounds();
            let near = Point {
                x: (bounds.x + bounds.width / 2 + dx).saturating_mul(Point::UNIT),
                y: (bounds.y + dy).saturating_mul(Point::UNIT),
            };
            self.place(key, bounds.x + dx, bounds.y + dy, near);
            self.hover_if_idle();
        }
    }

    /// Cambia le dimensioni di una finestra, per chi usa solo la tastiera.
    pub fn resize_by(&mut self, key: WindowKey, width: i32, height: i32) {
        self.restore(key);
        if let Some(window) = self.window(key) {
            let edges = Edges {
                right: true,
                bottom: true,
                ..Edges::default()
            };
            self.stretch(key, window.target, edges, (width, height));
        }
    }

    /// Riporta una finestra com'era, per annullare un cambiamento. `bounds` viene da
    /// [`Window::normal_bounds`].
    pub fn put_back(&mut self, key: WindowKey, bounds: Bounds, is_maximized: bool) {
        if let Some(window) = self.window_mut(key) {
            window.target = bounds;
            window.restored = is_maximized.then_some(bounds);
            self.settle(key);
            self.hover_if_idle();
        }
    }

    /// Mette il contenuto in una posizione, sullo schermo più vicino a `near`.
    pub(crate) fn place(&mut self, key: WindowKey, x: i32, y: i32, near: Point) {
        let screen = screen_near(&self.screens, near);
        let style = self.style;
        let Some(window) = self.window_mut(key) else {
            return;
        };
        // Se il programma non si è ancora adeguato, resta fermo il punto che l'utente sta vedendo.
        let shown = window.content_bounds();
        let moved = screen.map_or((x, y), |screen| {
            reachable(screen.area, Bounds { x, y, ..shown }, style)
        });
        window.target.x += moved.0 - shown.x;
        window.target.y += moved.1 - shown.y;
        self.configure(key);
    }

    /// Ridimensiona a partire da `start`, il contenuto all'inizio del trascinamento.
    pub(crate) fn stretch(
        &mut self,
        key: WindowKey,
        start: Bounds,
        edges: Edges,
        (dx, dy): (i32, i32),
    ) {
        let screen = screen_of(&self.screens, start);
        let title = self.style.title_height;
        let Some(window) = self.window_mut(key) else {
            return;
        };
        let (least_width, least_height) = sides(window.minimum);
        let largest = nova_display_protocol::MAX_SIDE.cast_signed();
        let mut target = start;
        if edges.left || edges.right {
            let change = if edges.left { -dx } else { dx };
            target.width = (start.width + change).clamp(least_width, largest);
        }
        if edges.top || edges.bottom {
            let change = if edges.top { -dy } else { dy };
            target.height = (start.height + change).clamp(least_height, largest);
        }
        if edges.left {
            target.x = start.right() - target.width;
        }
        if edges.top {
            // La barra del titolo non deve finire sopra lo schermo.
            let highest = screen.map_or(i32::MIN, |screen| screen.area.y + title);
            let most = start.bottom().saturating_sub(highest).max(least_height);
            target.height = target.height.min(most);
            target.y = start.bottom() - target.height;
        }
        window.target = target;
        window.holds_right = edges.left;
        window.holds_bottom = edges.top;
        self.configure(key);
    }

    /// Adatta una finestra agli schermi attuali.
    fn settle(&mut self, key: WindowKey) {
        let style = self.style;
        let title = style.title_height;
        let Some(window) = self.window(key) else {
            return;
        };
        let bounds = window.restored.unwrap_or(window.target);
        let Some(screen) = screen_of(&self.screens, bounds) else {
            return;
        };
        let area = screen.area;
        // Se il suo schermo non c'è più deve tornare in vista per intero, non solo per un lembo.
        let (x, y) = if area.common_area(bounds) > 0 {
            reachable(area, bounds, style)
        } else {
            let right = area.right() - bounds.width;
            let bottom = area.bottom() - bounds.height;
            (
                bounds.x.min(right).max(area.x),
                bounds.y.min(bottom).max(area.y + title),
            )
        };
        if let Some(window) = self.window_mut(key) {
            let settled = Bounds { x, y, ..bounds };
            window.holds_right = false;
            window.holds_bottom = false;
            if window.is_maximized() {
                window.restored = Some(settled);
                window.target =
                    Bounds::new(area.x, area.y + title, area.width, area.height - title);
            } else {
                window.target = settled;
            }
        }
        self.configure(key);
    }

    /// Al primo schermo dà un posto alle finestre aperte quando non ce n'erano.
    fn place_waiting(&mut self) {
        if self.screens.is_empty() {
            return;
        }
        for index in 0..self.windows.len() {
            let window = &mut self.windows[index];
            if !core::mem::take(&mut window.needs_place) {
                continue;
            }
            let (target, minimum) = (window.restored.unwrap_or(window.target), window.minimum);
            let place =
                self.first_place(crate::geometry::size(target.width, target.height), minimum);
            let window = &mut self.windows[index];
            if window.is_maximized() {
                window.restored = Some(place);
            } else {
                window.target = place;
            }
        }
    }

    /// Posto di una nuova finestra: al centro dello schermo del puntatore, un po' più in basso della
    /// precedente. Su una scrivania vuota si ricomincia dal centro.
    fn first_place(&mut self, size: Size, minimum: Size) -> Bounds {
        let style = self.style;
        let title = style.title_height;
        let (width, height) = sides(size);
        let (least_width, least_height) = sides(minimum);
        let Some(screen) = screen_near(&self.screens, self.pointer_position()) else {
            return Bounds::new(0, title, width.max(least_width), height.max(least_height));
        };
        let area = screen.area;
        let width = width.min(area.width).max(least_width);
        let height = height.min(area.height - title).max(least_height);
        if self.windows.is_empty() {
            self.opened = 0;
        }
        let step = self.opened % 5 * CASCADE;
        self.opened = self.opened.wrapping_add(1);
        let bounds = Bounds::new(
            area.x + (area.width - width) / 2 + step,
            area.y + title + (area.height - title - height) / 2 + step,
            width,
            height,
        );
        let (x, y) = reachable(area, bounds, style);
        Bounds { x, y, ..bounds }
    }

    fn configure(&mut self, key: WindowKey) {
        let Some(window) = self.window(key) else {
            return;
        };
        let scale = screen_of(&self.screens, window.target)
            .map_or(nova_display_protocol::Scale::NORMAL, |screen| screen.scale);
        if let Some(window) = self.window_mut(key)
            && let Some(configuration) = window.configure(scale)
        {
            self.send(key, EventKind::Configured(configuration));
        }
    }

    /// La prima immagine di una finestra. Il focus passa solo se l'utente sta usando lo stesso programma,
    /// se nessuno lo ha o se è la prima finestra del programma: nessuno può così sottrarlo più tardi.
    fn appear(&mut self, key: WindowKey) {
        let is_first = self
            .windows()
            .all(|window| window.key == key || window.key.client != key.client);
        let may_focus = self
            .focus
            .is_none_or(|focus| focus.client == key.client || is_first);
        if may_focus {
            self.focus(key);
        } else if let Some(index) = self.windows.iter().position(|window| window.key == key) {
            // Subito sotto la finestra in uso.
            let window = self.windows.remove(index);
            let place = self
                .windows
                .iter()
                .position(|window| Some(window.key) == self.focus)
                .unwrap_or(self.windows.len());
            self.windows.insert(place, window);
        }
    }

    fn remove(&mut self, key: WindowKey) {
        self.windows.retain(|window| window.key != key);
        self.forget_input(key);
        if self.focus == Some(key) {
            self.focus = None;
            self.keys.clear();
            let next = self.windows().last().map(Window::key);
            self.set_focus(next);
        }
        self.hover_if_idle();
    }

    fn hover_if_idle(&mut self) {
        if !self.is_pointer_grabbed() {
            self.hover();
        }
    }

    fn return_image(&mut self, window: WindowKey, released: Released) {
        self.send(
            window,
            EventKind::Released {
                image: released.image,
                configuration: released.configuration,
            },
        );
    }

    pub(crate) fn send(&mut self, window: WindowKey, kind: EventKind) {
        if let Some(client) = self.clients.get_mut(&window.client) {
            client.outbox.push(Event {
                window: window.window,
                kind,
            });
        }
    }

    /// Per ciò che l'utente può ripetere: se un evento uguale attende già, non serve un altro.
    fn send_once(&mut self, window: WindowKey, kind: EventKind) {
        let event = Event {
            window: window.window,
            kind,
        };
        let is_waiting = self
            .clients
            .get(&window.client)
            .is_some_and(|client| client.outbox.contains(event));
        if !is_waiting {
            self.send(window, kind);
        }
    }

    pub(crate) fn send_input(&mut self, window: WindowKey, kind: EventKind) {
        if let Some(client) = self.clients.get_mut(&window.client) {
            client.outbox.push_input(Event {
                window: window.window,
                kind,
            });
        }
    }
}

/// Posizione più vicina a quella del contenuto `bounds` in cui la barra del titolo si può afferrare.
fn reachable(area: Bounds, bounds: Bounds, style: Style) -> (i32, i32) {
    let least = area.x + REACHABLE + 2 * style.button_width - bounds.width;
    let most = area.right() - REACHABLE;
    let top = area.y + style.title_height;
    (
        bounds.x.clamp(least.min(most), most.max(least)),
        bounds.y.clamp(top, area.bottom().max(top)),
    )
}
