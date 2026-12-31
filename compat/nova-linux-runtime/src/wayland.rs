//! Finestre del programma: la presa del protocollo Wayland, dietro cui ci sono il traduttore e il servizio grafico di
//! NOVA OS.
//!
//! Passano da qui anche gli appunti: il servizio grafico decide quando il programma li può leggere, e lo decide guardando
//! le sue finestre. Chi copia e incolla da un'altra connessione, che non ne ha, usa quindi quella delle finestre.
//!
//! Gli eventi si elaborano quando il programma legge o attende: finché calcola senza farlo, la sua finestra non risponde.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::rc::{Rc, Weak};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::time::Duration;

use nova_display_client::{
    Area, Clipboard, Display, Door, EVENTS_LENGTH, Error, EventKind, MAX_CLIPBOARD, Operation,
    Size, Window, WindowId,
};
use nova_display_protocol::{Load, Request};
use nova_linux_abi::Errno;
use nova_linux_wayland::{Action, Rect, Server};

use crate::dialogs::DOCUMENTS;
use crate::files::{ENDED, HUNG_UP, INPUT, OUTPUT, Open};
use crate::shared::MemoryFile;
use crate::sockets::Waited;

/// Con cui i programmi trovano la presa. La cartella esiste sempre, e la possono usare anche per altro.
const VARIABLES: [&str; 4] = [
    "XDG_RUNTIME_DIR=/tmp",
    "WAYLAND_DISPLAY=wayland-0",
    // Senza, le librerie Qt cercano X11.
    "XDG_SESSION_TYPE=wayland",
    // OpenGL non c'è: chi lo cerca prima di accettare un componente che disegna con il processore può rinunciare.
    "WGPU_BACKEND=vulkan",
];
/// L'emulazione di QEMU sbaglia una lettura AVX2 di Mesa (`vpgatherdd`): sfumature inventate, e programmi interrotti.
/// Su un processore vero, anche in una macchina virtuale con KVM, non serve.
const EMULATED: &str = "GALLIUM_OVERRIDE_CPU_CAPS=sse4.1";

pub(crate) fn variables() -> impl Iterator<Item = Vec<u8>> {
    let is_emulated = crate::calls::arch::is_emulated();
    (VARIABLES.into_iter().chain(is_emulated.then_some(EMULATED)))
        .map(|text| text.as_bytes().to_vec())
}

/// La presa, che non è un file vero.
pub(crate) const SOCKET: &[u8] = b"/tmp/wayland-0";
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Attesa degli appunti. Il servizio grafico risponde subito, ma può avere altro da fare.
const PATIENCE: Duration = Duration::from_secs(2);
const EMPTY: Rect = Rect {
    x: 0,
    y: 0,
    width: 0,
    height: 0,
};

/// Connessione del programma, con le sue finestre.
pub(crate) struct Screen(Rc<RefCell<State>>);

/// L'ultima connessione del programma che ha aperto una finestra.
#[derive(Clone, Default)]
pub(crate) struct Windowed(Rc<RefCell<Weak<RefCell<State>>>>);

struct State {
    windowed: Windowed,
    display: Rc<Display>,
    /// I file scambiati con il programma: memoria oppure flussi.
    server: Server<Rc<Open>>,
    windows: Vec<Shown>,
    /// Eventi arrivati mentre si attendevano gli appunti.
    postponed: VecDeque<(WindowId, EventKind)>,
    /// Testi che il programma sta copiando, o ha trascinato via, e da quale sorgente.
    copied: Vec<(Rc<Open>, u32, Purpose)>,
    /// Testi che il programma sta incollando, e quanti byte ha già ricevuto.
    pasted: Vec<(Rc<Open>, Rc<[u8]>, usize)>,
    /// Ciò che l'utente ha lasciato per ultimo su una finestra: il programma può chiederlo più volte.
    dropped: Rc<[u8]>,
    /// Il servizio grafico non c'è più.
    is_over: bool,
}

/// A che cosa serve un testo del programma.
#[derive(Clone, Copy)]
enum Purpose {
    Copy,
    /// Una password: gli appunti la dimenticano presto.
    CopyBriefly,
    /// L'utente lo ha lasciato su un'altra applicazione.
    Give,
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
    /// Con `sees_documents` l'utente può trascinare i propri documenti sulle finestre del programma.
    pub(crate) fn open(
        door: &Door,
        windowed: &Windowed,
        sees_documents: bool,
    ) -> Result<Self, Errno> {
        let channel = door.open().map_err(|_| Errno::Refused)?;
        let mut server = Server::default();
        if sees_documents {
            server.take_files();
        }
        Ok(Self(Rc::new(RefCell::new(State {
            windowed: windowed.clone(),
            display: Rc::new(Display(channel)),
            server,
            windows: Vec::new(),
            postponed: VecDeque::new(),
            copied: Vec::new(),
            pasted: Vec::new(),
            dropped: Rc::default(),
            is_over: false,
        }))))
    }

    /// Byte e file inviati dal programma.
    pub(crate) fn send(&self, data: &[u8], files: Vec<Rc<Open>>) -> Result<usize, Errno> {
        let state = &mut *self.0.borrow_mut();
        if state.is_over || state.server.is_broken() {
            return Err(Errno::Pipe);
        }
        let read = |file: &Rc<Open>, position: u64, target: &mut [u8]| {
            file.memory()
                .is_some_and(|file| file.copy_to(position, target).is_ok())
        };
        state.server.receive(data, files, nova_rt::now(), &read);
        state.settle();
        if !state.windows.is_empty() {
            *state.windowed.0.borrow_mut() = Rc::downgrade(&self.0);
        }
        Ok(data.len())
    }

    /// Al massimo `limit` byte per il programma, e i file che li accompagnano. Niente quando la connessione è finita.
    pub(crate) fn receive(
        &self,
        limit: usize,
        changed: &Cell<bool>,
    ) -> Result<(Vec<u8>, Vec<Rc<Open>>), Errno> {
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

    /// Quando [`Self::events`] può cambiare senza un avviso.
    pub(crate) fn next(&self) -> Option<Duration> {
        self.0.borrow().server.next_time()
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
        if self.move_texts() | self.server.advance(nova_rt::now()) {
            changed.set(true);
        }
        while let Some((window, event)) = self.postponed.pop_front() {
            self.handle(window, event);
            self.settle();
            changed.set(true);
        }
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
        // I caratteri in attesa possono chiederne subito un'altra.
        while let Some(text) = self.server.wanted_keymap()
            && !self.is_over
        {
            let length = text.len() as u32;
            match MemoryFile::with_content(&text) {
                Ok(file) => {
                    let file = Open::in_memory(file);
                    self.server.give_keymap(length, || Rc::clone(&file));
                }
                Err(_) => self.is_over = true,
            }
        }
        while let Some(action) = self.server.take_action() {
            self.is_over |= self.execute(action).is_err();
        }
        while let Some(file) = self.server.take_paste() {
            let main = self.main();
            let text = match &main {
                Some(main) => main.borrow_mut().clipboard(),
                None => self.clipboard(),
            };
            match text {
                Ok(text) => self.pasted.push((file, text.into(), 0)),
                Err(_) => self.is_over = true,
            }
        }
        while let Some(file) = self.server.take_drop() {
            self.pasted.push((file, Rc::clone(&self.dropped), 0));
        }
        self.move_texts();
        for shown in &mut self.windows {
            self.is_over |= shown.draw(&self.display, &self.server).is_err();
        }
    }

    /// La connessione con le finestre, se è un'altra.
    fn main(&self) -> Option<Rc<RefCell<Self>>> {
        let main = self
            .windows
            .is_empty()
            .then(|| self.windowed.0.borrow().upgrade());
        // Questa è già in uso, quindi non può essere lei.
        main.flatten().filter(|main| main.try_borrow_mut().is_ok())
    }

    /// Il testo degli appunti, vuoto se il programma non li può leggere. Attende la risposta: spesso chi incolla guarda
    /// solo il proprio flusso, e non farebbe arrivare gli eventi.
    fn clipboard(&mut self) -> Result<Vec<u8>, Error> {
        let clipboard = Clipboard::request(&self.display)?;
        self.answer(&clipboard)
    }

    /// Attende la risposta del servizio a una di queste richieste.
    fn answer(&mut self, clipboard: &Clipboard) -> Result<Vec<u8>, Error> {
        let end = nova_rt::now() + PATIENCE;
        let mut buffer = [0; EVENTS_LENGTH];
        loop {
            let left = end.saturating_sub(nova_rt::now());
            let mut answer = None;
            for event in self.display.receive(&mut buffer, Some(left))? {
                match event.kind {
                    EventKind::Pasted(length) => answer = Some(length as usize),
                    EventKind::Denied(Operation::Paste, _) => answer = Some(0),
                    kind => self.postponed.push_back((event.window, kind)),
                }
            }
            if let Some(length) = answer {
                let mut text = vec![0; length.min(MAX_CLIPBOARD)];
                clipboard.read(&mut text);
                return Ok(text);
            }
        }
    }

    /// Fa proseguire i testi copiati e incollati. Vero se il programma ha qualcosa di nuovo da leggere.
    fn move_texts(&mut self) -> bool {
        let mut is_new = false;
        let main = self.main();
        let display = main.map_or_else(
            || Rc::clone(&self.display),
            |main| Rc::clone(&main.borrow().display),
        );
        // Quando il programma chiude il file, il testo è completo.
        for (file, source, purpose) in self
            .copied
            .extract_if(.., |(file, ..)| Rc::strong_count(file) == 1)
        {
            let length = file.memory().map_or(0, |file| file.length());
            let mut text = vec![0; length.min(MAX_CLIPBOARD as u64 + 1) as usize];
            if let Some(file) = file.memory() {
                self.is_over |= file.read(0, &mut text).is_err();
            }
            let text = String::from_utf8_lossy(&text);
            let send = match purpose {
                Purpose::Copy => Clipboard::copy,
                Purpose::CopyBriefly => Clipboard::copy_briefly,
                Purpose::Give => Clipboard::give,
            };
            // Un testo troppo lungo non si copia.
            self.is_over |= !text.is_empty() && send(&display, &text).is_err();
            match purpose {
                Purpose::Give => self.server.finish_give(source),
                _ => self.server.finish_copy(source),
            }
        }
        self.pasted.retain_mut(|(file, text, sent)| {
            while *sent < text.len() {
                match file.try_write(&text[*sent..]) {
                    Ok(count) if count > 0 => *sent += count,
                    Err(Errno::TryAgain) => return true,
                    _ => break,
                }
                is_new = true;
            }
            // Finito il testo, o se il programma non legge più, il flusso si chiude.
            is_new = true;
            false
        });
        is_new
    }

    /// Chiede al programma il testo di una sorgente.
    fn collect(&mut self, source: u32, purpose: Purpose) {
        let Ok(file) = MemoryFile::new().map(Open::in_memory) else {
            self.is_over = true;
            return;
        };
        self.server.collect(source, Rc::clone(&file));
        self.copied.push((file, source, purpose));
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
            Action::Copy { source, is_secret } => {
                let purpose = if is_secret {
                    Purpose::CopyBriefly
                } else {
                    Purpose::Copy
                };
                self.collect(source, purpose);
            }
            Action::Give(source) => self.collect(source, Purpose::Give),
            Action::Carry(id, cargo) => display.send(&Request::Carry(id, cargo), None)?,
            Action::Accept(id, is_accepted) => {
                display.send(&Request::AcceptCargo(id, is_accepted), None)?;
            }
            Action::Receive(load) => {
                let request = Clipboard::receive(display)?;
                let content = self.answer(&request)?;
                self.dropped = match load {
                    Load::Files => addresses(&content).into(),
                    _ => content.into(),
                };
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

/// Indirizzi dei documenti, come li vede il programma, da percorsi scritti uno per riga.
fn addresses(paths: &[u8]) -> Vec<u8> {
    let mut addresses = Vec::new();
    for path in paths.split(|byte| *byte == b'\n') {
        if path.is_empty() {
            continue;
        }
        addresses.extend(b"file://");
        for byte in [DOCUMENTS, b"/", path].concat() {
            if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
                addresses.push(byte);
            } else {
                addresses.extend(format!("%{byte:02X}").bytes());
            }
        }
        addresses.extend(b"\r\n");
    }
    addresses
}

impl Shown {
    fn draw(&mut self, display: &Display, server: &Server<Rc<Open>>) -> Result<(), Error> {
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
