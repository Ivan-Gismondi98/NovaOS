//! Ciclo del servizio: attende richieste, driver e gestore, e mostra al massimo un'immagine per ogni
//! aggiornamento dello schermo.

use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use nova_compositor::style;
use nova_display_protocol::control::{self, Access, reply};
use nova_renderer::VelloEngine;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_service::{Manager, Resources};
use nova_theme::{MinuteOfDay, Preferences, ResolvedTheme, ThemeError, themes};
use nova_window_manager::WindowManager;

use crate::programs::Programs;
use crate::screens::Screens;

/// Canali di chi avvia i programmi: il sistema e la sessione di ogni utente.
const MAX_CONTROLS: usize = 8;
/// Attesa tra due richieste di un nuovo driver, e tra due invii a chi non legge.
const RETRY: Duration = Duration::from_millis(100);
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
    painter: VelloEngine,
    /// Qualcosa può essere cambiato dall'ultima immagine.
    is_stale: bool,
    /// Prima di questo istante lo schermo non mostrerebbe un'altra immagine.
    next_image: Duration,
    /// Quando chiedere di nuovo un driver.
    next_request: Option<Duration>,
}

/// Lavora finché il gestore non chiude il canale.
pub(crate) fn run(manager: Manager) -> Result<(), Problem> {
    let resources = manager.first_resources()?.ok_or(Problem::Resources)?;
    let [driver, wallpapers, ..] = resources;
    let theme = theme()?;
    let mut server = Server {
        manager,
        windows: WindowManager::new(style(&theme), Vec::new()),
        programs: Programs::default(),
        controls: Vec::new(),
        screens: Screens::new(Channel(wallpapers.ok_or(Problem::Resources)?), theme)?,
        painter: VelloEngine::new(true),
        is_stale: true,
        next_image: Duration::ZERO,
        next_request: None,
    };
    server.connect(driver)?;
    server.draw()?;
    server.manager.announce()?;
    log!("Servizio grafico pronto");
    while server.turn()? {}
    Ok(())
}

impl Server {
    fn connect(&mut self, driver: Option<Handle>) -> Result<(), Problem> {
        if let Some(driver) = driver {
            self.screens.connect(Channel(driver), &mut self.windows)?;
            self.is_stale = true;
        }
        self.next_request = (!self.screens.has_driver()).then(|| nova_rt::now() + RETRY);
        Ok(())
    }

    /// Un giro del ciclo. Falso se il gestore ha chiuso il canale.
    fn turn(&mut self) -> Result<bool, Problem> {
        let handles: Vec<&Handle> = [&self.manager.channel().0]
            .into_iter()
            .chain(self.screens.handles())
            .chain(self.controls.iter().map(|control| &control.0))
            .chain(self.programs.handles())
            .collect();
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
            let [driver, ..]: Resources = resources;
            self.connect(driver)?;
        }
        // L'avviso di un cambiamento segue il canale del gestore, e chi lo attende lo consuma.
        if ready == Some(1) && self.screens.has_driver() {
            self.screens.refresh(&mut self.windows)?;
            self.is_stale = true;
        }
        self.screens.check();
        self.answer_controls();
        self.is_stale |= self.programs.read(&mut self.windows);
        if self.is_stale && nova_rt::now() >= self.next_image {
            self.draw()?;
        }
        self.programs.send_events(&mut self.windows);
        self.request_driver();
        Ok(true)
    }

    fn timeout(&self) -> Option<Duration> {
        let image = self.is_stale.then_some(self.next_image);
        let events = self.programs.is_blocked.then(|| nova_rt::now() + RETRY);
        [image, events, self.next_request]
            .into_iter()
            .flatten()
            .min()
            .map(|end| end.saturating_sub(nova_rt::now()))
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
        self.windows.shown(nova_rt::now());
        self.programs.clean(&self.windows);
        self.is_stale = false;
        self.next_image = started + self.screens.period();
        Ok(())
    }

    /// Se il driver si è interrotto ne chiede un altro, finché non arriva.
    fn request_driver(&mut self) {
        let now = nova_rt::now();
        if self.screens.has_driver() {
            self.next_request = None;
        } else if self.next_request.is_none_or(|next| now >= next) {
            self.manager.ask_resources();
            self.next_request = Some(now + RETRY);
        }
    }

    fn answer_controls(&mut self) {
        let mut index = 0;
        while let Some(control) = self.controls.get(index) {
            let mut data = [0; 1];
            let access = match control.receive(&mut data, NOW) {
                Err(CallError::TimedOut) => {
                    index += 1;
                    continue;
                }
                Ok(received) if received.protocol == control::PROTOCOL => {
                    Access::decode(received.kind, &data[..received.length])
                }
                _ => None,
            };
            let Some(access) = access else {
                // Chiuso, oppure non segue il protocollo. I canali che ha creato restano validi.
                self.controls.swap_remove(index);
                continue;
            };
            let shared = match access {
                Access::Windows => self.programs.add(&mut self.windows),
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
