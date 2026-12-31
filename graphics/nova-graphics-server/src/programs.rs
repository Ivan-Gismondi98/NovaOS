//! Programmi collegati e memorie delle loro finestre.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_compositor::Contents;
use nova_display_protocol::control;
use nova_display_protocol::{
    BRIEF_COPY, EVENTS, MAX_CLIPBOARD, MAX_EVENTS, News, PIXEL_LENGTH, PROTOCOL, Request,
    encode_events,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message, Received};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_window_manager::{ClientId, MemoryId, PasteSource, WindowManager};

use crate::host::Host;
use crate::screens::Screens;

/// Messaggi letti di seguito da un programma, prima di passare agli altri.
const BATCH: usize = 32;
const MAX_MESSAGE: usize = 1024;
/// Byte di un evento.
const EVENT_LENGTH: usize = 24;
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Memorie delle finestre. Solo chi le ha consegnate può scriverci, anche mentre si leggono.
#[derive(Default)]
struct Memories(BTreeMap<MemoryId, Mapping>);

impl Contents for Memories {
    fn read(&self, memory: MemoryId, offset: usize, target: &mut [u8]) {
        match self.0.get(&memory) {
            Some(memory) => memory.read(offset, target),
            // Non deve accadere. Ciò che c'era prima può essere di un'altra finestra.
            None => target.fill(0),
        }
    }
}

struct Program {
    client: ClientId,
    channel: Channel,
    /// Assente se non è un'applicazione. Serve solo a indicarla al kernel.
    process: Option<Handle>,
    /// Dove scrivere l'immagine dello schermo che attende.
    capture: Option<Mapping>,
    /// Vuole sapere com'è fatto ogni schermo, adesso e a ogni cambiamento.
    follows_screens: bool,
    /// Attende di saperlo.
    wants_screens: bool,
}

/// Motivo per cui un programma viene scollegato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    Finished,
    /// Ha inviato una richiesta che non rispetta il protocollo.
    Wrong,
}

#[derive(Default)]
pub(crate) struct Programs {
    programs: Vec<Program>,
    memories: Memories,
    /// Un programma non legge i propri eventi: si riprova più tardi.
    pub(crate) is_blocked: bool,
}

impl Programs {
    pub(crate) fn contents(&self) -> &dyn Contents {
        &self.memories
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        self.programs.iter().map(|program| &program.channel.0)
    }

    /// Processo dell'applicazione a cui appartiene la finestra con il focus.
    pub(crate) fn focused_process(&self, windows: &WindowManager) -> Option<(ClientId, &Handle)> {
        let client = windows.focused()?.client;
        let mut programs = self.programs.iter();
        let program = programs.find(|program| program.client == client)?;
        Some((client, program.process.as_ref()?))
    }

    /// Restituisce il canale da consegnare a un nuovo programma, se c'è posto.
    pub(crate) fn add(
        &mut self,
        windows: &mut WindowManager,
        program: control::Program,
        process: Option<Handle>,
    ) -> Option<Channel> {
        let [channel, far] = Channel::pair().ok()?;
        let client = windows.connect(program)?;
        self.programs.push(Program {
            client,
            channel,
            process,
            capture: None,
            follows_screens: false,
            wants_screens: false,
        });
        Some(far)
    }

    /// Esegue le richieste arrivate. Restituisce falso se nulla può essere cambiato.
    pub(crate) fn read(&mut self, windows: &mut WindowManager, host: &mut Host) -> bool {
        let mut has_news = false;
        let Self {
            programs, memories, ..
        } = self;
        programs.retain_mut(|program| {
            for _ in 0..BATCH {
                match program.read(windows, memories, host) {
                    Ok(true) => has_news = true,
                    Ok(false) => break,
                    Err(reason) => {
                        if reason == Reason::Wrong {
                            log!("Programma scollegato: richiesta grafica errata");
                        }
                        windows.disconnect(program.client);
                        has_news = true;
                        return false;
                    }
                }
            }
            true
        });
        if has_news {
            self.clean(windows);
        }
        has_news
    }

    /// Consegna l'immagine di uno schermo al programma che attende da più tempo. Va
    /// chiamata subito dopo aver disegnato: solo allora le memorie sono quelle dell'ultima immagine.
    pub(crate) fn deliver_capture(&mut self, windows: &mut WindowManager, screens: &mut Screens) {
        let Some((client, screen)) = windows.next_capture() else {
            return;
        };
        let mut programs = self.programs.iter_mut();
        let program = programs.find(|program| program.client == client);
        let target = program.and_then(|program| program.capture.take());
        let size = target.and_then(|target| {
            let size = screens.pixels(screen as usize)?;
            let stride = size.width() as usize * PIXEL_LENGTH;
            if stride * size.height() as usize <= target.length() {
                let mut offset = 0;
                screens.capture(screen as usize, &self.memories, |row| {
                    target.write(offset, row);
                    offset += row.len();
                });
            }
            Some(size)
        });
        windows.captured(client, size, nova_rt::now());
    }

    /// Gli schermi sono cambiati: chi li segue va informato.
    pub(crate) fn screens_changed(&mut self) {
        for program in &mut self.programs {
            program.wants_screens = program.follows_screens;
        }
    }

    /// Risponde a chi ha chiesto com'è fatto ogni schermo. La trasparenza si misura solo se qualcuno attende.
    pub(crate) fn describe_screens(&mut self, windows: &mut WindowManager, screens: &mut Screens) {
        for program in &mut self.programs {
            if core::mem::take(&mut program.wants_screens) {
                let cost = screens.transparency_cost();
                windows.describe_screens(program.client, screens.infos(), cost);
            }
        }
    }

    /// Lascia le memorie che nessuna finestra usa più.
    pub(crate) fn clean(&mut self, windows: &WindowManager) {
        self.memories.0.retain(|id, _| windows.is_used(*id));
    }

    /// Consegna gli eventi in attesa. Un programma che non li legge non ferma gli altri.
    pub(crate) fn send_events(&mut self, windows: &mut WindowManager) {
        self.is_blocked = false;
        let disconnected = windows.take_disconnected();
        self.programs.retain(|program| {
            if disconnected.contains(&program.client) {
                return false;
            }
            loop {
                let events = windows.events(program.client);
                if events.is_empty() {
                    self.is_blocked |= !program.send_news(windows);
                    return true;
                }
                let mut data = [0; MAX_EVENTS * EVENT_LENGTH];
                let (count, length) = encode_events(&events, &mut data);
                let mut message = Message {
                    protocol: PROTOCOL,
                    kind: EVENTS,
                    data: &data[..length],
                    ..Message::default()
                };
                match program.channel.send(&mut message, NOW) {
                    Ok(()) => windows.sent(program.client, count),
                    Err(CallError::TimedOut) => {
                        self.is_blocked = true;
                        return true;
                    }
                    // Se il programma è finito lo indica la prossima lettura.
                    Err(_) => return true,
                }
            }
        });
    }
}

/// Consegna gli appunti a un programma che può leggerli.
pub(crate) fn deliver(
    windows: &mut WindowManager,
    client: ClientId,
    memory: &Mapping,
) -> Result<(), Reason> {
    let write = |text: &[u8]| {
        if text.len() <= memory.length() {
            memory.write(0, text);
        }
    };
    windows
        .finish_paste(client, write)
        .map_err(|_| Reason::Wrong)
}

impl Program {
    /// Comunica alla scrivania le finestre cambiate. Falso se non legge: si riprova più tardi, e conta solo lo
    /// stato di allora.
    fn send_news(&self, windows: &mut WindowManager) -> bool {
        while let Some(news) = windows.news(self.client) {
            let mut data = [0; News::MAX_LENGTH];
            let (kind, length) = news.encode(&mut data);
            let mut message = Message {
                protocol: PROTOCOL,
                kind,
                data: &data[..length],
                ..Message::default()
            };
            match self.channel.send(&mut message, NOW) {
                Ok(()) => windows.news_sent(self.client, &news),
                Err(CallError::TimedOut) => return false,
                Err(_) => return true,
            }
        }
        true
    }

    /// Esegue una richiesta. `Ok(false)` se non ce ne sono.
    fn read(
        &mut self,
        windows: &mut WindowManager,
        memories: &mut Memories,
        host: &mut Host,
    ) -> Result<bool, Reason> {
        let mut data = [0; MAX_MESSAGE];
        let received = match self.channel.receive(&mut data, NOW) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return Ok(false),
            Err(_) => return Err(Reason::Finished),
        };
        let Received {
            protocol,
            kind,
            length,
            handles,
            ..
        } = received;
        let request = Request::decode(kind, &data[..length]);
        let request = request.filter(|request| {
            protocol == PROTOCOL && handles.iter().flatten().count() == request.handles()
        });
        let request = request.ok_or(Reason::Wrong)?;
        let [memory, ..] = handles;
        match (request, memory) {
            (Request::Attach(window, configuration), Some(memory)) => {
                let memory = SharedMemory(memory).map(false).map_err(|_| Reason::Wrong)?;
                let id = windows
                    .attach(self.client, window, configuration, memory.length())
                    .map_err(|_| Reason::Wrong)?;
                if let Some(id) = id {
                    memories.0.insert(id, memory);
                }
            }
            (Request::Copy(length) | Request::CopyBriefly(length), Some(memory)) => {
                let length = length as usize;
                let memory = SharedMemory(memory).map(false).map_err(|_| Reason::Wrong)?;
                if length > MAX_CLIPBOARD || length > memory.length() {
                    return Err(Reason::Wrong);
                }
                let read = || {
                    let mut text = vec![0; length];
                    memory.read(0, &mut text);
                    text
                };
                let is_brief = matches!(request, Request::CopyBriefly(_));
                let until = is_brief.then(|| nova_rt::now() + BRIEF_COPY);
                windows
                    .copy(self.client, until, read)
                    .map_err(|_| Reason::Wrong)?;
            }
            (Request::DrawTitle(image), Some(memory)) => {
                let memory = SharedMemory(memory).map(false).map_err(|_| Reason::Wrong)?;
                if image.length() > memory.length() {
                    return Err(Reason::Wrong);
                }
                // Una copia: la scrivania potrebbe ancora modificare la sua.
                let read = || {
                    let mut coverage = vec![0; image.length()];
                    memory.read(0, &mut coverage);
                    coverage
                };
                windows
                    .draw_title(self.client, &image, read)
                    .map_err(|_| Reason::Wrong)?;
            }
            (Request::Paste, Some(memory)) => {
                let memory = SharedMemory(memory).map(true).map_err(|_| Reason::Wrong)?;
                let source = windows.request_paste(self.client);
                match source.map_err(|_| Reason::Wrong)? {
                    PasteSource::Nothing => {}
                    PasteSource::Own => deliver(windows, self.client, &memory)?,
                    PasteSource::Any => {
                        if let Err(memory) = host.ask(windows, self.client, memory) {
                            deliver(windows, self.client, &memory)?;
                        }
                    }
                }
            }
            (Request::GiveCargo(length), Some(memory)) => {
                let length = length as usize;
                let memory = SharedMemory(memory).map(false).map_err(|_| Reason::Wrong)?;
                if length > MAX_CLIPBOARD || length > memory.length() {
                    return Err(Reason::Wrong);
                }
                let read = || {
                    let mut text = vec![0; length];
                    memory.read(0, &mut text);
                    text
                };
                windows
                    .give_cargo(self.client, read)
                    .map_err(|_| Reason::Wrong)?;
            }
            (Request::ReadCargo, Some(memory)) => {
                let memory = SharedMemory(memory).map(true).map_err(|_| Reason::Wrong)?;
                let write = |text: &[u8]| {
                    if text.len() <= memory.length() {
                        memory.write(0, text);
                    }
                };
                windows
                    .read_cargo(self.client, write)
                    .map_err(|_| Reason::Wrong)?;
            }
            (Request::Capture(screen), Some(memory)) => {
                let memory = SharedMemory(memory).map(true).map_err(|_| Reason::Wrong)?;
                let is_accepted = windows
                    .request_capture(self.client, screen)
                    .map_err(|_| Reason::Wrong)?;
                self.capture = is_accepted.then_some(memory);
            }
            (Request::DescribeScreens, None) => {
                self.follows_screens = true;
                self.wants_screens = true;
            }
            _ => windows
                .request(self.client, &request)
                .map_err(|_| Reason::Wrong)?,
        }
        Ok(true)
    }
}
