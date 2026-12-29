//! Tastiere, mouse e schermi tattili collegati.

use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{Cursor, Pointing};
use nova_gestures::Request;
use nova_input_client::{Input, InputError};
use nova_input_manager::{DeviceId, InputManager, title_clicks};
use nova_interaction::Operation;
use nova_preferences::Gestures as Choices;
use nova_rt::CallError;
use nova_rt::ipc::{Event, Handle};
use nova_service::{Manager, read_group};
use nova_window_manager::WindowManager;

use crate::gestures::Gestures;
use crate::server::Problem;

/// Dispositivi usati insieme. Ognuno occupa due posti in un'attesa.
const MAX_INPUTS: usize = 10;
/// Letture di seguito da un dispositivo, prima di mostrare ciò che è cambiato.
const BATCH: usize = 16;

/// Il profilo iniziale, senza le modifiche.
const STANDARD: &str = "profilo = standard";

struct Device {
    id: DeviceId,
    input: Input,
    /// Segnalato quando ci sono eventi da leggere.
    news: Event,
    /// Ha altri eventi da leggere subito.
    has_more: bool,
}

pub(crate) struct Inputs {
    manager: InputManager,
    gestures: Gestures,
    /// Quelle dell'utente, o quelle iniziali finché non arrivano.
    choices: Choices,
    devices: Vec<Device>,
    /// Quanti ne esistono, compresi quelli il cui driver non è pronto.
    expected: usize,
    /// Quanti ne ha comunicati l'ultimo messaggio. Zero se da allora se n'è perso uno.
    announced: usize,
    next_id: u16,
}

impl Inputs {
    pub(crate) fn new() -> Result<Self, Problem> {
        let choices = Choices::default();
        let engine = choices.engine().map_err(|_| Problem::Interaction)?;
        Ok(Self {
            manager: InputManager::new(engine),
            gestures: Gestures::new(),
            choices,
            devices: Vec::new(),
            expected: 0,
            announced: 0,
            next_id: 0,
        })
    }

    /// Prende i dispositivi appena consegnati. Quelli già in uso rifiutano un secondo collegamento.
    pub(crate) fn connect(&mut self, group: Option<Handle>) {
        let Some(group) = group else {
            return;
        };
        let expected = read_group(group, |channel| {
            if self.devices.len() == MAX_INPUTS {
                return;
            }
            let input = Input::new(channel);
            match input.open() {
                Ok(news) => {
                    let id = DeviceId(self.next_id);
                    self.next_id = self.next_id.wrapping_add(1);
                    self.manager.add(id);
                    self.devices.push(Device {
                        id,
                        input,
                        news,
                        has_more: false,
                    });
                }
                Err(InputError::Busy) => {}
                Err(error) => {
                    log!("Dispositivo di input non disponibile: {error:?}");
                }
            }
        });
        let expected = usize::from(expected).min(MAX_INPUTS);
        self.expected = expected;
        if self.devices.len() >= expected && self.devices.len() != self.announced {
            self.announced = self.devices.len();
            log!("Dispositivi di input pronti: {}", self.devices.len());
        }
    }

    /// Manca il driver di qualche dispositivo.
    pub(crate) fn is_incomplete(&self) -> bool {
        self.devices.len() < self.expected
    }

    /// Applica le scelte dell'utente. Falso, senza cambiare nulla, se non si può.
    pub(crate) fn configure(&mut self, choices: Choices, windows: &mut WindowManager) -> bool {
        let Ok(engine) = choices.engine() else {
            return false;
        };
        windows.set_pointing(Pointing {
            double_click: Duration::from_millis(engine.thresholds().double_click.into()),
            movement_percent: choices.assistance().movement_percent,
        });
        windows.set_title_clicks(title_clicks(|click| choices.title_operation(click)));
        windows.set_keyboard(choices.keyboard());
        self.manager.set_pointer_speed(choices.pointer_speed());
        self.manager.set_engine(engine);
        self.gestures.send(&[Request::Configure(choices.clone())]);
        self.choices = choices;
        true
    }

    /// Chi ha cambiato disposizione per scrivere la password ritrova la propria.
    pub(crate) fn unlocked(&self, windows: &mut WindowManager) {
        windows.set_keyboard(self.choices.keyboard());
    }

    /// Cerca il servizio dei gesti, se manca.
    pub(crate) fn connect_gestures(&mut self, manager: &mut Manager) -> Result<(), CallError> {
        self.gestures.connect(manager, &self.choices)
    }

    /// Da attendere insieme a [`Self::handles`]. Non serve indicare a [`Self::read`] che è pronto.
    pub(crate) fn gesture_handle(&self) -> Option<&Handle> {
        self.gestures.handle()
    }

    /// Oggetti da attendere, vedere [`Self::read`].
    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        self.devices
            .iter()
            .flat_map(|device| [&device.news.0, &device.input.channel().0])
    }

    /// Esegue gli eventi arrivati. `ready` è l'oggetto pronto tra quelli di [`Self::handles`]. Falso se nulla
    /// può essere cambiato.
    pub(crate) fn read(&mut self, ready: Option<usize>, windows: &mut WindowManager) -> bool {
        let now = nova_rt::now();
        let mut has_news = false;
        for outcome in self.gestures.read() {
            has_news = true;
            report(self.manager.gesture(outcome, windows, now));
        }
        // Dopo un ritardo il rilascio del tasto può essere già arrivato, ma l'attesa indica un solo oggetto pronto.
        // Prima di ripeterlo si legge da tutti, o ne uscirebbe una lettera che nessuno ha scritto.
        let is_due = self.manager.next_tick().is_some_and(|tick| tick <= now);
        // Dall'ultimo: togliere un dispositivo sposta quelli che lo seguono.
        for index in (0..self.devices.len()).rev() {
            // L'attesa ha consumato l'avviso, quindi si legge tutto.
            let is_ready = ready.is_some_and(|ready| ready / 2 == index);
            if is_due || is_ready || self.devices[index].has_more {
                has_news = true;
                self.read_device(index, windows);
            }
        }
        if is_due && !self.devices.iter().any(|device| device.has_more) {
            self.manager.tick(now, windows);
        }
        // Vale fino alla fine della sessione o a una nuova scelta: ciò che è salvato non cambia.
        if self.manager.take_restored()
            && let Ok(standard) = self.choices.changed(STANDARD)
        {
            self.configure(standard, windows);
        }
        self.gestures.send(&self.manager.take_requests());
        has_news
    }

    /// Vero se una scorciatoia ha appena acceso o spento il lettore dello schermo.
    pub(crate) fn take_reader_request(&mut self) -> bool {
        self.manager.take_reader_request()
    }

    fn read_device(&mut self, index: usize, windows: &mut WindowManager) {
        let device = &mut self.devices[index];
        for _ in 0..BATCH {
            let Ok(events) = device.input.read() else {
                log!("Dispositivo di input perso");
                self.announced = 0;
                let Device { id, .. } = self.devices.remove(index);
                self.manager.remove(id, windows, nova_rt::now());
                return;
            };
            device.has_more = events.is_full();
            // Uno schermo spento si riaccende e basta: chi tocca o preme non vede ancora che cosa.
            let is_waking = windows.is_asleep();
            for event in events {
                let now = nova_rt::now();
                windows.used(now);
                if is_waking {
                    self.manager.forget(device.id, windows, now);
                    continue;
                }
                report(self.manager.event(device.id, event, windows));
            }
            if !device.has_more {
                return;
            }
        }
    }

    /// Quando chiamare di nuovo [`Self::read`], anche senza eventi.
    pub(crate) fn next_turn(&self) -> Option<Duration> {
        if self.devices.iter().any(|device| device.has_more) {
            return Some(Duration::ZERO);
        }
        let attempt = self.gestures.next_attempt();
        self.manager.next_tick().into_iter().chain(attempt).min()
    }

    /// Forma del puntatore, se va mostrato.
    pub(crate) fn cursor(&self, windows: &WindowManager) -> Option<Cursor> {
        self.manager.cursor(windows)
    }
}

fn report(operation: Option<Operation>) {
    if let Some(operation) = operation {
        log!("Operazione non ancora disponibile: {}", operation.label());
    }
}
