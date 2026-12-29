use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{Button, Cursor, Phase, Point};
use nova_gestures::{Change, Frame, MAX_CHANGES, Outcome, Request};
use nova_input::{EventKind, MAX_POSITION, NOTCH};
use nova_interaction::{Engine, Operation};
use nova_window_manager::{Bounds, WindowManager};

use crate::keyboard::Keyboard;

/// Punti di cui scorre il contenuto per ogni scatto della rotellina.
const SCROLL: i64 = 48;

/// Dispositivo collegato. Chi lo collega sceglie il numero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceId(pub u16);

/// Ciò che un dispositivo tiene premuto. Se scompare o perde eventi va rilasciato.
#[derive(Debug)]
struct Device {
    id: DeviceId,
    keys: Vec<u16>,
    buttons: Vec<Button>,
    fingers: Vec<(u8, Point)>,
}

pub struct InputManager {
    engine: Engine,
    devices: Vec<Device>,
    keyboard: Keyboard,
    /// Dita cambiate dall'ultimo istante concluso.
    changes: Vec<Change>,
    /// Da consegnare a chi riconosce i gesti, vedere [`Self::take_requests`].
    requests: Vec<Request>,
    /// Il puntatore si vede solo dopo aver usato un mouse, e scompare quando si tocca lo schermo.
    is_pointer_shown: bool,
    has_pointed: bool,
    /// Di quanto il puntatore segue il mouse, in percentuale.
    pointer_speed: u16,
}

impl InputManager {
    pub fn new(engine: Engine) -> Self {
        Self {
            engine,
            devices: Vec::new(),
            keyboard: Keyboard::new(),
            changes: Vec::new(),
            requests: Vec::new(),
            is_pointer_shown: false,
            has_pointed: false,
            pointer_speed: 100,
        }
    }

    pub fn add(&mut self, device: DeviceId) {
        self.devices.push(Device {
            id: device,
            keys: Vec::new(),
            buttons: Vec::new(),
            fingers: Vec::new(),
        });
    }

    /// Considera rilasciato ciò che il dispositivo tiene premuto.
    pub fn forget(&mut self, device: DeviceId, windows: &mut WindowManager, time: Duration) {
        self.release(device, windows, time);
    }

    /// Il dispositivo non c'è più: ciò che teneva premuto si considera rilasciato.
    pub fn remove(&mut self, device: DeviceId, windows: &mut WindowManager, time: Duration) {
        self.release(device, windows, time);
        self.devices.retain(|known| known.id != device);
    }

    /// Forma del puntatore, se va mostrato.
    pub fn cursor(&self, windows: &WindowManager) -> Option<Cursor> {
        let cursor = windows.cursor();
        (self.is_pointer_shown && cursor != Cursor::Hidden).then_some(cursor)
    }

    /// Prossimo istante in cui serve [`Self::tick`], per ripetere un tasto tenuto premuto.
    pub fn next_tick(&self) -> Option<Duration> {
        self.keyboard.next_repeat()
    }

    /// Ripete il tasto tenuto premuto, se è ora. Prima vanno eseguiti tutti gli eventi già arrivati: dopo un ritardo tra
    /// questi può esserci il suo rilascio.
    pub fn tick(&mut self, now: Duration, windows: &mut WindowManager) {
        self.keyboard.set_layout(windows.keyboard().into());
        self.keyboard.repeat(windows, now);
    }

    /// Esegue un evento. Restituisce l'operazione richiesta, se riguarda la Desktop Shell e non le
    /// finestre.
    pub fn event(
        &mut self,
        device: DeviceId,
        event: nova_input::Event,
        windows: &mut WindowManager,
    ) -> Option<Operation> {
        let time = event.time;
        self.keyboard.set_layout(windows.keyboard().into());
        let operation = self.change(device, event.kind, windows, time);
        if event.is_last && !self.changes.is_empty() {
            windows.touch_frame(time);
            for changes in self.changes.chunks(MAX_CHANGES) {
                let changes = changes.to_vec();
                self.requests.push(Request::Frame(Frame { time, changes }));
            }
            self.changes.clear();
        }
        operation
    }

    /// Cambia le regole. Vale dal prossimo tasto o clic.
    pub fn set_engine(&mut self, engine: Engine) {
        self.engine = engine;
    }

    /// Di quanto il puntatore segue un mouse, in percentuale. Chi indica una posizione dello schermo non cambia.
    pub fn set_pointer_speed(&mut self, percent: u16) {
        self.pointer_speed = percent;
    }

    /// Vero se l'utente ha appena ristabilito il profilo Standard con la tastiera.
    pub fn take_restored(&mut self) -> bool {
        self.keyboard.take_restored()
    }

    /// Vero se l'utente ha appena acceso o spento il lettore dello schermo con la tastiera.
    pub fn take_reader_request(&mut self) -> bool {
        self.keyboard.take_reader_request()
    }

    /// Ciò che chi riconosce i gesti deve sapere, in ordine. A ogni richiesta corrisponde un esito, da
    /// passare a [`Self::gesture`]: se non arriva, il gesto resta della finestra.
    pub fn take_requests(&mut self) -> Vec<Request> {
        core::mem::take(&mut self.requests)
    }

    /// Esegue ciò che un gesto comporta. Il risultato è lo stesso di [`Self::event`].
    pub fn gesture(
        &mut self,
        outcome: Outcome,
        windows: &mut WindowManager,
        now: Duration,
    ) -> Option<Operation> {
        if outcome.is_claimed {
            windows.cancel_touch(now);
        }
        self.keyboard.perform(outcome.finished?, windows, now)
    }

    fn change(
        &mut self,
        device: DeviceId,
        kind: EventKind,
        windows: &mut WindowManager,
        time: Duration,
    ) -> Option<Operation> {
        let index = self.devices.iter().position(|known| known.id == device)?;
        let state = &mut self.devices[index];
        match kind {
            EventKind::Lost => self.release(device, windows, time),
            EventKind::Key { code, is_pressed } => {
                let is_known = state.keys.contains(&code);
                if is_known == is_pressed {
                    return None;
                }
                if is_pressed {
                    state.keys.push(code);
                    let operation = self.keyboard.press(&mut self.engine, windows, code, time);
                    return operation;
                }
                state.keys.retain(|key| *key != code);
                self.keyboard.release(windows, code, time);
            }
            EventKind::Button { button, is_pressed } => {
                let button = match button {
                    nova_input::Button::Left => Button::Primary,
                    nova_input::Button::Right => Button::Secondary,
                    nova_input::Button::Middle => Button::Middle,
                    nova_input::Button::Back => Button::Back,
                    nova_input::Button::Forward => Button::Forward,
                };
                state.buttons.retain(|pressed| *pressed != button);
                if is_pressed {
                    state.buttons.push(button);
                    self.keyboard.end_mode();
                }
                self.show_pointer(windows);
                windows.pointer_button(button, is_pressed, time);
            }
            EventKind::Moved { x, y } => {
                self.show_pointer(windows);
                let from = windows.pointer_position();
                let speed = i64::from(self.pointer_speed);
                let moved = |from: i32, by: i32| {
                    let by = i64::from(by) * i64::from(Point::UNIT) * speed / 100;
                    let to = (i64::from(from) + by).clamp(i32::MIN.into(), i32::MAX.into());
                    to as i32
                };
                let wanted = Point {
                    x: moved(from.x, x),
                    y: moved(from.y, y),
                };
                windows.pointer_moved(nearest(windows, wanted), time);
            }
            EventKind::Position { x, y } => {
                self.show_pointer(windows);
                if let Some(position) = on_screen(windows, x, y) {
                    windows.pointer_moved(position, time);
                }
            }
            EventKind::Scrolled { x, y } => {
                let sign = if self.engine.profile().natural_scroll {
                    -1
                } else {
                    1
                };
                let amount = |value: i32| {
                    let amount = i64::from(value) * sign * SCROLL * i64::from(Point::UNIT);
                    i32::try_from(amount / i64::from(NOTCH)).unwrap_or(0)
                };
                windows.scrolled(
                    Point {
                        x: amount(x),
                        y: amount(y),
                    },
                    time,
                );
            }
            EventKind::Touch {
                finger,
                phase,
                x,
                y,
            } => {
                let position = on_screen(windows, x, y)?;
                let phase = match phase {
                    nova_input::Phase::Down => Phase::Down,
                    nova_input::Phase::Moved => Phase::Moved,
                    nova_input::Phase::Up => Phase::Up,
                };
                state.fingers.retain(|(known, _)| *known != finger);
                if phase != Phase::Up {
                    state.fingers.push((finger, position));
                }
                if phase == Phase::Down {
                    self.is_pointer_shown = false;
                    self.keyboard.end_mode();
                }
                let contact = contact(device, finger);
                let is_first = phase == Phase::Down && !windows.is_touched();
                windows.touch(contact, phase, position);
                if is_first {
                    // Il gesto resta dell'applicazione su cui è iniziato.
                    let application = windows.touched_application().into();
                    self.requests.push(Request::Application(application));
                }
                self.changes.push(Change {
                    finger: contact,
                    phase,
                    position,
                });
            }
        }
        None
    }

    fn show_pointer(&mut self, windows: &mut WindowManager) {
        self.is_pointer_shown = true;
        if !core::mem::replace(&mut self.has_pointed, true)
            && let Some(screen) = windows.screens().first()
        {
            let area = screen.area;
            let middle = Point {
                x: (area.x + area.width / 2).saturating_mul(Point::UNIT),
                y: (area.y + area.height / 2).saturating_mul(Point::UNIT),
            };
            windows.pointer_moved(middle, Duration::ZERO);
        }
    }

    fn release(&mut self, device: DeviceId, windows: &mut WindowManager, time: Duration) {
        let Some(state) = self.devices.iter_mut().find(|known| known.id == device) else {
            return;
        };
        for code in state.keys.drain(..) {
            self.keyboard.release(windows, code, time);
        }
        if !state.buttons.is_empty() {
            state.buttons.clear();
            windows.cancel_pointer(time);
        }
        if !state.fingers.is_empty() {
            windows.cancel_touch(time);
            for (finger, position) in state.fingers.drain(..) {
                windows.touch(contact(device, finger), Phase::Cancelled, position);
            }
            windows.touch_frame(time);
            self.changes.clear();
            self.requests.push(Request::Reset);
        }
    }
}

/// Numero di un dito tra tutti i dispositivi.
fn contact(device: DeviceId, finger: u8) -> u16 {
    device.0.wrapping_mul(nova_input::MAX_FINGERS as u16) + u16::from(finger)
}

/// Posizione di una superficie intera, che corrisponde al primo schermo.
fn on_screen(windows: &WindowManager, x: u16, y: u16) -> Option<Point> {
    let area = windows.screens().first()?.area;
    let place = |start: i32, length: i32, value: u16| {
        let last = i64::from(length) * i64::from(Point::UNIT) - 1;
        let offset = last * i64::from(value) / i64::from(MAX_POSITION);
        i32::try_from(i64::from(start) * i64::from(Point::UNIT) + offset).unwrap_or(0)
    };
    Some(Point {
        x: place(area.x, area.width, x),
        y: place(area.y, area.height, y),
    })
}

/// Il punto più vicino a `wanted` che si trova su uno schermo.
fn nearest(windows: &WindowManager, wanted: Point) -> Point {
    let inside = |area: Bounds| Point {
        x: wanted
            .x
            .clamp(area.x * Point::UNIT, area.right() * Point::UNIT - 1),
        y: wanted
            .y
            .clamp(area.y * Point::UNIT, area.bottom() * Point::UNIT - 1),
    };
    let distance = |point: &Point| {
        let square = |from: i32, to: i32| (i64::from(from) - i64::from(to)).pow(2);
        square(point.x, wanted.x) + square(point.y, wanted.y)
    };
    let points = windows.screens().iter().map(|screen| inside(screen.area));
    points.min_by_key(distance).unwrap_or(wanted)
}
