//! Programmi collegati e memorie delle loro finestre.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::time::Duration;

use nova_compositor::Contents;
use nova_display_protocol::{EVENTS, MAX_EVENTS, PROTOCOL, Request, encode_events};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message, Received};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_window_manager::{ClientId, MemoryId, WindowManager};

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
        if let Some(memory) = self.0.get(&memory) {
            memory.read(offset, target);
        }
    }
}

struct Program {
    client: ClientId,
    channel: Channel,
}

/// Motivo per cui un programma viene scollegato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reason {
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

    /// Restituisce il canale da consegnare a un nuovo programma, se c'è posto.
    pub(crate) fn add(&mut self, windows: &mut WindowManager) -> Option<Channel> {
        let [channel, far] = Channel::pair().ok()?;
        let client = windows.connect()?;
        self.programs.push(Program { client, channel });
        Some(far)
    }

    /// Esegue le richieste arrivate. Restituisce falso se nulla può essere cambiato.
    pub(crate) fn read(&mut self, windows: &mut WindowManager) -> bool {
        let mut has_news = false;
        let Self {
            programs, memories, ..
        } = self;
        programs.retain(|program| {
            for _ in 0..BATCH {
                match program.read(windows, memories) {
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

impl Program {
    /// Esegue una richiesta. `Ok(false)` se non ce ne sono.
    fn read(&self, windows: &mut WindowManager, memories: &mut Memories) -> Result<bool, Reason> {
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
            _ => windows
                .request(self.client, &request)
                .map_err(|_| Reason::Wrong)?,
        }
        Ok(true)
    }
}
