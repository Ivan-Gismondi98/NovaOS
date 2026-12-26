//! Riconoscimento di un dispositivo appena collegato, un passo alla volta.
//!
//! Ogni passo comincia qualcosa e il successivo aspetta che finisca. Nel frattempo il driver serve gli altri
//! dispositivi. Dopo un errore si ricomincia da capo.

use core::time::Duration;

use nova_driver::Error;
use nova_usb::{Configuration, Device as Identity, HUB_CLASS, Request, control_size, descriptor};
use nova_xhci::{Command, Outcome, PAGE, Port};

use crate::host::{Host, Progress, log};

/// Il contatto di un connettore si stabilizza in questo tempo, indicato dalla specifica USB.
const SETTLE: Duration = Duration::from_millis(100);
/// Pause che la specifica concede al dispositivo dopo il ripristino e dopo aver ricevuto un indirizzo.
const RECOVERY: Duration = Duration::from_millis(10);
const RESET_TIMEOUT: Duration = Duration::from_secs(1);
/// Se il controller non esegue un comando va ripristinato.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Settle,
    Reset,
    Recover,
    Enable,
    Address,
    WaitForAddress,
    /// Legge l'inizio della descrizione, che indica la dimensione dei pacchetti di controllo.
    Start,
    Evaluate,
    Identify,
    /// Legge la lunghezza della configurazione, poi tutta.
    Measure,
    Configuration,
    Configure,
    Activate,
    /// Legge la descrizione dei rapporti dell'interfaccia in questa posizione.
    Describe(usize),
    Remove,
}

/// Che cosa aspetta un passo.
#[derive(Clone, Copy)]
enum Wait {
    Time,
    Reset,
    Command(u64),
    /// Indirizzi dei dati e della conferma.
    Request([u64; 2]),
    /// È finito.
    Over(Result<(), &'static str>),
}

/// Collegamento o rimozione di un dispositivo.
pub(crate) struct Job {
    port: u8,
    /// Numero del dispositivo, zero finché il controller non l'ha assegnato.
    slot: u8,
    step: Step,
    wait: Wait,
    deadline: Duration,
    /// Byte chiesti e ricevuti con l'ultima richiesta.
    expected: u16,
    received: u16,
}

impl Job {
    fn new(port: u8, slot: u8, step: Step, wait: Wait) -> Self {
        Self {
            port,
            slot,
            step,
            wait,
            deadline: nova_rt::now(),
            expected: 0,
            received: 0,
        }
    }

    pub(crate) fn attach(port: u8) -> Self {
        let mut job = Self::new(port, 0, Step::Settle, Wait::Time);
        job.deadline += SETTLE;
        job
    }

    pub(crate) fn remove(port: u8, slot: u8) -> Self {
        // Il comando parte con il primo `advance`.
        Self::new(port, slot, Step::Remove, Wait::Time)
    }

    pub(crate) fn port(&self) -> u8 {
        self.port
    }

    pub(crate) fn slot(&self) -> u8 {
        self.slot
    }

    pub(crate) fn is_removal(&self) -> bool {
        self.step == Step::Remove
    }

    /// Quando chiamare di nuovo [`Self::advance`], se non arriva altro.
    pub(crate) fn deadline(&self) -> Duration {
        self.deadline
    }

    pub(crate) fn port_changed(&mut self, port: &Port) {
        if self.is_removal() {
            return;
        }
        if port.has_changed && self.step == Step::Settle {
            // Il contatto non è ancora stabile.
            self.pause(Step::Settle, SETTLE);
        } else if port.has_changed {
            self.wait = Wait::Over(Err("collegamento instabile"));
        } else if port.is_reset && matches!(self.wait, Wait::Reset) {
            self.wait = Wait::Over(Ok(()));
        }
    }

    pub(crate) fn command_done(&mut self, work: u64, slot: u8, outcome: Outcome) {
        if !matches!(self.wait, Wait::Command(expected) if expected == work) {
            return;
        }
        self.wait = Wait::Over(match outcome {
            Outcome::Done => Ok(()),
            Outcome::Stalled | Outcome::Failed(_) => {
                Err("il controller non accetta il dispositivo")
            }
        });
        if self.step == Step::Enable && outcome == Outcome::Done {
            self.slot = slot;
        }
    }

    pub(crate) fn request_done(&mut self, work: u64, outcome: Outcome, left: u32) {
        let Wait::Request([data, status]) = self.wait else {
            return;
        };
        if outcome != Outcome::Done {
            self.wait = Wait::Over(Err("il dispositivo rifiuta una richiesta"));
        } else if work == data {
            let left = u16::try_from(left).unwrap_or(u16::MAX);
            self.received = self.expected.saturating_sub(left);
        } else if work == status {
            self.wait = Wait::Over(Ok(()));
        }
    }

    /// Prosegue finché non c'è qualcosa da aspettare. Un errore riguarda il controller, non il dispositivo.
    pub(crate) fn advance(&mut self, host: &mut Host) -> Result<Progress, Error> {
        loop {
            let is_late = nova_rt::now() >= self.deadline;
            match self.wait {
                Wait::Over(Ok(())) => {}
                Wait::Over(Err(reason)) => return Ok(Progress::Failed(reason)),
                Wait::Time if is_late => {}
                Wait::Command(_) if is_late => return Err(Error::TimedOut),
                _ if is_late => return Ok(Progress::Failed("il dispositivo non risponde")),
                _ => return Ok(Progress::Waiting),
            }
            if let Some(progress) = self.next(host)? {
                return Ok(progress);
            }
        }
    }

    fn pause(&mut self, step: Step, time: Duration) {
        (self.step, self.wait) = (step, Wait::Time);
        self.deadline = nova_rt::now() + time;
    }

    fn command(&mut self, host: &mut Host, step: Step, command: Command) {
        (self.step, self.wait) = (step, Wait::Command(host.command(command)));
        self.deadline = nova_rt::now() + COMMAND_TIMEOUT;
    }

    fn request(&mut self, host: &mut Host, step: Step, request: Request) -> Result<(), Error> {
        self.step = step;
        (self.expected, self.received) = (request.length(), 0);
        self.wait = Wait::Request(host.request(self.slot, request)?);
        self.deadline = nova_rt::now() + REQUEST_TIMEOUT;
        Ok(())
    }

    /// Il passo in corso è riuscito: ne usa il risultato e comincia il successivo.
    fn next(&mut self, host: &mut Host) -> Result<Option<Progress>, Error> {
        const WRONG: Progress = Progress::Failed("descrizione del dispositivo errata");
        let slot = self.slot;
        let mut data = [0; Configuration::START];
        // Restano a zero i byte che il dispositivo non ha inviato.
        let length = usize::from(self.received).min(data.len());
        host.data()?.0.read_bytes(0, &mut data[..length]);
        match self.step {
            Step::Settle => {
                // Un dispositivo presente all'avvio risulta collegato da poco finché non lo si conferma.
                host.controller.acknowledge_port(self.port);
                let port = host.controller.port(self.port);
                if !port.is_connected {
                    return Ok(Some(Progress::Failed("scollegato")));
                }
                if port.is_enabled {
                    // Dalla versione 3 la porta si attiva da sola.
                    self.pause(Step::Recover, Duration::ZERO);
                } else {
                    host.controller.reset_port(self.port);
                    (self.step, self.wait) = (Step::Reset, Wait::Reset);
                    self.deadline = nova_rt::now() + RESET_TIMEOUT;
                }
            }
            Step::Reset => self.pause(Step::Recover, RECOVERY),
            Step::Recover => self.command(host, Step::Enable, Command::EnableSlot),
            Step::Enable => {
                let port = host.controller.port(self.port);
                let Some(speed) = port.speed else {
                    // Il numero assegnato va restituito.
                    return self.give_up(host, "velocità sconosciuta");
                };
                if !host.add_device(slot, self.port, speed)? {
                    return self.give_up(host, "numero del dispositivo errato");
                }
                if let Some(device) = host.device(slot) {
                    host.contexts.describe(self.port, speed, &device.control);
                }
                let input = host.contexts()?;
                self.command(host, Step::Address, Command::Address { slot, input });
            }
            Step::Address => self.pause(Step::WaitForAddress, RECOVERY),
            Step::WaitForAddress => {
                let request = Request::read_descriptor(descriptor::DEVICE, Identity::START as u16);
                self.request(host, Step::Start, request)?;
            }
            Step::Start => {
                let Some(size) = control_size(&data) else {
                    return Ok(Some(WRONG));
                };
                let known = host.device(slot).map(|device| device.speed.control_size());
                if known == Some(size) {
                    self.identify(host)?;
                } else {
                    host.contexts.describe_control(size);
                    let input = host.contexts()?;
                    self.command(host, Step::Evaluate, Command::Evaluate { slot, input });
                }
            }
            Step::Evaluate => self.identify(host)?,
            Step::Identify => {
                let mut data = [0; Identity::LENGTH];
                host.data()?.0.read_bytes(0, &mut data);
                let identity = Identity::read(&data).filter(|_| self.is_complete());
                let Some(identity) = identity else {
                    return Ok(Some(WRONG));
                };
                if let Some(device) = &mut host.devices[usize::from(slot) - 1] {
                    device.identity = Some(identity);
                }
                if identity.class == HUB_CLASS {
                    return Ok(Some(self.refuse(host, "concentratore non supportato")));
                }
                self.read_configuration(host, Step::Measure, Configuration::START as u16)?;
            }
            Step::Measure => {
                let length = Configuration::total_length(&data);
                let Some(length) = length.filter(|length| usize::from(*length) <= PAGE) else {
                    return Ok(Some(WRONG));
                };
                self.read_configuration(host, Step::Configuration, length)?;
            }
            Step::Configuration => {
                let mut buffer = [0; PAGE];
                let Some(data) = self.read(host, &mut buffer)? else {
                    return Ok(Some(WRONG));
                };
                let Some(configuration) = Configuration::read(data) else {
                    return Ok(Some(WRONG));
                };
                let inputs = host.inputs.add(slot, &configuration)?;
                let has_disk = host.disks.add(slot, self.port, &configuration)?;
                if inputs == 0 && !has_disk {
                    return Ok(Some(
                        self.refuse(host, "tipo di dispositivo non supportato"),
                    ));
                }
                self.received = configuration.number.into();
                if let Some(device) = host.device(slot) {
                    let inputs = host.inputs.of(slot);
                    let endpoints = inputs.map(|input| (input.endpoint, &input.ring));
                    let endpoints = endpoints.chain(host.disks.endpoints(slot));
                    host.contexts
                        .describe_endpoints(self.port, device.speed, endpoints);
                }
                let input = host.contexts()?;
                self.command(host, Step::Configure, Command::Configure { slot, input });
            }
            Step::Configure => {
                let request = Request::set_configuration(self.received as u8);
                self.request(host, Step::Activate, request)?;
            }
            Step::Activate => return self.describe(host, 0),
            Step::Describe(index) => {
                let mut buffer = [0; PAGE];
                let Some(data) = self.read(host, &mut buffer)? else {
                    return Ok(Some(WRONG));
                };
                if let Err(error) = host.inputs.describe(slot, index, data) {
                    // Le altre interfacce possono funzionare.
                    let (port, reason) = (self.port, error.message());
                    log(format_args!(
                        "USB, porta {port}: interfaccia ignorata, {reason}"
                    ));
                }
                return self.describe(host, index + 1);
            }
            Step::Remove => {
                if matches!(self.wait, Wait::Over(_)) {
                    return Ok(Some(Progress::Done));
                }
                self.command(host, Step::Remove, Command::DisableSlot { slot });
            }
        }
        Ok(None)
    }

    fn identify(&mut self, host: &mut Host) -> Result<(), Error> {
        let request = Request::read_descriptor(descriptor::DEVICE, Identity::LENGTH as u16);
        self.request(host, Step::Identify, request)
    }

    fn read_configuration(
        &mut self,
        host: &mut Host,
        step: Step,
        length: u16,
    ) -> Result<(), Error> {
        let request = Request::read_descriptor(descriptor::CONFIGURATION, length);
        self.request(host, step, request)
    }

    /// Legge la descrizione dei rapporti della prossima interfaccia, oppure comincia a usarle.
    fn describe(&mut self, host: &mut Host, index: usize) -> Result<Option<Progress>, Error> {
        let input = host.inputs.of(self.slot).nth(index);
        if let Some((number, length)) = input.map(|input| (input.number, input.description)) {
            let length = length.min(PAGE as u16);
            let request = Request::read_report_descriptor(number, length);
            self.request(host, Step::Describe(index), request)?;
            return Ok(None);
        }
        let has_inputs = host.inputs.start(&host.controller, self.slot);
        let has_disk = host.disks.start(self.slot);
        if !has_inputs && !has_disk {
            return Ok(Some(self.refuse(host, "né tastiera né mouse")));
        }
        if has_disk {
            self.announce(host, "disco");
        }
        for input in host.inputs.of(self.slot) {
            self.announce(host, input.name());
        }
        Ok(Some(Progress::Done))
    }

    /// Il dispositivo ha inviato tutti i dati chiesti.
    fn is_complete(&self) -> bool {
        self.received == self.expected
    }

    /// Dati dell'ultima richiesta, se sono arrivati tutti.
    fn read<'a>(&self, host: &Host, buffer: &'a mut [u8; PAGE]) -> Result<Option<&'a [u8]>, Error> {
        let data = &mut buffer[..usize::from(self.received).min(PAGE)];
        host.data()?.0.read_bytes(0, data);
        Ok(self.is_complete().then_some(data))
    }

    fn announce(&self, host: &Host, text: &str) {
        let identity = host.device(self.slot).and_then(|device| device.identity);
        let (vendor, product) = identity
            .map(|identity| (identity.vendor, identity.product))
            .unwrap_or_default();
        let port = self.port;
        log(format_args!(
            "USB, porta {port}: {vendor:04x}:{product:04x}, {text}"
        ));
    }

    /// Il dispositivo funziona ma non serve: resta collegato, senza essere usato.
    fn refuse(&self, host: &Host, reason: &str) -> Progress {
        self.announce(host, reason);
        Progress::Done
    }

    /// Restituisce il numero di un dispositivo non ancora noto. Il tentativo è fallito.
    fn give_up(
        &mut self,
        host: &mut Host,
        reason: &'static str,
    ) -> Result<Option<Progress>, Error> {
        host.command(Command::DisableSlot { slot: self.slot });
        self.slot = 0;
        Ok(Some(Progress::Failed(reason)))
    }
}
