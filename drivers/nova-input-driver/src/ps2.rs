//! Tastiera e mouse PS/2, compresi quelli interni dei portatili.
//!
//! Il controller avvisa con interrupt di un tipo che NOVA OS non usa: il driver lo interroga. Tiene in attesa il
//! dispositivo finché il byte precedente non viene letto, quindi un ritardo non perde nulla.

use core::time::Duration;

use nova_driver::Error;
use nova_input::{Description, EventKind};
use nova_input_server::Server;
use nova_ps2::{Controller, Failure, Keyboard, Mouse, Port, Ports, Source};
use nova_rt::CallError;
use nova_rt::device::{Control, DevicePort};

/// Attesa tra due controlli mentre arrivano dati. Un byte impiega circa un millisecondo.
const ACTIVE: Duration = Duration::from_millis(1);
/// Attesa quando nessuno usa tastiera e mouse: non si nota, e il processore può riposare.
const IDLE: Duration = Duration::from_millis(8);
/// Senza dati per questo tempo il controller è inattivo.
const REST: Duration = Duration::from_millis(100);
/// Byte letti prima di tornare ai client, al massimo.
const MAX_BYTES: usize = 32;

struct ControlPorts(Control);

impl Ports for ControlPorts {
    type Error = CallError;

    fn read(&mut self, port: Port) -> Result<u8, CallError> {
        self.0.read_port(number(port))
    }

    fn write(&mut self, port: Port, value: u8) -> Result<(), CallError> {
        self.0.write_port(number(port), value)
    }

    fn pause(&mut self) -> Result<(), CallError> {
        nova_rt::sleep(Duration::from_millis(1))
    }
}

fn number(port: Port) -> DevicePort {
    match port {
        Port::Data => DevicePort::Data,
        Port::Command => DevicePort::Command,
    }
}

pub(crate) struct Ps2 {
    controller: Controller<ControlPorts>,
    keyboard: Keyboard,
    mouse: Option<Mouse>,
    /// Istante del prossimo controllo e dell'ultimo byte.
    next: Duration,
    last: Duration,
}

impl Ps2 {
    pub(crate) fn start(control: Control) -> Result<Self, Error> {
        let started = Controller::start(ControlPorts(control));
        let (controller, model) = started.map_err(|failure| match failure {
            Failure::Ports(error) => Error::Call(error),
            Failure::Silent => Error::Unusable("controller PS/2 senza risposta"),
        })?;
        let found = match model {
            Some(_) => "Tastiera PS/2 e mouse o touchpad",
            None => "Tastiera PS/2, senza mouse",
        };
        nova_rt::log(found)?;
        Ok(Self {
            controller,
            keyboard: Keyboard::default(),
            mouse: model.map(Mouse::new),
            next: Duration::ZERO,
            last: Duration::ZERO,
        })
    }

    pub(crate) fn description(&self) -> Description {
        Description {
            has_keys: true,
            has_motion: self.mouse.is_some(),
            has_buttons: self.mouse.is_some(),
            has_wheel: self.mouse.as_ref().is_some_and(Mouse::has_wheel),
            ..Description::default()
        }
    }

    pub(crate) fn reset(&mut self) {
        self.keyboard.reset();
        if let Some(mouse) = &mut self.mouse {
            mouse.reset();
        }
    }

    pub(crate) fn deadline(&self) -> Duration {
        self.next
    }

    pub(crate) fn update(&mut self, server: &mut Server) -> Result<(), Error> {
        let time = nova_rt::now();
        if time < self.next {
            return Ok(());
        }
        for _ in 0..MAX_BYTES {
            let Some(data) = self.controller.read()? else {
                break;
            };
            self.last = time;
            match (data.source, data.value, &mut self.mouse) {
                (Source::Keyboard, Some(value), _) => match self.keyboard.add(value) {
                    Some(EventKind::Lost) => server.lose(time)?,
                    Some(event) => server.push(time, &[event])?,
                    None => {}
                },
                (Source::Keyboard, None, _) => {
                    self.keyboard.lose();
                    server.lose(time)?;
                }
                (Source::Mouse, Some(value), Some(mouse)) => {
                    let events = mouse.add(value, time);
                    if !events.is_empty() {
                        server.push(time, events)?;
                    }
                }
                (Source::Mouse, None, Some(mouse)) => mouse.lose(),
                (Source::Mouse, _, None) => {}
            }
        }
        let is_active = time.saturating_sub(self.last) < REST;
        self.next = time + if is_active { ACTIVE } else { IDLE };
        Ok(())
    }
}
