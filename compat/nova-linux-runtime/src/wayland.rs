//! Finestre del programma: la presa del protocollo Wayland, dietro cui ci sono il traduttore e il servizio grafico di
//! NOVA OS.
//!
//! Gli eventi si elaborano quando il programma legge o attende: finché calcola senza farlo, la sua finestra non risponde.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::time::Duration;

use nova_display_client::{
    Area, Display, Door, EVENTS_LENGTH, Error, EventKind, Size, Window, WindowId,
};
use nova_display_protocol::Request;
use nova_linux_abi::Errno;
use nova_linux_wayland::{Action, Rect, Server};

use crate::files::{ENDED, HUNG_UP, INPUT, OUTPUT};
use crate::memory::Memory;
use crate::shared::MemoryFile;
use crate::sockets::Waited;

/// Con cui i programmi trovano la presa. La cartella esiste sempre, e la possono usare anche per altro.
pub(crate) const VARIABLES: [&str; 2] = ["XDG_RUNTIME_DIR=/tmp", "WAYLAND_DISPLAY=wayland-0"];
/// La presa, che non è un file vero.
pub(crate) const SOCKET: &[u8] = b"/tmp/wayland-0";
const NOW: Option<Duration> = Some(Duration::ZERO);
const EMPTY: Rect = Rect {
    x: 0,
    y: 0,
    width: 0,
    height: 0,
};

/// Connessione del programma, con le sue finestre.
pub(crate) struct Screen(RefCell<State>);

struct State {
    display: Rc<Display>,
    server: Server<Rc<MemoryFile>>,
    windows: Vec<Shown>,
    /// Il servizio grafico non c'è più.
    is_over: bool,
}

struct Shown {
    window: Window,
    /// Zone di ciascuna immagine diverse dal contenuto attuale.
    stale: [Rect; 2],
    /// Zona cambiata dall'ultima immagine mostrata.
    changed: Rect,
    /// C'è un contenuto da mostrare appena un'immagine è libera.
    is_waiting: bool,
}

impl Screen {
    pub(crate) fn open(door: &Door) -> Result<Self, Errno> {
        let channel = door.open().map_err(|_| Errno::Refused)?;
        Ok(Self(RefCell::new(State {
            display: Rc::new(Display(channel)),
            server: Server::default(),
            windows: Vec::new(),
            is_over: false,
        })))
    }

    /// Byte e file inviati dal programma.
    pub(crate) fn send(
        &self,
        memory: &Memory,
        data: &[u8],
        files: Vec<Rc<MemoryFile>>,
    ) -> Result<usize, Errno> {
        let state = &mut *self.0.borrow_mut();
        if state.is_over || state.server.is_broken() {
            return Err(Errno::Pipe);
        }
        let read = |file: &Rc<MemoryFile>, position: u64, target: &mut [u8]| {
            file.copy_to(memory, position, target).is_ok()
        };
        state.server.receive(data, files, nova_rt::now(), &read);
        state.settle();
        Ok(data.len())
    }

    /// Al massimo `limit` byte per il programma, e i file che li accompagnano. Niente quando la connessione è finita.
    pub(crate) fn receive(
        &self,
        limit: usize,
        changed: &Cell<bool>,
    ) -> Result<(Vec<u8>, Vec<Rc<MemoryFile>>), Errno> {
        let state = &mut *self.0.borrow_mut();
        state.update(changed);
        let (data, files) = state.server.take_output(limit);
        if data.is_empty() && !state.has_ended() {
            return Err(Errno::TryAgain);
        }
        Ok((data, files.into()))
    }

    /// Eventi di `poll` già veri.
    pub(crate) fn events(&self, changed: &Cell<bool>) -> u16 {
        let state = &mut *self.0.borrow_mut();
        state.update(changed);
        let mut events = OUTPUT;
        if state.server.has_output() {
            events |= INPUT;
        }
        if state.has_ended() {
            events |= INPUT | ENDED | HUNG_UP;
        }
        events
    }

    pub(crate) fn waited(&self, waited: &mut Vec<Waited>) {
        waited.push(Waited::Display(Rc::clone(&self.0.borrow().display)));
    }
}

impl State {
    fn has_ended(&self) -> bool {
        self.is_over || self.server.is_broken()
    }

    /// Elabora gli eventi già arrivati. `changed` diventa vero se altri thread potrebbero attenderli.
    fn update(&mut self, changed: &Cell<bool>) {
        let mut buffer = [0; EVENTS_LENGTH];
        let display = Rc::clone(&self.display);
        while !self.is_over {
            match display.receive(&mut buffer, NOW) {
                Ok(events) => {
                    for event in events {
                        self.handle(event.window, event.kind);
                    }
                    self.settle();
                }
                Err(Error::TimedOut) => return,
                Err(_) => self.is_over = true,
            }
            changed.set(true);
        }
    }

    fn handle(&mut self, id: WindowId, event: EventKind) {
        if matches!(event, EventKind::Ping) {
            self.is_over |= self.display.send(&Request::Pong, None).is_err();
            return;
        }
        let shown = self
            .windows
            .iter_mut()
            .find(|shown| shown.window.id() == id);
        let Some(shown) = shown else {
            return;
        };
        self.is_over |= shown.window.handle(&self.display, event).is_err();
        if matches!(event, EventKind::Configured(_))
            && let Some((size, _)) = shown.window.size()
        {
            // La memoria è nuova.
            let whole = Rect {
                width: size.width().cast_signed(),
                height: size.height().cast_signed(),
                ..EMPTY
            };
            shown.stale = [whole; 2];
            shown.changed = whole;
        }
        self.server.handle(id, &event, nova_rt::now());
    }

    /// Porta a termine ciò che la connessione ha chiesto.
    fn settle(&mut self) {
        if let Some(text) = self.server.wanted_keymap() {
            let length = text.len() as u32;
            let file = Rc::new(MemoryFile::new(text));
            self.server.give_keymap(length, || Rc::clone(&file));
        }
        while let Some(action) = self.server.take_action() {
            self.is_over |= self.execute(action).is_err();
        }
        for shown in &mut self.windows {
            self.is_over |= shown.draw(&self.display, &self.server).is_err();
        }
    }

    fn execute(&mut self, action: Action) -> Result<(), Error> {
        let display = &self.display;
        let mut windows = self.windows.iter_mut();
        let mut find = |id| windows.find(|shown| shown.window.id() == id);
        match action {
            Action::Open {
                window,
                size,
                minimum,
                title,
            } => {
                let window = Window::open(display, window, size, minimum, title.as_str())?;
                self.windows.push(Shown {
                    window,
                    stale: [EMPTY; 2],
                    changed: EMPTY,
                    is_waiting: false,
                });
            }
            Action::Resize(id, size) => {
                if let Some(shown) = find(id) {
                    shown.window.resize(display, size)?;
                }
            }
            Action::SetTitle(id, title) => {
                if let Some(shown) = find(id) {
                    shown.window.set_title(display, title.as_str())?;
                }
            }
            Action::Present(id, area) => {
                if let Some(shown) = find(id) {
                    shown.stale = shown.stale.map(|stale| stale.joined(area));
                    shown.changed = shown.changed.joined(area);
                    shown.is_waiting = true;
                }
            }
            Action::SetCursor(id, cursor) => {
                display.send(&Request::SetCursor(id, cursor), None)?;
            }
            Action::Close(id) => {
                let position = self
                    .windows
                    .iter()
                    .position(|shown| shown.window.id() == id);
                if let Some(position) = position {
                    self.windows.remove(position).window.close(display)?;
                }
            }
        }
        Ok(())
    }
}

impl Shown {
    fn draw(&mut self, display: &Display, server: &Server<Rc<MemoryFile>>) -> Result<(), Error> {
        if !self.is_waiting {
            return Ok(());
        }
        let Some(image) = self.window.drawable() else {
            return Ok(());
        };
        let stale = core::mem::replace(&mut self.stale[image as usize], EMPTY);
        server.draw(self.window.id(), stale, |x, y, pixels| {
            self.window.write(image, x, y, pixels);
        });
        let changed = core::mem::replace(&mut self.changed, EMPTY);
        self.is_waiting = false;
        self.window
            .present(display, image, area(changed).as_slice())
    }
}

fn area(changed: Rect) -> Option<Area> {
    let size = Size::new(
        changed.width.try_into().ok()?,
        changed.height.try_into().ok()?,
    )?;
    Some(Area {
        x: changed.x.try_into().ok()?,
        y: changed.y.try_into().ok()?,
        size,
    })
}
