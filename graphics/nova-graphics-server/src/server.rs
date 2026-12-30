//! Ciclo del servizio: attende richieste, tasti, clic, driver e gestore, e mostra al massimo un'immagine per ogni
//! aggiornamento dello schermo.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use nova_compositor::style;
use nova_display_protocol::control::{self, Access, Shown, Timing, reply};
use nova_preferences::{Appearance, Gestures, Preferences, TimeZone};
use nova_renderer::VelloEngine;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle, Message, wait};
use nova_service::{Manager, Resources};
use nova_theme::{MinuteOfDay, ThemeError};
use nova_window_manager::{ClientId, Style, WindowManager};

use crate::host::Host;
use crate::inputs::Inputs;
use crate::programs::Programs;
use crate::reader::Reader;
use crate::screens::Screens;

/// Canali di chi avvia i programmi: il sistema e la sessione di ogni utente.
const MAX_CONTROLS: usize = 8;
/// Attesa tra due richieste di un nuovo driver, e tra due invii a chi non legge.
const RETRY: Duration = Duration::from_millis(100);
/// Attesa massima tra due richieste di un driver di input.
const MAX_RETRY: Duration = Duration::from_secs(2);
/// Secondi di un giorno.
const DAY: u64 = 24 * 3600;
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

/// L'ora di un luogo.
struct Clock {
    time: MinuteOfDay,
    /// Differenza da UTC.
    quarters: i8,
    next_minute: Duration,
    /// Il cambio dell'ora legale avviene sempre in un quarto d'ora esatto.
    next_quarter: Duration,
}

impl Clock {
    /// Senza data è mezzogiorno.
    fn read(zone: TimeZone) -> Self {
        let date = nova_rt::date().map(|date| date.as_secs());
        let quarters = date.map_or(0, |date| nova_time_zone::utc_quarters(zone, date));
        let seconds = date.map_or(12 * 3600, |date| {
            let shift = i64::from(quarters) * i64::from(nova_time_zone::QUARTER);
            (date % DAY + DAY).wrapping_add_signed(shift) % DAY
        });
        let (hour, minute) = ((seconds / 3600) as u8, (seconds / 60 % 60) as u8);
        let missing = |step: u64| Duration::from_secs(step - seconds % step);
        Self {
            time: MinuteOfDay::new(hour, minute).unwrap_or_else(|| unreachable!()),
            quarters,
            next_minute: missing(60),
            next_quarter: missing(15 * 60),
        }
    }
}

/// Canale di chi avvia i programmi.
struct Control {
    channel: Channel,
    /// Appartiene a chi avvia il sistema, l'unico che stabilisce l'aspetto.
    is_system: bool,
}

/// Applicazione in uso, che il kernel può favorire secondo il profilo di sistema.
#[derive(Default)]
struct Focus {
    /// Il computer a cui indicarla. Assente a schermo bloccato, o se chi avvia il sistema non l'ha consegnato.
    machine: Option<Handle>,
    /// L'ultima indicata.
    client: Option<ClientId>,
    is_announced: bool,
}

impl Focus {
    fn update(&mut self, focused: Option<(ClientId, &Handle)>) {
        let Some(machine) = &self.machine else {
            return;
        };
        let client = focused.map(|(client, _)| client);
        if client == self.client {
            return;
        }
        self.client = client;
        let process = focused.map(|(_, process)| process);
        match nova_rt::set_focus(machine, process) {
            // tools/nova-dev cerca questa riga. Una volta sola: dopo direbbe soltanto che cosa fa l'utente.
            Ok(true) if !self.is_announced => {
                self.is_announced = true;
                log!("Applicazione in uso indicata al kernel");
            }
            Ok(_) => {}
            Err(error) => {
                log!("Applicazione in uso non indicata: {error:?}");
            }
        }
    }

    fn set_machine(&mut self, machine: Option<Handle>) {
        // Finché le finestre non si vedono nessuna è in uso. Il kernel può ricordare quella indicata da questo servizio
        // prima di un'interruzione.
        self.update(None);
        self.client = None;
        if let Some(Err(error)) = machine
            .as_ref()
            .map(|machine| nova_rt::set_focus(machine, None))
        {
            log!("Applicazione in uso non indicata: {error:?}");
        }
        self.machine = machine;
    }
}

struct Server {
    manager: Manager,
    windows: WindowManager,
    programs: Programs,
    controls: Vec<Control>,
    /// Scelte dell'utente, o quelle iniziali finché non arrivano.
    preferences: Preferences,
    /// L'utente ha scelto un ingrandimento che gli schermi non hanno ancora.
    is_zoom_new: bool,
    /// Le preferenze sono arrivate, e non sono più quelle iniziali.
    is_styled: bool,
    /// Quando controllare se l'aspetto automatico cambia.
    next_style: Option<Duration>,
    screens: Screens,
    inputs: Inputs,
    reader: Reader,
    host: Host,
    /// Lettore acceso o spento con la tastiera, finché non cambia la preferenza.
    reader_choice: Option<bool>,
    /// Da segnalare quando l'utente blocca lo schermo. Assente se non può farlo.
    lock_news: Option<Event>,
    focus: Focus,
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
    let [driver, inputs, host, wallpapers] = resources;
    let preferences = Preferences::default();
    // I programmi che c'erano già conservano il loro aspetto finché non arriva quello dell'utente.
    let (theme, _) = preferences
        .at(Clock::read(preferences.time_zone).time, false)
        .map_err(Problem::Theme)?;
    let mut server = Server {
        manager,
        windows: WindowManager::new(style(&theme), Vec::new()),
        programs: Programs::default(),
        controls: Vec::new(),
        preferences,
        is_zoom_new: false,
        is_styled: false,
        next_style: None,
        screens: Screens::new(wallpapers.map(Channel), theme)?,
        inputs: Inputs::new()?,
        reader: Reader::default(),
        host: Host::default(),
        reader_choice: None,
        lock_news: None,
        focus: Focus::default(),
        painter: VelloEngine::new(true),
        is_stale: true,
        next_image: Duration::ZERO,
        next_request: None,
        request_delay: RETRY,
        notice_end: None,
        timing: Timing::default(),
    };
    // Dopo un'interruzione non si sa se lo schermo era bloccato: lo dice chi avvia il sistema.
    server.windows.lock();
    server.connect(driver, inputs, host)?;
    server.draw()?;
    server.manager.announce()?;
    log!("Servizio grafico pronto");
    while server.turn()? {}
    Ok(())
}

impl Server {
    /// Usa i driver appena consegnati, tranne quelli già in uso.
    fn connect(
        &mut self,
        driver: Option<Handle>,
        inputs: Option<Handle>,
        host: Option<Handle>,
    ) -> Result<(), Problem> {
        if let Some(driver) = driver
            && !self.screens.has_driver()
        {
            self.screens.connect(Channel(driver), &mut self.windows)?;
            self.programs.screens_changed();
            self.adapt();
            self.is_stale = true;
        }
        self.inputs.connect(inputs);
        self.host.connect(host);
        Ok(())
    }

    /// Un giro del ciclo. Falso se il gestore ha chiuso il canale.
    fn turn(&mut self) -> Result<bool, Problem> {
        let handles: Vec<&Handle> = [&self.manager.channel().0]
            .into_iter()
            .chain(self.screens.handles())
            .chain(self.inputs.handles())
            .chain(self.controls.iter().map(|control| &control.channel.0))
            .chain(self.programs.handles())
            .chain(self.inputs.gesture_handle())
            .chain(self.reader.handle())
            .chain(self.host.handle())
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
                self.controls.push(Control {
                    channel: new.channel,
                    is_system: true,
                });
            }
        }
        if let Some(resources) = self.manager.take_resources() {
            let [driver, inputs, host, _]: Resources = resources;
            self.connect(driver, inputs, host)?;
        }
        self.inputs.connect_gestures(&mut self.manager)?;
        self.reader.connect(&mut self.manager)?;
        self.reader.read();
        // Prima di tutto il resto: il puntatore deve seguire la mano.
        let input = ready.and_then(|ready| ready.checked_sub(first_input));
        if self.inputs.read(input, &mut self.windows) {
            self.is_stale = true;
            self.point()?;
        }
        if self.inputs.take_reader_request() {
            let is_on = self.reader_choice.unwrap_or(self.preferences.reads_aloud);
            self.reader_choice = Some(!is_on);
            self.style(self.preferences);
        }
        // L'avviso di un cambiamento segue il canale del gestore, e chi lo attende lo consuma.
        if ready == Some(1) && self.screens.has_driver() {
            self.refresh()?;
        }
        self.screens.check();
        self.answer_controls();
        if self
            .next_style
            .is_some_and(|next_style| nova_rt::now() >= next_style)
        {
            self.style(self.preferences);
        }
        if core::mem::take(&mut self.is_zoom_new) {
            self.refresh()?;
        }
        self.is_stale |= self.programs.read(&mut self.windows, &mut self.host);
        self.host.update(&mut self.windows);
        if let Some(text) = self.windows.take_description() {
            self.reader.say(text);
        }
        let now = nova_rt::now();
        self.windows.lock_if_unused(now);
        self.windows.sleep_if_unused(now);
        self.is_stale |= self.windows.show_edges(now);
        self.is_stale |= self.screens.set_asleep(self.windows.is_asleep());
        self.report_lock();
        self.focus
            .update(self.programs.focused_process(&self.windows));
        self.programs
            .describe_screens(&mut self.windows, &mut self.screens);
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

    /// Applica delle preferenze a schermi, finestre e programmi. Falso, senza cambiare nulla, se non si può.
    fn style(&mut self, preferences: Preferences) -> bool {
        let clock = Clock::read(preferences.time_zone);
        // La misura serve solo se decide il sistema.
        let automatic = preferences.measures_transparency()
            && self.screens.has_driver()
            && self.screens.transparency_cost().is_affordable();
        let Ok((theme, mut appearance)) = preferences.at(clock.time, automatic) else {
            return false;
        };
        appearance.utc_quarters = clock.quarters;
        if preferences.reads_aloud != self.preferences.reads_aloud {
            self.reader_choice = None;
        }
        appearance.is_read_aloud = self.reader_choice.unwrap_or(appearance.is_read_aloud);
        self.preferences = preferences;
        self.is_styled = true;
        let wait = if preferences.appearance == Appearance::Automatic {
            clock.next_minute
        } else {
            clock.next_quarter
        };
        self.next_style = Some(nova_rt::now() + wait);
        self.is_zoom_new |= self.screens.set_zoom(preferences.zoom);
        self.screens.set_theme(theme);
        let style = Style {
            has_buttons_on_right: preferences.has_buttons_on_right,
            ..style(&theme)
        };
        self.windows.set_style(style, appearance);
        self.reader.turn(appearance.is_read_aloud);
        let delay = |minutes: Option<u8>| Some(Duration::from_secs(60 * u64::from(minutes?)));
        self.windows.set_lock_delay(delay(preferences.lock_after));
        self.windows.set_sleep_delay(delay(preferences.sleep_after));
        self.is_stale = true;
        true
    }

    /// Gli schermi, o il loro ingrandimento, sono cambiati.
    fn refresh(&mut self) -> Result<(), Problem> {
        self.screens.refresh(&mut self.windows)?;
        self.programs.screens_changed();
        self.adapt();
        self.is_stale = true;
        Ok(())
    }

    /// Con altri schermi la trasparenza può non essere più conveniente, o diventarlo.
    fn adapt(&mut self) {
        if self.is_styled && self.preferences.measures_transparency() {
            self.style(self.preferences);
        }
    }

    /// Fa vedere all'utente chi ha appena letto lo schermo.
    fn warn(&mut self) -> Result<(), Problem> {
        let now = nova_rt::now();
        let ends = [
            self.windows.next_reader_end(now),
            self.windows.next_clipboard_end(now),
        ];
        self.notice_end = ends.into_iter().flatten().min();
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

    /// Comunica a chi avvia il sistema che l'utente ha bloccato lo schermo. L'evento resta segnalato anche se questo
    /// servizio si interrompe subito dopo.
    fn report_lock(&mut self) {
        if !self.windows.take_lock_request() {
            return;
        }
        self.reader.stop();
        self.is_stale = true;
        if let Some(news) = &self.lock_news
            && news.signal().is_err()
        {
            log!("Blocco dello schermo non comunicato");
        }
    }

    /// Mostra le finestre o le nasconde, per chi avvia il sistema.
    fn set_locked(&mut self, is_locked: bool, news: Option<Handle>, machine: Option<Handle>) {
        // Ciò che si stava leggendo non si vede più.
        self.reader.stop();
        self.focus.set_machine(machine.filter(|_| !is_locked));
        if is_locked {
            self.windows.lock();
        } else {
            self.lock_news = news.map(Event);
            self.windows.set_can_lock(self.lock_news.is_some());
            self.windows.unlock();
            self.inputs.unlocked(&mut self.windows);
            self.windows.used(nova_rt::now());
        }
        self.is_stale = true;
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
            self.next_style,
            self.notice_end,
            self.windows.next_lock(),
            self.windows.next_sleep(),
            self.windows.next_edges(),
            self.inputs.next_turn(),
            self.reader.next_attempt(),
            self.host.deadline(),
        ]
        .into_iter()
        .flatten()
        .min()
        .map(|end| end.saturating_sub(nova_rt::now()))
    }

    fn point(&mut self) -> Result<(), Problem> {
        let cursor = self.inputs.cursor(&self.windows);
        // Senza un'immagine la scheda non può mostrarlo.
        let cursor = cursor.filter(|_| !self.windows.is_asleep());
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
        let placed = nova_rt::now().saturating_sub(started);
        let drawn = self.screens.draw(
            started,
            &self.windows,
            &changed,
            &mut self.painter,
            self.programs.contents(),
        )?;
        let ended = nova_rt::now();
        self.timing.add(Shown {
            duration: ended.saturating_sub(started),
            preparation: placed + drawn.preparation,
            delivery: drawn.delivery,
            pixels: drawn.pixels,
        });
        self.windows.shown(ended);
        if self.windows.next_capture().is_some() {
            self.programs
                .deliver_capture(&mut self.windows, &mut self.screens);
        }
        self.programs.clean(&self.windows);
        // Chi attende un'altra immagine la riceve al prossimo aggiornamento.
        self.is_stale = drawn.is_animating || self.windows.next_capture().is_some();
        self.next_image = started + self.screens.period();
        Ok(())
    }

    /// Se manca un driver ne chiede un altro, finché non arriva. Senza schermo non si vede nulla, quindi si
    /// riprova spesso; un dispositivo di input può non tornare più.
    fn request_driver(&mut self) {
        let now = nova_rt::now();
        let delay = if !self.screens.has_driver() {
            RETRY
        } else if self.inputs.is_incomplete() || self.host.is_incomplete() {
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
            let is_system = control.is_system;
            let mut data = [0; control::MAX_STYLE];
            let mut process = None;
            let access = match control.channel.receive(&mut data, NOW) {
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
                    if control.channel.send(&mut message, NOW).is_err() {
                        self.controls.swap_remove(index);
                    }
                    continue;
                }
                Ok(received)
                    if received.protocol == control::PROTOCOL
                        && matches!(received.kind, control::STYLE | control::GESTURES)
                        && is_system =>
                {
                    let text = str::from_utf8(&data[..received.length]).unwrap_or_default();
                    let is_applied = if received.kind == control::STYLE {
                        Preferences::parse(text).is_ok_and(|preferences| {
                            if self.is_styled && preferences == self.preferences {
                                // Chi mostra l'ora deve leggere di nuovo la data.
                                self.windows.repeat_style();
                            }
                            self.style(preferences)
                        })
                    } else {
                        Gestures::parse(text).is_ok_and(|gestures| {
                            self.inputs.configure(gestures, &mut self.windows)
                        })
                    };
                    let mut message = Message {
                        protocol: control::PROTOCOL,
                        kind: if is_applied {
                            reply::STYLED
                        } else {
                            reply::UNCHANGED
                        },
                        ..Message::default()
                    };
                    let is_sent = self
                        .controls
                        .get(index)
                        .is_some_and(|control| control.channel.send(&mut message, NOW).is_ok());
                    if !is_sent {
                        self.controls.swap_remove(index);
                    }
                    continue;
                }
                Ok(received)
                    if received.protocol == control::PROTOCOL
                        && matches!(received.kind, control::OPEN | control::LOCK)
                        && received.length == 0
                        && is_system =>
                {
                    let mut handles = received.handles;
                    let [news, machine] =
                        [control::LOCK_NEWS, control::MACHINE].map(|index| handles[index].take());
                    self.set_locked(received.kind == control::LOCK, news, machine);
                    let mut message = Message {
                        protocol: control::PROTOCOL,
                        kind: reply::STYLED,
                        ..Message::default()
                    };
                    let is_sent = self
                        .controls
                        .get(index)
                        .is_some_and(|control| control.channel.send(&mut message, NOW).is_ok());
                    if !is_sent {
                        self.controls.swap_remove(index);
                    }
                    continue;
                }
                Ok(received)
                    if (received.protocol, received.kind)
                        == (control::PROTOCOL, control::FREE_MEMORY)
                        && matches!(data[..received.length], [0 | 1]) =>
                {
                    self.windows.free_memory(data[0] == 1);
                    continue;
                }
                Ok(received) if received.protocol == control::PROTOCOL => {
                    [process, ..] = received.handles;
                    Access::decode(received.kind, &data[..received.length])
                }
                _ => None,
            };
            let Some(access) = access else {
                // Chiuso, oppure non segue il protocollo. I canali che ha creato restano validi, ma gli
                // appunti e lo spazio della scrivania possono essere di un utente che è uscito.
                self.controls.swap_remove(index);
                self.windows.end_session();
                continue;
            };
            let shared = match access {
                // La schermata di accesso la mostra solo chi avvia il sistema.
                Access::Windows(program) if program.rights.is_guard && !is_system => None,
                Access::Windows(program) => self.programs.add(&mut self.windows, program, process),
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
                .is_some_and(|control| control.channel.send(&mut message, NOW).is_ok());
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
        self.controls.push(Control {
            channel,
            is_system: false,
        });
        Some(far)
    }
}
