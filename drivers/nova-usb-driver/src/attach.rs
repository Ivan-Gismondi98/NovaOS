//! Riconoscimento di un dispositivo appena collegato, un passo alla volta.
//!
//! Ogni passo comincia qualcosa e il successivo aspetta che finisca. Nel frattempo il driver serve gli altri
//! dispositivi. Dopo un errore si ricomincia da capo.

use core::time::Duration;

use nova_driver::Error;
use nova_usb::{
    Changes, Configuration, Device as Identity, Hub, PortStatus, Request, control_size, descriptor,
};
use nova_xhci::{Command, Location, Outcome, PAGE, Place, Port, Speed};

use crate::host::{Host, Progress, log};
use crate::hubs::find_hub;

/// Il contatto di un connettore si stabilizza in questo tempo, indicato dalla specifica USB.
const SETTLE: Duration = Duration::from_millis(100);
/// Pause che la specifica concede al dispositivo dopo il ripristino e dopo aver ricevuto un indirizzo.
const RECOVERY: Duration = Duration::from_millis(10);
/// Pausa tra due letture dello stato di una porta durante il ripristino.
const POLL: Duration = Duration::from_millis(10);
const RESET_TIMEOUT: Duration = Duration::from_secs(1);
/// Se il controller non esegue un comando va ripristinato.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
/// Byte della più lunga tra le descrizioni di lunghezza fissa.
const SHORT: usize = 12;
const _: () = assert!(Configuration::START <= SHORT && Hub::LENGTH <= SHORT);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Settle,
    /// Ha chiesto lo stato della porta di un concentratore, prima del ripristino.
    Look,
    /// Ha chiesto al concentratore di ripristinarla.
    ResetPort,
    PollPort,
    /// Ha chiesto se il ripristino è concluso.
    CheckPort,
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
    /// Un concentratore va descritto anche al controller, poi le sue porte si accendono una alla volta.
    SetDepth,
    DescribeHub,
    Extend,
    Power(u8),
    Begin,
    /// Esamina le porte cambiate di un concentratore già collegato. Zero indica il concentratore.
    Check,
    Inspect(u8),
    Acknowledge(u8),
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

/// Collegamento o rimozione di un dispositivo, oppure esame delle porte di un concentratore.
pub(crate) struct Job {
    location: Location,
    /// Numero del dispositivo, zero finché il controller non l'ha assegnato.
    slot: u8,
    /// Dispositivo a cui è rivolta l'ultima richiesta: può essere il concentratore che lo precede.
    target: u8,
    /// Velocità del dispositivo collegato a un concentratore, letta dopo il ripristino.
    speed: Option<Speed>,
    /// Quando rinunciare al ripristino.
    reset_end: Duration,
    /// Cambiamenti ancora da confermare al concentratore.
    changes: Changes,
    /// Porte del concentratore e attesa dopo averle accese.
    ports: u8,
    power_delay: Duration,
    step: Step,
    wait: Wait,
    deadline: Duration,
    /// Byte chiesti e ricevuti con l'ultima richiesta.
    expected: u16,
    received: u16,
}

impl Job {
    fn new(location: Location, slot: u8, step: Step, wait: Wait) -> Self {
        Self {
            location,
            slot,
            target: slot,
            speed: None,
            reset_end: Duration::ZERO,
            changes: Changes::default(),
            ports: 0,
            power_delay: Duration::ZERO,
            step,
            wait,
            deadline: nova_rt::now(),
            expected: 0,
            received: 0,
        }
    }

    pub(crate) fn attach(location: Location) -> Self {
        let mut job = Self::new(location, 0, Step::Settle, Wait::Time);
        job.deadline += SETTLE;
        job
    }

    pub(crate) fn remove(location: Location, slot: u8) -> Self {
        // Il comando parte con il primo `advance`.
        Self::new(location, slot, Step::Remove, Wait::Time)
    }

    pub(crate) fn check(location: Location, slot: u8) -> Self {
        Self::new(location, slot, Step::Check, Wait::Time)
    }

    pub(crate) fn location(&self) -> Location {
        self.location
    }

    pub(crate) fn slot(&self) -> u8 {
        self.slot
    }

    pub(crate) fn target(&self) -> u8 {
        self.target
    }

    pub(crate) fn is_removal(&self) -> bool {
        self.step == Step::Remove
    }

    /// Quando chiamare di nuovo [`Self::advance`], se non arriva altro.
    pub(crate) fn deadline(&self) -> Duration {
        self.deadline
    }

    pub(crate) fn port_changed(&mut self, port: &Port) {
        if matches!(
            self.step,
            Step::Remove | Step::Check | Step::Inspect(_) | Step::Acknowledge(_)
        ) {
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
        self.request_to(self.slot, host, step, request)
    }

    fn request_to(
        &mut self,
        target: u8,
        host: &mut Host,
        step: Step,
        request: Request,
    ) -> Result<(), Error> {
        (self.step, self.target) = (step, target);
        (self.expected, self.received) = (request.length(), 0);
        self.wait = Wait::Request(host.request(target, request)?);
        self.deadline = nova_rt::now() + REQUEST_TIMEOUT;
        Ok(())
    }

    /// Il passo in corso è riuscito: ne usa il risultato e comincia il successivo.
    fn next(&mut self, host: &mut Host) -> Result<Option<Progress>, Error> {
        const WRONG: Progress = Progress::Failed("descrizione del dispositivo errata");
        let slot = self.slot;
        let mut data = [0; SHORT];
        // Restano a zero i byte che il dispositivo non ha inviato.
        let length = usize::from(self.received).min(data.len());
        host.data()?.0.read_bytes(0, &mut data[..length]);
        match self.step {
            Step::Settle if self.location.root_port().is_none() => {
                let Some((hub, port)) = self.hub(host) else {
                    return Ok(Some(Progress::Failed("concentratore scollegato")));
                };
                self.request_to(hub, host, Step::Look, Hub::read_port(port))?;
            }
            Step::Look | Step::CheckPort => return self.reset_behind(host, &data),
            Step::ResetPort => self.pause(Step::PollPort, POLL),
            Step::PollPort => {
                let Some((hub, port)) = self.hub(host) else {
                    return Ok(Some(Progress::Failed("concentratore scollegato")));
                };
                self.request_to(hub, host, Step::CheckPort, Hub::read_port(port))?;
            }
            Step::Settle => {
                let port = self.location.root_port().unwrap_or_default();
                // Un dispositivo presente all'avvio risulta collegato da poco finché non lo si conferma.
                host.controller.acknowledge_port(port);
                let state = host.controller.port(port);
                if !state.is_connected {
                    return Ok(Some(Progress::Failed("scollegato")));
                }
                if state.is_enabled && state.speed.is_some_and(|speed| speed > Speed::High) {
                    // Dalla versione 3 la porta si attiva da sola. Prima, se è già attiva, il dispositivo ha ancora un
                    // indirizzo, che perde solo con il ripristino.
                    self.pause(Step::Recover, Duration::ZERO);
                } else {
                    host.controller.reset_port(port);
                    (self.step, self.wait) = (Step::Reset, Wait::Reset);
                    self.deadline = nova_rt::now() + RESET_TIMEOUT;
                }
            }
            Step::Reset => self.pause(Step::Recover, RECOVERY),
            Step::Recover => self.command(host, Step::Enable, Command::EnableSlot),
            Step::Enable => {
                let Some(place) = self.place(host) else {
                    // Il numero assegnato va restituito.
                    let reason = host.controller.unknown_speed();
                    return self.give_up(host, reason);
                };
                if !host.add_device(slot, place)? {
                    return self.give_up(host, "numero del dispositivo errato");
                }
                if let Some(device) = host.device(slot) {
                    host.contexts.describe(&place, &device.control);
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
                let known = host
                    .device(slot)
                    .map(|device| device.place.speed.control_size());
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
                let has_disk = host.disks.add(slot, self.location, &configuration)?;
                let hub = find_hub(&configuration);
                if let Some(endpoint) = hub {
                    if self.location.depth() == Location::MAX_DEPTH {
                        return Ok(Some(self.refuse(host, "troppi concentratori in fila")));
                    }
                    if !host
                        .hubs
                        .add(slot, self.location, endpoint, self.is_fast(host))?
                    {
                        return Ok(Some(self.refuse(host, "troppi concentratori")));
                    }
                }
                let device = host.device(slot);
                let device = device.map(|device| (device.place.speed, device.identity));
                let has_sound = match device {
                    Some((speed, identity)) if host.controller.has_sound() => {
                        let name = identity.map_or(0, |identity| identity.name);
                        let (place, controller) = ((self.location, speed), host.controller);
                        host.sounds
                            .add(slot, place, controller, &configuration, name)?
                    }
                    _ => false,
                };
                if inputs == 0 && !has_disk && !has_sound && hub.is_none() {
                    return Ok(Some(
                        self.refuse(host, "tipo di dispositivo non supportato"),
                    ));
                }
                self.received = configuration.number.into();
                if let Some(device) = host.device(slot) {
                    let inputs = host.inputs.of(slot);
                    let endpoints = inputs.map(|input| (input.endpoint, &input.ring));
                    let endpoints = endpoints.chain(host.disks.endpoints(slot));
                    let endpoints = endpoints.chain(host.hubs.endpoints(slot));
                    let endpoints = endpoints.chain(host.sounds.endpoints(slot));
                    host.contexts.describe_endpoints(&device.place, endpoints);
                }
                let input = host.contexts()?;
                self.command(host, Step::Configure, Command::Configure { slot, input });
            }
            Step::Configure => {
                let request = Request::set_configuration(self.received as u8);
                self.request(host, Step::Activate, request)?;
            }
            Step::Activate if host.hubs.of(slot).is_some() => {
                let is_version_3 = self.is_fast(host);
                if is_version_3 {
                    let depth = self.location.depth() as u16;
                    self.request(host, Step::SetDepth, Hub::set_depth(depth))?;
                } else {
                    self.read_hub(host)?;
                }
            }
            Step::SetDepth => self.read_hub(host)?,
            Step::DescribeHub => return self.extend(host, &data),
            Step::Extend => self.power(host, 1)?,
            Step::Power(port) => self.power(host, port + 1)?,
            Step::Begin => {
                if let Some(hub) = host.hubs.of_mut(slot) {
                    hub.begin(self.ports);
                }
                self.announce(host, "concentratore");
                return Ok(Some(Progress::Done));
            }
            Step::Check => return self.check_next(host),
            Step::Inspect(port) => {
                let changes = if port == 0 {
                    Hub::changes(&data)
                } else {
                    self.read_port(host, port, &data)
                };
                let Some(changes) = changes.filter(|_| self.is_complete()) else {
                    return Ok(Some(WRONG));
                };
                self.changes = changes;
                return self.acknowledge(host, port);
            }
            Step::Acknowledge(port) => return self.acknowledge(host, port),
            Step::Activate => return self.describe(host, 0),
            Step::Describe(index) => {
                let mut buffer = [0; PAGE];
                let Some(data) = self.read(host, &mut buffer)? else {
                    return Ok(Some(WRONG));
                };
                if let Err(error) = host.inputs.describe(slot, index, data) {
                    // Le altre interfacce possono funzionare.
                    let (port, reason) = (self.location, error.message());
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

    /// Numero del concentratore a cui è collegato e sua porta.
    fn hub(&self, host: &Host) -> Option<(u8, u8)> {
        let (parent, port) = self.location.parent()?;
        let hub = host.hubs.iter().find(|hub| hub.location == parent)?;
        Some((hub.slot, port))
    }

    /// Posto del dispositivo, noto dopo il ripristino della porta.
    fn place(&self, host: &Host) -> Option<Place> {
        let Some((hub, port)) = self.hub(host) else {
            return Some(Place {
                location: self.location,
                speed: host.port(self.location).speed?,
                translator: None,
            });
        };
        Place::behind(&host.device(hub)?.place, hub, port, self.speed?)
    }

    /// Il dispositivo usa la versione 3 o successiva.
    fn is_fast(&self, host: &Host) -> bool {
        let device = host.device(self.slot);
        device.is_some_and(|device| device.place.speed >= Speed::Super)
    }

    /// È arrivato lo stato della porta di un concentratore: la ripristina, oppure controlla se ha finito.
    fn reset_behind(&mut self, host: &mut Host, data: &[u8]) -> Result<Option<Progress>, Error> {
        let Some((hub, port)) = self.hub(host) else {
            return Ok(Some(Progress::Failed("concentratore scollegato")));
        };
        let is_version_3 = host.hubs.of(hub).is_some_and(|hub| hub.is_version_3);
        let status = PortStatus::read(data, is_version_3).filter(|_| self.is_complete());
        let Some(status) = status else {
            return Ok(Some(Progress::Failed("stato della porta errato")));
        };
        host.hubs
            .set_port(self.location, describe_port(&status, is_version_3));
        if !status.is_connected() {
            return Ok(Some(Progress::Failed("scollegato")));
        }
        if status.has_changed() {
            // Il concentratore lo segnala di nuovo, e si ricomincia.
            return Ok(Some(Progress::Failed("collegamento instabile")));
        }
        self.speed = speed(&status, is_version_3);
        if self.step == Step::Look {
            if is_version_3 && status.is_enabled() {
                self.pause(Step::Recover, Duration::ZERO);
            } else {
                self.reset_end = nova_rt::now() + RESET_TIMEOUT;
                self.request_to(hub, host, Step::ResetPort, Hub::reset_port(port))?;
            }
        } else if status.is_reset() && status.is_enabled() {
            let request = Hub::acknowledge_reset(port);
            self.request_to(hub, host, Step::Reset, request)?;
        } else if nova_rt::now() >= self.reset_end {
            return Ok(Some(Progress::Failed("il dispositivo non risponde")));
        } else {
            self.pause(Step::PollPort, POLL);
        }
        Ok(None)
    }

    fn read_hub(&mut self, host: &mut Host) -> Result<(), Error> {
        let request = Hub::read_descriptor(self.is_fast(host));
        self.request(host, Step::DescribeHub, request)
    }

    /// Descrive al controller il concentratore appena letto.
    fn extend(&mut self, host: &mut Host, data: &[u8]) -> Result<Option<Progress>, Error> {
        let is_fast = self.is_fast(host);
        let slot = self.slot;
        let (Some(hub), Some(device), Some(known)) = (
            Hub::read(data, is_fast).filter(|_| self.is_complete()),
            host.device(slot),
            host.hubs.of(slot),
        ) else {
            return Ok(Some(Progress::Failed(
                "descrizione del concentratore errata",
            )));
        };
        host.contexts
            .describe_hub(&device.place, &hub, &known.endpoint);
        self.ports = hub.ports.min(Location::MAX_PORTS);
        self.power_delay = Duration::from_millis(hub.power_delay.into());
        let input = host.contexts()?;
        self.command(host, Step::Extend, Command::Configure { slot, input });
        Ok(None)
    }

    /// Accende questa porta e le successive.
    fn power(&mut self, host: &mut Host, port: u8) -> Result<(), Error> {
        if port <= self.ports {
            return self.request(host, Step::Power(port), Hub::power_port(port));
        }
        self.pause(Step::Begin, self.power_delay);
        Ok(())
    }

    /// Esamina la prossima porta cambiata, oppure torna ad aspettare gli avvisi.
    fn check_next(&mut self, host: &mut Host) -> Result<Option<Progress>, Error> {
        let Some(hub) = host.hubs.of_mut(self.slot) else {
            return Ok(Some(Progress::Done));
        };
        let Some(port) = hub.take_change() else {
            hub.watch(&host.controller);
            return Ok(Some(Progress::Done));
        };
        let request = match port {
            0 => Hub::read_state(),
            port => Hub::read_port(port),
        };
        self.request(host, Step::Inspect(port), request)?;
        Ok(None)
    }

    /// Lo stato di una porta è arrivato. Restituisce i cambiamenti da confermare.
    fn read_port(&self, host: &mut Host, port: u8, data: &[u8]) -> Option<Changes> {
        let is_version_3 = host.hubs.of(self.slot)?.is_version_3;
        let status = PortStatus::read(data, is_version_3).filter(|_| self.is_complete())?;
        let location = self.location.behind(port)?;
        let found = describe_port(&status, is_version_3);
        host.hubs.set_port(location, found);
        host.port_changed(location, &found);
        Some(status.changes())
    }

    /// Conferma il prossimo cambiamento, poi passa alla porta successiva.
    fn acknowledge(&mut self, host: &mut Host, port: u8) -> Result<Option<Progress>, Error> {
        let Some(change) = self.changes.next() else {
            return self.check_next(host);
        };
        let request = Hub::acknowledge((port != 0).then_some(port), change);
        self.request(host, Step::Acknowledge(port), request)?;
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
        let has_sound = host.sounds.start(self.slot);
        if !has_inputs && !has_disk && !has_sound {
            return Ok(Some(self.refuse(host, "né tastiera né mouse")));
        }
        if has_disk {
            self.announce(host, "disco");
        }
        if has_sound {
            self.announce(host, "audio");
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
        let port = self.location;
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

/// Velocità del dispositivo collegato a un concentratore.
fn speed(status: &PortStatus, is_version_3: bool) -> Option<Speed> {
    status.is_enabled().then_some(if is_version_3 {
        Speed::Super
    } else if status.is_low_speed() {
        Speed::Low
    } else if status.is_high_speed() {
        Speed::High
    } else {
        Speed::Full
    })
}

fn describe_port(status: &PortStatus, is_version_3: bool) -> Port {
    Port {
        is_connected: status.is_connected(),
        has_changed: status.has_changed(),
        is_enabled: status.is_enabled(),
        is_reset: status.is_reset(),
        speed: speed(status, is_version_3),
    }
}
