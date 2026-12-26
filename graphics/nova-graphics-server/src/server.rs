//! Ciclo del servizio: attende richieste, tasti, clic, driver e gestore, e mostra al massimo un'immagine per ogni
//! aggiornamento dello schermo.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use nova_compositor::style;
use nova_display_protocol::control::{self, Access, Timing, reply};
use nova_renderer::VelloEngine;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_service::{Manager, Resources};
use nova_theme::{MinuteOfDay, Preferences, ResolvedTheme, ThemeError, themes};
use nova_window_manager::WindowManager;

use crate::inputs::Inputs;
use crate::programs::Programs;
use crate::screens::Screens;

/// Canali di chi avvia i programmi: il sistema e la sessione di ogni utente.
const MAX_CONTROLS: usize = 8;
/// Attesa tra due richieste di un nuovo driver, e tra due invii a chi non legge.
const RETRY: Duration = Duration::from_millis(100);
/// Attesa massima tra due richieste di un driver di input.
const MAX_RETRY: Duration = Duration::from_secs(2);
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Motivo per cui il servizio si interrompe. Il gestore lo riavvia.
#[derive(Debug)]
pub(crate) enum Problem {
    /// Il kernel ha rifiutato una richiesta.
    Call(#[expect(dead_code, reason = "compare nel registro")] CallError),
    /// Il gestore non ha consegnato ciò che la dichiarazione prevede.
    Resources,
    /// La cartella degli sfondi non è utilizzabile.
    Files,
    /// Uno schermo ha dimensioni che non si possono usare.
    Screen,
    /// Le regole per clic, tasti e gesti non sono utilizzabili.
    Interaction,
    Theme(#[expect(dead_code, reason = "compare nel registro")] ThemeError),
    Drawing(#[expect(dead_code, reason = "compare nel registro")] String),
}

impl From<CallError> for Problem {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Finché non c'è un'applicazione per le impostazioni vale l'aspetto predefinito.
fn theme() -> Result<ResolvedTheme, Problem> {
    let noon = MinuteOfDay::new(12, 0).unwrap_or_else(|| unreachable!());
    Preferences::default()
        .resolve(themes::ALL, noon)
        .map_err(Problem::Theme)
}

struct Server {
    manager: Manager,
    windows: WindowManager,
    programs: Programs,
    controls: Vec<Channel>,
    screens: Screens,
    inputs: Inputs,
    painter: VelloEngine,
    /// Qualcosa può essere cambiato dall'ultima immagine.
    is_stale: bool,
    /// Prima di questo istante lo schermo non mostrerebbe un'altra immagine.
    next_image: Duration,
    /// Quando chiedere di nuovo un driver.
    next_request: Option<Duration>,
    request_delay: Duration,
    /// Quando cambia l'avviso per chi legge lo schermo.
    notice_end: Option<Duration>,
    /// Tempi delle immagini, per chi li chiede.
    timing: Timing,
}

/// Lavora finché il gestore non chiude il canale.
pub(crate) fn run(manager: Manager) -> Result<(), Problem> {
    let resources = manager.first_resources()?.ok_or(Problem::Resources)?;
    let [driver, inputs, wallpapers, _] = resources;
    let theme = theme()?;
    let mut server = Server {
        manager,
        windows: WindowManager::new(style(&theme), Vec::new()),
        programs: Programs::default(),
        controls: Vec::new(),
        screens: Screens::new(Channel(wallpapers.ok_or(Problem::Resources)?), theme)?,
        inputs: Inputs::new()?,
        painter: VelloEngine::new(true),
        is_stale: true,
        next_image: Duration::ZERO,
        next_request: None,
        request_delay: RETRY,
        notice_end: None,
        timing: Timing::default(),
    };
    server.connect(driver, inputs)?;
    server.draw()?;
    server.manager.announce()?;
    log!("Servizio grafico pronto");
    while server.turn()? {}
    Ok(())
}

impl Server {
    /// Usa i driver appena consegnati, tranne quelli già in uso.
    fn connect(&mut self, driver: Option<Handle>, inputs: Option<Handle>) -> Result<(), Problem> {
        if let Some(driver) = driver
            && !self.screens.has_driver()
        {
            self.screens.connect(Channel(driver), &mut self.windows)?;
            self.is_stale = true;
        }
        self.inputs.connect(inputs);
        Ok(())
    }

    /// Un giro del ciclo. Falso se il gestore ha chiuso il canale.
    fn turn(&mut self) -> Result<bool, Problem> {
        let handles: Vec<&Handle> = [&self.manager.channel().0]
            .into_iter()
            .chain(self.screens.handles())
            .chain(self.inputs.handles())
            .chain(self.controls.iter().map(|control| &control.0))
            .chain(self.programs.handles())
            .collect();
        let first_input = 1 + self.screens.handles().count();
        let ready = match wait(&handles, self.timeout()) {
            Ok(ready) => Some(ready),
            Err(CallError::TimedOut) => None,
            Err(error) => return Err(error.into()),
        };

        if !self.manager.answer()? {
            return Ok(false);
        }
        while let Some(new) = self.manager.take_client() {
            // Un canale che ne crea altri spetta solo a chi ha avviato il gestore, non ai servizi.
            if new.name().is_empty() && self.controls.len() < MAX_CONTROLS {
                self.controls.push(new.channel);
            }
        }
        if let Some(resources) = self.manager.take_resources() {
            let [driver, inputs, ..]: Resources = resources;
            self.connect(driver, inputs)?;
        }
        // Prima di tutto il resto: il puntatore deve seguire la mano.
        let input = ready.and_then(|ready| ready.checked_sub(first_input));
        if self.inputs.read(input, &mut self.windows) {
            self.is_stale = true;
            self.point()?;
        }
        // L'avviso di un cambiamento segue il canale del gestore, e chi lo attende lo consuma.
        if ready == Some(1) && self.screens.has_driver() {
            self.screens.refresh(&mut self.windows)?;
            self.is_stale = true;
        }
        self.screens.check();
        self.answer_controls();
        self.is_stale |= self.programs.read(&mut self.windows);
        // Un programma può averne cambiato la forma, o la finestra sotto può essere un'altra.
        self.point()?;
        self.warn()?;
        if self.is_stale && nova_rt::now() >= self.next_image {
            self.draw()?;
        }
        self.programs.send_events(&mut self.windows);
        self.request_driver();
        Ok(true)
    }

    /// Fa vedere all'utente chi ha appena letto lo schermo.
    fn warn(&mut self) -> Result<(), Problem> {
        let now = nova_rt::now();
        self.notice_end = self.windows.next_reader_end(now);
        let mut readers = self.windows.readers(now);
        let text = readers.next().map(|name| match readers.count() {
            0 => format!("«{name}» sta leggendo lo schermo"),
            others => format!("«{name}» e altri {others} stanno leggendo lo schermo"),
        });
        self.is_stale |= self
            .screens
            .set_notice(text.as_deref(), &mut self.painter)?;
        Ok(())
    }

    fn timeout(&self) -> Option<Duration> {
        // Senza schermi non c'è nulla da disegnare: conta solo l'arrivo di un nuovo driver.
        let can_draw = self.is_stale && self.screens.has_driver();
        let image = can_draw.then_some(self.next_image);
        let events = self.programs.is_blocked.then(|| nova_rt::now() + RETRY);
        [
            image,
            events,
            self.next_request,
            self.notice_end,
            self.inputs.next_turn(),
        ]
        .into_iter()
        .flatten()
        .min()
        .map(|end| end.saturating_sub(nova_rt::now()))
    }

    fn point(&mut self) -> Result<(), Problem> {
        let cursor = self.inputs.cursor(&self.windows);
        let position = self.windows.pointer_position();
        self.is_stale |= self.screens.point(cursor, position, &mut self.painter)?;
        Ok(())
    }

    /// Mostra lo stato attuale. Senza schermi i programmi attendono: nessuno vedrebbe ciò che disegnano.
    fn draw(&mut self) -> Result<(), Problem> {
        if !self.screens.has_driver() {
            return Ok(());
        }
        let started = nova_rt::now();
        let changed = self.windows.compose(started);
        self.screens.draw(
            &self.windows,
            &changed,
            &mut self.painter,
            self.programs.contents(),
        )?;
        let ended = nova_rt::now();
        self.timing.add(ended.saturating_sub(started));
        self.windows.shown(ended);
        if self.windows.next_capture().is_some() {
            self.programs
                .deliver_capture(&mut self.windows, &mut self.screens);
        }
        self.programs.clean(&self.windows);
        // Chi attende un'altra immagine la riceve al prossimo aggiornamento.
        self.is_stale = self.windows.next_capture().is_some();
        self.next_image = started + self.screens.period();
        Ok(())
    }

    /// Se manca un driver ne chiede un altro, finché non arriva. Senza schermo non si vede nulla, quindi si
    /// riprova spesso; un dispositivo di input può non tornare più.
    fn request_driver(&mut self) {
        let now = nova_rt::now();
        let delay = if !self.screens.has_driver() {
            RETRY
        } else if self.inputs.is_incomplete() {
            self.request_delay
        } else {
            self.next_request = None;
            self.request_delay = RETRY;
            return;
        };
        match self.next_request {
            None => self.next_request = Some(now + delay),
            Some(next) if now >= next => {
                self.manager.ask_resources();
                self.request_delay = (2 * delay).min(MAX_RETRY);
                self.next_request = Some(now + self.request_delay);
            }
            Some(_) => {}
        }
    }

    fn answer_controls(&mut self) {
        let mut index = 0;
        while let Some(control) = self.controls.get(index) {
            let mut data = [0; control::MAX_LENGTH];
            let access = match control.receive(&mut data, NOW) {
                Err(CallError::TimedOut) => {
                    index += 1;
                    continue;
                }
                Ok(received)
                    if (received.protocol, received.kind)
                        == (control::PROTOCOL, control::MEASURE) =>
                {
                    let mut message = Message {
                        protocol: control::PROTOCOL,
                        kind: reply::MEASURED,
                        data: &core::mem::take(&mut self.timing).encode(),
                        ..Message::default()
                    };
                    if control.send(&mut message, NOW).is_err() {
                        self.controls.swap_remove(index);
                    }
                    continue;
                }
                Ok(received) if received.protocol == control::PROTOCOL => {
                    Access::decode(received.kind, &data[..received.length])
                }
                _ => None,
            };
            let Some(access) = access else {
                // Chiuso, oppure non segue il protocollo. I canali che ha creato restano validi, ma gli
                // appunti possono essere di un utente che è uscito.
                self.controls.swap_remove(index);
                self.windows.clear_clipboard();
                continue;
            };
            let shared = match access {
                Access::Windows(program) => self.programs.add(&mut self.windows, program),
                Access::Control => self.add_control(),
            };
            let kind = if shared.is_some() {
                reply::SHARED
            } else {
                reply::FULL
            };
            let mut message = Message {
                protocol: control::PROTOCOL,
                kind,
                data: &[],
                handles: [shared.map(|channel| channel.0), None, None, None],
            };
            // Se la risposta non parte il canale appena creato si chiude, e il programma viene tolto.
            let is_sent = self
                .controls
                .get(index)
                .is_some_and(|control| control.send(&mut message, NOW).is_ok());
            if is_sent {
                index += 1;
            } else {
                self.controls.swap_remove(index);
            }
        }
    }

    fn add_control(&mut self) -> Option<Channel> {
        if self.controls.len() >= MAX_CONTROLS {
            return None;
        }
        let [channel, far] = Channel::pair().ok()?;
        self.controls.push(channel);
        Some(far)
    }
}
