use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::control::Program;
use nova_display_protocol::{
    Appearance, Area, Cargo, Desktops, Event, EventKind, KeyboardLayout, Margins, Notification,
    OpenWindow, Place, Point, Pointing, Refusal, Request, Size, Speech, Title, WindowId,
};

use crate::cargo::{Carrying, Handover};
use crate::full_screen::{Rest, Revealed};
use crate::geometry::{screen_near, screen_of, sides};
use crate::input::{Pointer, TitleClicks, Touch};
use crate::outbox::{MAX_WAITING, Outbox};
use crate::sharing::Sharing;
use crate::window::{Fill, Misuse, Released};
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
/// Disposizione che si alterna con quelle senza lettere latine: di queste ha la stessa forma dei tasti.
const LATIN: KeyboardLayout = KeyboardLayout::American;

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
    /// Finestre come le conosce la scrivania. Vuoto per gli altri programmi.
    known: BTreeMap<u64, OpenWindow>,
}

#[derive(Debug)]
pub struct WindowManager {
    pub(crate) style: Style,
    pub(crate) screens: Vec<Screen>,
    /// Aspetto comunicato ai programmi.
    pub(crate) appearance: Option<Appearance>,
    clients: BTreeMap<ClientId, Client>,
    /// Dalla più lontana alla più vicina.
    pub(crate) windows: Vec<Window>,
    pub(crate) focus: Option<WindowKey>,
    /// Tasti premuti nella finestra con il focus.
    pub(crate) keys: Vec<u16>,
    pub(crate) pointer: Pointer,
    /// Tempo massimo tra due clic sulla barra del titolo.
    pub(crate) pointing: Pointing,
    pub(crate) title_clicks: TitleClicks,
    /// Quella scelta. Una senza lettere latine si alterna con [`LATIN`].
    keyboard: KeyboardLayout,
    /// Per ora si usa [`LATIN`].
    is_latin: bool,
    pub(crate) touch: Touch,
    /// Ultimo posto del puntatore o del primo dito.
    pub(crate) hand: Point,
    /// Dove dock e barra sanno che si trova ciò che l'utente trascina.
    pub(crate) carried: BTreeMap<WindowKey, Point>,
    /// Ciò che trascina da una finestra di un'applicazione.
    pub(crate) cargo: Option<Carrying>,
    pub(crate) handover: Option<Handover>,
    /// Ciò che la scrivania ha accettato e non ha ancora ricevuto.
    pub(crate) accepted: Option<(ClientId, Cargo)>,
    pub(crate) sharing: Sharing,
    disconnected: Vec<ClientId>,
    /// Ultimo numero assegnato a un programma o a una memoria.
    last_number: u64,
    /// Ultimo istante comunicato.
    pub(crate) now: Duration,
    pub(crate) opened: i32,
    /// Spazio riservato alla scrivania, anche mentre riparte.
    pub(crate) margins: Margins,
    /// Per ogni schermo, se davanti ha una finestra a schermo intero.
    pub(crate) full_screens: Vec<Option<Revealed>>,
    /// Il puntatore è fermo su un bordo.
    pub(crate) rest: Option<Rest>,
    /// Lo schermo è bloccato, vedere [`Self::lock`].
    pub(crate) is_locked: bool,
    /// L'utente può bloccarlo.
    pub(crate) can_lock: bool,
    pub(crate) lock_delay: Option<Duration>,
    /// Ultima volta che qualcuno ha usato il computer.
    pub(crate) last_use: Duration,
    /// Quanto attendere prima di spegnere gli schermi.
    pub(crate) sleep_delay: Option<Duration>,
    pub(crate) is_asleep: bool,
    /// Lo ha chiesto e chi avvia il sistema non lo sa ancora.
    pub(crate) has_asked_lock: bool,
    /// Da dire, se un lettore dello schermo è acceso. Conta solo l'ultima.
    pub(crate) description: Option<Speech>,
    pub(crate) desktops: Desktops,
    /// Desktop come li conosce la scrivania.
    pub(crate) known_desktops: Desktops,
    /// Notifiche che la scrivania non ha ancora ricevuto, dalla prima. La aspettano anche mentre riparte.
    pub(crate) notifications: VecDeque<Notification>,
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
            pointing: Pointing::default(),
            title_clicks: TitleClicks::default(),
            keyboard: KeyboardLayout::default(),
            is_latin: false,
            touch: Touch::default(),
            hand: Point::default(),
            carried: BTreeMap::new(),
            cargo: None,
            handover: None,
            accepted: None,
            sharing: Sharing::default(),
            disconnected: Vec::new(),
            last_number: 0,
            now: Duration::ZERO,
            opened: 0,
            margins: Margins::default(),
            full_screens: Vec::new(),
            rest: None,
            is_locked: false,
            can_lock: false,
            lock_delay: None,
            last_use: Duration::ZERO,
            sleep_delay: None,
            is_asleep: false,
            has_asked_lock: false,
            description: None,
            desktops: Desktops::default(),
            known_desktops: Desktops::default(),
            notifications: VecDeque::new(),
        }
    }

    fn number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    /// `None` se i programmi sono già [`MAX_CLIENTS`].
    pub fn connect(&mut self, program: Program) -> Option<ClientId> {
        // Per la schermata di accesso c'è sempre posto.
        let is_guard = |program: &Program| program.rights.is_guard;
        let others = self
            .clients
            .values()
            .filter(|client| !is_guard(&client.program));
        if !is_guard(&program) && others.count() >= MAX_CLIENTS {
            return None;
        }
        let client = ClientId(self.number());
        let mut outbox = Outbox::default();
        if let Some(appearance) = self.appearance {
            outbox.style(appearance);
        }
        if self.pointing != Pointing::default() {
            outbox.set_pointing(self.pointing);
        }
        if is_guard(&program) {
            outbox.set_keyboard(self.keyboard(), self.other_keyboard());
        }
        if program.rights.is_desktop && self.other_keyboard().is_some() {
            outbox.set_keyboard(self.keyboard(), self.other_keyboard());
        }
        let new = Client {
            program,
            outbox,
            pinged: None,
            known: BTreeMap::new(),
        };
        self.clients.insert(client, new);
        Some(client)
    }

    pub(crate) fn program(&self, client: ClientId) -> Option<&Program> {
        self.clients.get(&client).map(|client| &client.program)
    }

    pub(crate) fn clients(&self) -> impl Iterator<Item = ClientId> {
        self.clients.keys().copied()
    }

    pub(crate) fn known(&self, client: ClientId) -> Option<&BTreeMap<u64, OpenWindow>> {
        self.clients.get(&client).map(|client| &client.known)
    }

    pub(crate) fn known_mut(&mut self, client: ClientId) -> Option<&mut BTreeMap<u64, OpenWindow>> {
        self.clients
            .get_mut(&client)
            .map(|client| &mut client.known)
    }

    /// Il programma è terminato oppure ha violato il protocollo.
    pub fn disconnect(&mut self, client: ClientId) {
        if self.is_desktop(client) {
            // La prossima scrivania non sa nulla.
            self.known_desktops = Desktops::default();
            self.accepted = None;
        }
        self.clients.remove(&client);
        self.sharing.disconnect(client);
        self.forget_handover(Some(client));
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
                if !self.has_place(key)? {
                    return Ok(());
                }
                // Barra e pulsanti devono restare utilizzabili.
                let least = REACHABLE + self.style.buttons_width();
                let (width, height) = sides(minimum);
                let minimum = crate::geometry::size(width.max(least), height);
                let target = self.first_place(size, minimum);
                let mut window = Window::new(key, self.number(), title, minimum, target);
                window.needs_place = self.screens.is_empty();
                window.precedes_desktop = self.margins == Margins::default();
                window.desktop = self.desktops.current;
                self.windows.insert(self.highest(), window);
                self.configure(key);
            }
            Request::OpenPanel {
                window,
                panel,
                size,
            } => {
                let key = key(window);
                let is_allowed = if panel.place == Place::Center {
                    self.is_guard(client)
                } else {
                    self.is_desktop(client)
                };
                if !is_allowed {
                    self.send(key, EventKind::Refused(Refusal::Forbidden));
                    return self.check_backlog(client);
                }
                if !self.has_place(key)? {
                    return Ok(());
                }
                let target = self.panel_place(panel, size);
                let mut window = Window::new(key, self.number(), Title::new(""), size, target);
                window.panel = Some((panel, size));
                self.windows.push(window);
                self.configure(key);
                self.follow_hand();
            }
            Request::Notify(message) => self.notify(client, message),
            // Solo la finestra che riceve la tastiera, quindi a schermo bloccato solo quella di accesso.
            Request::Describe(window, text) => {
                if self.focus == Some(key(window)) {
                    self.description = Some(text);
                }
            }
            Request::Reserve(_)
            | Request::Activate(_)
            | Request::TakeKeyboard(_)
            | Request::ReturnKeyboard
            | Request::SwitchKeyboard
            | Request::ListCopies
            | Request::PasteCopy(_)
            | Request::AskToClose(_)
            | Request::ShowDesktop(_)
            | Request::MoveToDesktop(..)
            | Request::ShowPreviews(..)
            | Request::TakeCargo(_)
            | Request::Lock
                if !self.is_desktop(client) =>
            {
                return Err(Violation);
            }
            Request::Carry(window, cargo) => self.carry(key(window), cargo),
            Request::AcceptCargo(window, is_accepted) => {
                self.accept_cargo(key(window), is_accepted);
            }
            Request::TakeCargo(destination) => self.take_cargo(client, destination),
            Request::NextKeyboard if !self.is_guard(client) => return Err(Violation),
            Request::NextKeyboard => {
                let had_other = self.other_keyboard().is_some();
                (self.keyboard, self.is_latin) = (self.keyboard().next(), false);
                self.tell_keyboard(had_other);
            }
            Request::SwitchKeyboard => drop(self.switch_keyboard()),
            Request::ListCopies => self.list_copies(client),
            Request::PasteCopy(number) => self.paste_copy(number),
            Request::Lock => drop(self.ask_lock()),
            Request::Reserve(margins) => self.reserve(margins),
            Request::Activate(number) => self.activate(number),
            Request::TakeKeyboard(window) => {
                let window = key(window);
                if let Some(window) = self.window_mut(window) {
                    window.awaits_keyboard = window.content().is_none();
                }
                self.focus(window);
                self.follow_full_screens();
            }
            Request::ReturnKeyboard => {
                self.return_keyboard();
                self.follow_full_screens();
            }
            Request::AskToClose(number) => self.ask_to_close(number),
            Request::ShowDesktop(index) => self.show_desktop(index),
            Request::MoveToDesktop(number, index) => self.move_to_desktop(number, index),
            Request::ShowPreviews(window, previews) => {
                if let Some(window) = self.window_mut(key(window)) {
                    window.previews = previews;
                }
            }
            Request::Close(window) => self.remove(key(window)),
            Request::SetTitle(window, title) => {
                if let Some(window) = self.window_mut(key(window)) {
                    if window.title != title {
                        window.drawn_title = None;
                    }
                    window.title = title;
                }
            }
            Request::Resize(window, size) => {
                let key = key(window);
                if self.window(key).is_some_and(Window::is_panel) {
                    self.place_panel(key, Some(size));
                } else if let Some(window) = self.window_mut(key)
                    && window.fill().is_none()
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
            Request::Attach(..)
            | Request::Copy(_)
            | Request::CopyBriefly(_)
            | Request::Paste
            | Request::Capture(_)
            | Request::DrawTitle(_)
            | Request::GiveCargo(_)
            | Request::ReadCargo
            | Request::DescribeScreens => {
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

    /// Falso se le finestre sono troppe: il programma viene avvisato.
    fn has_place(&mut self, key: WindowKey) -> Result<bool, Violation> {
        if self.window(key).is_some() {
            return Err(Violation);
        }
        let is_full = !self.is_guard(key.client)
            && (self.windows.len() >= MAX_WINDOWS
                || self.windows_of(key.client).len() >= MAX_CLIENT_WINDOWS);
        if is_full {
            self.send(key, EventKind::Refused(Refusal::Full));
        }
        Ok(!is_full)
    }

    /// Posto della finestra più vicina, sotto alle superfici della scrivania.
    pub(crate) fn highest(&self) -> usize {
        self.windows
            .iter()
            .position(Window::is_panel)
            .unwrap_or(self.windows.len())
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
            self.follow_hand();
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
            .filter(|window| window.content().is_some() && self.is_here(window))
    }

    pub fn window(&self, key: WindowKey) -> Option<&Window> {
        self.windows.iter().find(|window| window.key == key)
    }

    pub(crate) fn window_mut(&mut self, key: WindowKey) -> Option<&mut Window> {
        self.windows.iter_mut().find(|window| window.key == key)
    }

    pub fn focused(&self) -> Option<WindowKey> {
        self.focus
    }

    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }

    /// Come riconoscere clic e trascinamenti, per i titoli delle finestre e per i programmi.
    pub fn set_pointing(&mut self, pointing: Pointing) {
        if self.pointing != pointing {
            self.pointing = pointing;
            for client in self.clients.values_mut() {
                client.outbox.set_pointing(pointing);
            }
        }
    }

    /// La memoria sta finendo: i programmi senza una finestra in vista, o tutti, liberano ciò che possono preparare di
    /// nuovo.
    pub fn free_memory(&mut self, is_for_all: bool) {
        let here = self.windows.iter().filter(|window| self.is_here(window));
        let seen: BTreeSet<_> = here.map(|window| window.key.client).collect();
        for (id, client) in &mut self.clients {
            if is_for_all || !seen.contains(id) {
                client.outbox.free_memory();
            }
        }
    }

    /// Disposizione che devono usare tutte le tastiere.
    #[must_use]
    pub fn keyboard(&self) -> KeyboardLayout {
        if self.is_latin { LATIN } else { self.keyboard }
    }

    /// Quella con cui si alterna la disposizione in uso.
    fn other_keyboard(&self) -> Option<KeyboardLayout> {
        let other = if self.is_latin { self.keyboard } else { LATIN };
        (!self.keyboard.is_latin()).then_some(other)
    }

    /// Sceglie la disposizione dell'utente.
    pub fn set_keyboard(&mut self, layout: KeyboardLayout) {
        if self.keyboard == layout {
            return;
        }
        let had_other = self.other_keyboard().is_some();
        self.keyboard = layout;
        self.is_latin = false;
        self.tell_keyboard(had_other);
    }

    /// Passa alle lettere latine o torna alla disposizione scelta. Falso se quella scelta le ha già.
    pub fn switch_keyboard(&mut self) -> bool {
        if self.keyboard.is_latin() {
            return false;
        }
        self.is_latin = !self.is_latin;
        self.tell_keyboard(true);
        true
    }

    fn tell_keyboard(&mut self, had_other: bool) {
        let (layout, other) = (self.keyboard(), self.other_keyboard());
        for client in self.clients.values_mut() {
            let rights = client.program.rights;
            if rights.is_guard || rights.is_desktop && (had_other || other.is_some()) {
                client.outbox.set_keyboard(layout, other);
            }
        }
    }

    /// Che cosa fanno i clic sulla barra del titolo.
    pub fn set_title_clicks(&mut self, clicks: TitleClicks) {
        self.title_clicks = clicks;
    }

    /// Misure della barra del titolo e dei suoi pulsanti.
    pub fn style(&self) -> Style {
        self.style
    }

    /// L'utente ha cambiato aspetto. Il contenuto delle finestre resta dov'è: cambia la barra del titolo.
    pub fn set_style(&mut self, style: Style, appearance: Appearance) {
        if self.appearance != Some(appearance) {
            self.appearance = Some(appearance);
            self.repeat_style();
        }
        if self.style != style {
            self.style = style;
            self.settle_all();
            self.hover_if_idle();
        }
    }

    /// Ripete l'aspetto a tutti i programmi, perché la data è cambiata.
    pub fn repeat_style(&mut self) {
        let Some(appearance) = self.appearance else {
            return;
        };
        for client in self.clients.values_mut() {
            client.outbox.style(appearance);
        }
    }

    /// Schermi collegati, scollegati o cambiati. Le finestre rimaste fuori tornano raggiungibili.
    pub fn set_screens(&mut self, screens: Vec<Screen>) {
        self.keep_pointer(&screens);
        let previous = core::mem::replace(&mut self.screens, screens);
        self.fit_windows(&previous);
        self.place_waiting();
        self.settle_all();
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
                // Può aver perso anche la fine di un trascinamento.
                self.send_input(key, EventKind::CargoLeft);
            }
            if self.is_desktop(client) {
                self.lose_cargo();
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
        let Some(index) = self.windows.iter().position(|other| {
            // Barra e dock nascosti tornano quando li usa la tastiera.
            let is_edge = other.is_panel() && self.is_veiled(other) && !self.is_locked;
            other.key == window && other.content().is_some() && (self.is_here(other) || is_edge)
        }) else {
            return;
        };
        if !self.windows[index].is_panel() {
            let raised = self.windows.remove(index);
            self.windows.insert(self.highest(), raised);
        }
        self.set_focus(Some(window));
    }

    /// Descrizione del componente in uso arrivata per ultima, da consegnare al lettore dello schermo.
    pub fn take_description(&mut self) -> Option<Speech> {
        self.description.take()
    }

    /// Passa alla finestra usata meno di recente, per chi usa solo la tastiera. Le finestre ridotte a icona contano solo
    /// se non se ne vede nessuna: torna quella usata per ultima.
    pub fn focus_next(&mut self) {
        let next = self.windows().find(|window| !window.is_panel());
        let next = next.map(Window::key);
        if let Some(next) = next {
            self.focus(next);
            self.hover_if_idle();
            return;
        }
        let current = self.desktops.current;
        let hidden = |window: &&Window| window.is_minimized && window.desktop == current;
        let last = self.windows.iter().rev().find(hidden).map(Window::key);
        if let Some(last) = last.filter(|_| !self.is_locked) {
            self.reveal(last);
        }
    }

    pub(crate) fn set_focus(&mut self, focus: Option<WindowKey>) {
        if self.focus == focus {
            return;
        }
        self.keys.clear();
        self.description = None;
        if let Some(previous) = self.focus {
            self.send_input(previous, EventKind::Focused(false));
        }
        self.focus = focus;
        if let Some(window) = focus {
            self.send_input(window, EventKind::Focused(true));
        }
    }

    pub fn toggle_maximized(&mut self, key: WindowKey) {
        self.toggle_fill(key, Fill::Whole);
    }

    /// Affianca una finestra a un lato dello schermo, o la ingrandisce. Se occupa già quella parte torna com'era.
    pub fn toggle_fill(&mut self, key: WindowKey, fill: Fill) {
        let current = self.window(key).and_then(Window::fill);
        let previous = self.window(key).and_then(|window| window.previous);
        let fill = match previous {
            // Da schermo intero torna com'era prima: libera, ingrandita o affiancata.
            Some(previous) if current == Some(fill) => previous,
            None if current == Some(fill) => {
                self.restore(key);
                self.hover_if_idle();
                return;
            }
            _ => fill,
        };
        let shown = self.window(key).map(Window::content_bounds);
        let Some(screen) = shown.and_then(|shown| screen_of(&self.screens, shown)) else {
            return;
        };
        self.fill(key, fill, screen);
        self.hover_if_idle();
    }

    /// Fa occupare a una finestra una parte di uno schermo.
    pub(crate) fn fill(&mut self, key: WindowKey, fill: Fill, screen: Screen) {
        let (area, title) = self.fill_area(fill, screen);
        if let Some(window) = self.window_mut(key) {
            window.previous = window.fill().filter(|_| fill == Fill::Screen);
            window.title_drop = None;
            if window.restored.is_none() {
                window.restored = Some(window.content_bounds());
            }
            window.fill = fill;
            window.holds_right = false;
            window.holds_bottom = false;
            window.precedes_desktop = false;
            window.target = filled(area, fill, window.minimum, title);
        }
        self.configure(key);
    }

    /// Parte di uno schermo in cui sta la finestra, e quanta ne occupa la barra del titolo.
    fn fill_area(&self, fill: Fill, screen: Screen) -> (Bounds, i32) {
        match fill {
            Fill::Screen => (screen.area, 0),
            _ => (self.work_area(screen), self.style.title_height),
        }
    }

    /// Restituisce `false` se la finestra non era ingrandita né affiancata.
    pub(crate) fn restore(&mut self, key: WindowKey) -> bool {
        let Some(window) = self.window_mut(key) else {
            return false;
        };
        let Some(restored) = window.restored.take() else {
            return false;
        };
        window.target = restored;
        window.previous = None;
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
    pub fn put_back(&mut self, key: WindowKey, bounds: Bounds, fill: Option<Fill>) {
        if let Some(window) = self.window_mut(key) {
            window.target = bounds;
            window.restored = fill.map(|_| bounds);
            window.fill = fill.unwrap_or_default();
            self.settle(key);
            self.hover_if_idle();
        }
    }

    /// Mette il contenuto in una posizione, sullo schermo più vicino a `near`.
    pub(crate) fn place(&mut self, key: WindowKey, x: i32, y: i32, near: Point) {
        let area = screen_near(&self.screens, near).map(|screen| self.work_area(screen));
        let style = self.style;
        let Some(window) = self.window_mut(key) else {
            return;
        };
        // Se il programma non si è ancora adeguato, resta fermo il punto che l'utente sta vedendo.
        window.precedes_desktop = false;
        let shown = window.content_bounds();
        let moved = area.map_or((x, y), |area| {
            reachable(area, Bounds { x, y, ..shown }, style)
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
        let area = screen_of(&self.screens, start).map(|screen| self.work_area(screen));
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
            let highest = area.map_or(i32::MIN, |area| area.y + title);
            let most = start.bottom().saturating_sub(highest).max(least_height);
            target.height = target.height.min(most);
            target.y = start.bottom() - target.height;
        }
        window.precedes_desktop = false;
        // Anche una finestra affiancata si può ridimensionare: da qui in poi il suo posto è questo.
        window.restored = None;
        window.target = target;
        window.holds_right = edges.left;
        window.holds_bottom = edges.top;
        self.configure(key);
    }

    pub(crate) fn settle_all(&mut self) {
        for key in self.windows.iter().map(Window::key).collect::<Vec<_>>() {
            self.settle(key);
        }
        self.follow_full_screens();
    }

    /// Dove uno schermo ha un altro ingrandimento, ogni finestra resta circa dov'era sul monitor, e se non ci sta
    /// più si restringe.
    fn fit_windows(&mut self, previous: &[Screen]) {
        for index in 0..self.windows.len() {
            let window = &self.windows[index];
            if window.is_panel() || window.needs_place {
                continue;
            }
            let bounds = window.restored.unwrap_or(window.target);
            let (least_width, least_height) = sides(window.minimum);
            let old = screen_of(previous, bounds);
            let place = previous.iter().position(|screen| Some(*screen) == old);
            let new = place.and_then(|place| self.screens.get(place).copied());
            let (Some(old), Some(new)) = (old, new) else {
                continue;
            };
            if old.scale == new.scale {
                continue;
            }
            let area = self.work_area(new);
            let title = self.style.title_height;
            let width = bounds.width.min(area.width).max(least_width);
            let height = bounds.height.min(area.height - title).max(least_height);
            // Il centro della finestra resta fermo.
            let moved = |center: i32, from: i32, to: i32| {
                let (old, new) = (old.scale.percent(), new.scale.percent());
                to + (center - from) * i32::from(old) / i32::from(new)
            };
            let x = moved(bounds.x + bounds.width / 2, old.area.x, new.area.x) - width / 2;
            let y = moved(bounds.y + bounds.height / 2, old.area.y, new.area.y) - height / 2;
            let fitted = Bounds {
                x: x.min(area.right() - width).max(area.x),
                y: y.min(area.bottom() - height).max(area.y + title),
                width,
                height,
            };
            let window = &mut self.windows[index];
            if window.restored.is_some() {
                window.restored = Some(fitted);
            } else {
                window.target = fitted;
            }
        }
    }

    /// Adatta una finestra agli schermi attuali e allo spazio libero.
    fn settle(&mut self, key: WindowKey) {
        if self.window(key).is_some_and(Window::is_panel) {
            self.place_panel(key, None);
            return;
        }
        let style = self.style;
        let title = style.title_height;
        let Some(window) = self.window(key) else {
            return;
        };
        let bounds = window.restored.unwrap_or(window.target);
        let Some(screen) = screen_of(&self.screens, bounds) else {
            return;
        };
        let area = self.work_area(screen);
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
        let fill_areas = |fill| self.fill_area(fill, screen);
        let filled_area = self.window(key).and_then(Window::fill).map(fill_areas);
        if let Some(window) = self.window_mut(key) {
            let settled = Bounds { x, y, ..bounds };
            window.holds_right = false;
            window.holds_bottom = false;
            if let (Some(fill), Some((area, title))) = (window.fill(), filled_area) {
                window.restored = Some(settled);
                window.target = filled(area, fill, window.minimum, title);
            } else {
                window.target = settled;
            }
        }
        self.configure(key);
    }

    /// Al primo schermo dà un posto alle finestre aperte quando non ce n'erano.
    pub(crate) fn place_waiting(&mut self) {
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
            if window.fill().is_some() {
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
        let area = self.work_area(screen);
        let width = width.min(area.width).max(least_width);
        let height = height.min(area.height - title).max(least_height);
        // Contano anche quelle che non hanno ancora disegnato: altrimenti due finestre aperte insieme si coprono.
        let current = self.desktops.current;
        let mut windows = self.windows.iter();
        if windows.all(|window| window.is_panel() || window.desktop != current) {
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

    pub(crate) fn configure(&mut self, key: WindowKey) {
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
        let shown = self.window(key);
        let is_awaited = shown.is_some_and(|window| window.awaits_keyboard);
        if let Some((panel, _)) = shown.and_then(|window| window.panel) {
            if is_awaited
                || matches!(
                    panel.place,
                    Place::Menu { .. } | Place::MenuAbove { .. } | Place::Free | Place::Center
                )
            {
                self.focus(key);
            }
            return;
        }
        // Quando è stata aperta l'utente era altrove: la troverà tornando.
        if self.window(key).is_none_or(|window| !self.is_here(window)) {
            return;
        }
        let is_first = self
            .windows
            .iter()
            .all(|window| window.key == key || window.key.client != key.client);
        // Chi usa una superficie della scrivania, come un menu, si aspetta la finestra che ha appena aperto.
        let may_focus = self
            .active()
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
                .unwrap_or_else(|| self.highest());
            self.windows.insert(place, window);
        }
    }

    fn remove(&mut self, key: WindowKey) {
        self.windows.retain(|window| window.key != key);
        self.forget_input(key);
        if self.focus == Some(key) {
            self.focus = None;
            self.keys.clear();
            self.return_keyboard();
        }
        self.hover_if_idle();
        self.carried.remove(&key);
    }

    pub(crate) fn hover_if_idle(&mut self) {
        self.update_full_screens();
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
    pub(crate) fn send_once(&mut self, window: WindowKey, kind: EventKind) {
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
    // I pulsanti non bastano: per spostarla serve un tratto di titolo.
    let (before, after) = if style.has_buttons_on_right {
        (0, style.buttons_width())
    } else {
        (style.buttons_width(), 0)
    };
    let least = area.x + REACHABLE + after - bounds.width;
    let most = area.right() - REACHABLE - before;
    let top = area.y + style.title_height;
    (
        bounds.x.clamp(least.min(most), most.max(least)),
        bounds.y.clamp(top, area.bottom().max(top)),
    )
}

/// Contenuto di una finestra che occupa una parte di `area`. Se nella metà non ci sta la supera, verso l'altro lato.
pub(crate) fn filled(area: Bounds, fill: Fill, minimum: Size, title: i32) -> Bounds {
    let half = area.width / 2;
    let (least, _) = sides(minimum);
    let width = match fill {
        Fill::Whole | Fill::Screen => area.width,
        // Un punto dispari va a destra, così le due metà coprono tutto.
        Fill::LeftHalf => half.max(least).min(area.width),
        Fill::RightHalf => (area.width - half).max(least).min(area.width),
    };
    let x = match fill {
        Fill::RightHalf => area.right() - width,
        _ => area.x,
    };
    Bounds::new(x, area.y + title, width, area.height - title)
}
