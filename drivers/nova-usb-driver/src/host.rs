//! Uso del controller: memoria condivisa, avvisi, porte e richieste.

use core::ptr::NonNull;
use core::time::Duration;

use nova_driver::Error;
use nova_input_server::Server;
use nova_registers::Registers;
use nova_rt::device::{Control, DeviceMemory};
use nova_rt::ipc::{Event as Signal, Handle};
use nova_usb::{Device as Identity, Request};
use nova_usb_engine::Area;
use nova_xhci::{Command, Contexts, Event, Location, Outcome, PAGE, Place, Port, Ring, Work};

use crate::attach::Job;
use crate::controller::{
    Controller, Events, Started, start_ehci, start_ohci, start_uhci, start_xhci,
};
use crate::disks::{Disks, Flow, MAX_DISKS};
use crate::hubs::{Hubs, MAX_HUBS};
use crate::inputs::{Inputs, MAX_INPUTS};
use crate::sounds::{MAX_SOUNDS, Sounds};

/// Dispositivi collegati insieme, al massimo.
pub(crate) const MAX_DEVICES: usize = 16;
/// Tentativi per un dispositivo che non risponde come previsto.
const MAX_ATTEMPTS: u8 = 3;
/// Attesa tra due letture dello stato, quando il controller non può inviare un interrupt.
const POLL: Duration = Duration::from_millis(1);
pub(crate) const START_TIMEOUT: Duration = Duration::from_secs(1);
/// Tempo concesso al firmware per cedere il controller.
pub(crate) const FIRMWARE_TIMEOUT: Duration = Duration::from_millis(500);

/// Avvia un controller con i registri in memoria.
type StartController = fn(&Control, Registers) -> Result<Started, Error>;

/// Pagine condivise con il controller.
pub(crate) const DEVICES: usize = 0;
pub(crate) const COMMANDS: usize = 1;
pub(crate) const EVENTS: usize = 2;
pub(crate) const SEGMENTS: usize = 3;
pub(crate) const CONTEXTS: usize = 4;
const DATA: usize = 5;
/// Per ogni dispositivo la descrizione tenuta dal controller, poi la coda di controllo.
const FIRST_DEVICE: usize = 6;
const FIRST_INPUT: usize = FIRST_DEVICE + MAX_DEVICES;
const FIRST_DISK: usize = FIRST_INPUT + MAX_INPUTS;
const FIRST_HUB: usize = FIRST_DISK + MAX_DISKS;
pub(crate) const PAGES: usize = FIRST_HUB + MAX_HUBS;
/// Byte della descrizione di un dispositivo, al massimo.
const CONTEXT: usize = 2048;
const CONTROL_RING: usize = 1024;

/// Memoria raggiunta anche dal controller, divisa in pagine.
#[derive(Clone, Copy)]
pub(crate) struct Shared {
    registers: Registers,
    address: u64,
}

impl Shared {
    pub(crate) fn new(memory: DeviceMemory) -> Self {
        Self {
            // SAFETY: la memoria resta accessibile fino alla fine del programma, e nessun riferimento Rust la indica.
            registers: unsafe { Registers::new(memory.start, memory.length) },
            address: memory.address,
        }
    }

    pub(crate) fn area(&self) -> Area {
        Area {
            memory: self.registers,
            address: self.address,
        }
    }

    /// Parte della memoria e suo indirizzo per il controller.
    pub(crate) fn part(&self, offset: usize, length: usize) -> Result<(Registers, u64), Error> {
        let part = self.registers.part(offset, length);
        let part = part.ok_or(Error::Unusable("memoria del driver troppo piccola"))?;
        Ok((part, self.address + offset as u64))
    }

    pub(crate) fn page(&self, index: usize) -> Result<(Registers, u64), Error> {
        self.part(index * PAGE, PAGE)
    }
}

/// Dispositivo a cui il controller ha assegnato un numero, da 1 a [`MAX_DEVICES`].
pub(crate) struct Device {
    pub(crate) place: Place,
    pub(crate) control: Ring,
    pub(crate) identity: Option<Identity>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PortState {
    /// Da esaminare appena possibile.
    is_new: bool,
    /// Il dispositivo noto non c'è più o non risponde.
    is_lost: bool,
    /// Tentativi falliti da quando è stato collegato.
    failures: u8,
}

pub(crate) struct Host {
    pub(crate) controller: Controller,
    commands: Ring,
    events: Events,
    pub(crate) contexts: Contexts,
    pub(crate) shared: Shared,
    interrupt: Signal,
    /// Dal numero 1.
    pub(crate) devices: &'static mut [Option<Device>; MAX_DEVICES],
    /// Stato delle porte del controller. Quello delle altre è in `hubs`.
    ports: [PortState; 256],
    job: Option<Job>,
    /// L'ultimo lavoro ha esaminato un concentratore: il prossimo riguarda altro, se c'è.
    has_checked: bool,
    pub(crate) inputs: Inputs,
    pub(crate) disks: Disks,
    pub(crate) hubs: Hubs,
    pub(crate) sounds: Sounds,
}

pub(crate) fn unusable(error: nova_xhci::Error) -> Error {
    Error::Unusable(error.message())
}

impl Host {
    pub(crate) fn start(control: &Control) -> Result<Self, Error> {
        let interface = (control.read_configuration(8)? >> 8) as u8;
        let start_controller = match interface {
            nova_xhci::INTERFACE => Some(start_xhci as StartController),
            nova_ehci::INTERFACE => Some(start_ehci as StartController),
            nova_ohci::INTERFACE => Some(start_ohci as StartController),
            nova_uhci::INTERFACE => None,
            _ => return Err(Error::Unusable("controller USB di tipo sconosciuto")),
        };
        let Started {
            controller,
            commands,
            events,
            contexts,
            shared,
            interrupt,
        } = match start_controller {
            Some(start_controller) => {
                let (start, length) = control.map_registers(0)?;
                // SAFETY: i registri restano accessibili fino alla fine del programma. La pagina con la tabella degli
                // interrupt, che il kernel tiene per sé, non contiene quelli usati da `Controller`.
                let registers = unsafe { Registers::new(start, length) };
                start_controller(control, registers)?
            }
            None => start_uhci(control)?,
        };

        let mut ports = [PortState::default(); 256];
        for port in 1..=controller.ports() {
            controller.power_port(port);
            // Chi era già collegato non produce sempre un avviso.
            ports[usize::from(port)].is_new = true;
        }
        Ok(Self {
            controller,
            commands,
            events,
            contexts,
            shared,
            interrupt,
            devices: allocate()?,
            ports,
            job: None,
            has_checked: false,
            inputs: Inputs::new(shared, FIRST_INPUT * PAGE)?,
            disks: Disks::new(control, shared, FIRST_DISK)?,
            hubs: Hubs::new(shared, FIRST_HUB * PAGE)?,
            sounds: Sounds::new(control)?,
        })
    }

    pub(crate) fn interrupt(&self) -> &Handle {
        &self.interrupt.0
    }

    pub(crate) fn deadline(&self) -> Option<Duration> {
        let job = self.job.as_ref().map(Job::deadline);
        let others = [
            self.disks.deadline(),
            self.sounds.deadline(),
            self.events.deadline(),
        ];
        job.into_iter().chain(others.into_iter().flatten()).min()
    }

    /// Esegue ciò che è possibile ora, senza attendere.
    pub(crate) fn update(&mut self, server: &mut Server) -> Result<(), Error> {
        self.receive_all(server)?;
        self.advance_disks()?;
        self.advance_sounds()?;
        self.sounds.update()?;
        self.advance_jobs(server)?;
        self.events.push();
        Ok(())
    }

    /// Fa partire subito i lavori aggiunti dopo l'ultimo [`Self::update`].
    pub(crate) fn push(&mut self) {
        self.events.push();
    }

    fn receive_all(&mut self, server: &mut Server) -> Result<(), Error> {
        self.events.start();
        // Un controller guasto non deve trattenere il driver per sempre.
        for _ in 0..2 * PAGE / 16 {
            let Some(event) = self.events.next() else {
                break;
            };
            self.receive(event, server)?;
        }
        self.events.finish();
        self.controller.check()
    }

    fn advance_jobs(&mut self, server: &mut Server) -> Result<(), Error> {
        loop {
            let Some(mut job) = self.job.take().or_else(|| self.next_job()) else {
                return Ok(());
            };
            match job.advance(self)? {
                Progress::Waiting => {
                    self.job = Some(job);
                    return Ok(());
                }
                Progress::Done => {
                    if job.is_removal() {
                        self.inputs.remove(job.slot(), server)?;
                        self.disks.remove(job.slot());
                        self.hubs.remove(job.slot());
                        self.sounds.remove(job.slot());
                        self.forget(job.slot())?;
                        // Un errore arrivato durante la rimozione riguarda il dispositivo tolto, non quello che forse è già al
                        // suo posto.
                        if let Some(state) = self.state(job.location()) {
                            state.is_lost = false;
                        }
                    }
                }
                // Il controller continuerebbe a usare la memoria del dispositivo.
                Progress::Failed(reason) if job.is_removal() => {
                    return Err(Error::Unusable(reason));
                }
                Progress::Failed(reason) => self.fail(&job, reason),
            }
        }
    }

    /// Prosegue il lavoro di ogni disco finché non c'è qualcosa da aspettare.
    pub(crate) fn advance_disks(&mut self) -> Result<(), Error> {
        for index in 0..MAX_DISKS {
            let Some(mut disk) = self.disks.list[index].take() else {
                continue;
            };
            let flow = disk.advance(index, self)?;
            if let Flow::Lost(reason) = flow {
                let port = disk.port();
                self.lose(port);
                if self.port(port).is_connected {
                    log(format_args!(
                        "USB, porta {port}: {reason}, disco da ricollegare"
                    ));
                }
            }
            self.disks.list[index] = Some(disk);
        }
        Ok(())
    }

    /// Come [`Self::advance_disks`], per i dispositivi audio.
    pub(crate) fn advance_sounds(&mut self) -> Result<(), Error> {
        for index in 0..MAX_SOUNDS {
            let Some(mut sound) = self.sounds.list[index].take() else {
                continue;
            };
            let result = sound.advance(self)?;
            if let Err(reason) = result {
                let port = sound.port();
                self.lose(port);
                if self.port(port).is_connected {
                    log(format_args!(
                        "USB, porta {port}: {reason}, audio da ricollegare"
                    ));
                }
            }
            self.sounds.list[index] = Some(sound);
        }
        Ok(())
    }

    fn receive(&mut self, event: Event, server: &mut Server) -> Result<(), Error> {
        match event {
            Event::Port(port) if (1..=self.controller.ports()).contains(&port) => {
                let found = self.controller.port(port);
                self.controller.acknowledge_port(port);
                let location = Location::root(port);
                if let Some(job) = &mut self.job
                    && job.location() == location
                {
                    job.port_changed(&found);
                }
                self.port_changed(location, &found);
            }
            Event::Command {
                work,
                slot,
                outcome,
            } => {
                if let Some(job) = &mut self.job {
                    job.command_done(work, slot, outcome);
                }
                self.disks.command_done(work, outcome);
                self.sounds.command_done(work, outcome);
            }
            Event::Transfer {
                work,
                slot,
                endpoint: 1,
                outcome,
                left,
            } => {
                if let Some(job) = self.job.as_mut().filter(|job| job.target() == slot) {
                    job.request_done(work, outcome, left);
                } else {
                    self.disks.transfer_done(slot, work, outcome, left);
                    self.sounds.request_done(slot, work, outcome);
                }
            }
            Event::Transfer {
                work,
                slot,
                endpoint,
                outcome,
                left,
            } => {
                let Some(device) = self.device(slot) else {
                    return Ok(());
                };
                let location = device.place.location;
                let place = (slot, endpoint);
                if self.disks.transfer_done(slot, work, outcome, left)
                    || self.sounds.transfer_done(place, work, outcome, left)
                {
                    return Ok(());
                }
                if outcome == Outcome::Done {
                    if let Some(state) = self.state(location) {
                        state.failures = 0;
                    }
                    if self.hubs.receive(slot, work) {
                        return Ok(());
                    }
                    let controller = &self.controller;
                    self.inputs
                        .receive(controller, server, (slot, endpoint), work, left)?;
                } else if !self.is_lost(location) {
                    // Accade anche appena prima dell'avviso che il dispositivo è stato tolto.
                    self.lose(location);
                }
            }
            Event::Port(_) | Event::Other => {}
        }
        Ok(())
    }

    /// Prossimo lavoro. Un concentratore con troppi avvisi non impedisce di riconoscere gli altri dispositivi.
    fn next_job(&mut self) -> Option<Job> {
        let is_first = !self.has_checked;
        let check = |host: &Self| {
            let mut hubs = host.hubs.changed();
            let (slot, location) = hubs.find(|(_, location)| !host.is_unreachable(*location))?;
            Some(Job::check(location, slot))
        };
        let mut job = is_first.then(|| check(self)).flatten();
        self.has_checked = job.is_some();
        job = job.or_else(|| self.next_port_job());
        if job.is_none() && !is_first {
            job = check(self);
            self.has_checked = job.is_some();
        }
        job
    }

    /// Lavoro per la prima porta che ne ha bisogno.
    fn next_port_job(&mut self) -> Option<Job> {
        while let Some(location) = self.new_port() {
            let state = self.state(location)?;
            state.is_new = false;
            let (is_lost, failures) = (state.is_lost, state.failures);
            let is_connected = self.port(location).is_connected;
            let known = (1..).zip(self.devices.iter()).find_map(|(slot, device)| {
                let place = device.as_ref()?.place;
                (place.location == location).then_some(slot)
            });
            if let Some(slot) = known {
                if !is_lost && is_connected {
                    continue;
                }
                // Prima di un concentratore si tolgono i dispositivi collegati, a partire dai più lontani.
                let behind = (1..).zip(self.devices.iter()).filter_map(|(slot, device)| {
                    let found = device.as_ref()?.place.location;
                    found.is_behind(location).then_some((found, slot))
                });
                let last = behind.max_by_key(|(found, _)| found.depth());
                if let Some(state) = self.state(location) {
                    // Tolto il vecchio, potrebbe essercene già uno nuovo.
                    (state.is_new, state.is_lost) = (true, last.is_some());
                }
                let (location, slot) = last.unwrap_or((location, slot));
                return Some(Job::remove(location, slot));
            }
            if is_connected && failures < MAX_ATTEMPTS {
                return Some(Job::attach(location));
            }
        }
        None
    }

    /// Prima porta da esaminare.
    fn new_port(&self) -> Option<Location> {
        let ports = (1..=self.controller.ports()).map(Location::root);
        let behind = self.hubs.iter().flat_map(|hub| {
            let ports = 1..=hub.ports;
            ports.filter_map(|port| hub.location.behind(port))
        });
        ports.chain(behind).find(|location| {
            let state = self.known_state(*location);
            state.is_some_and(|state| state.is_new) && !self.is_unreachable(*location)
        })
    }

    fn known_state(&self, location: Location) -> Option<PortState> {
        if let Some(port) = location.root_port() {
            return self.ports.get(usize::from(port)).copied();
        }
        self.hubs.known_state(location)
    }

    fn state(&mut self, location: Location) -> Option<&mut PortState> {
        if let Some(port) = location.root_port() {
            return self.ports.get_mut(usize::from(port));
        }
        self.hubs.state(location)
    }

    fn is_lost(&self, location: Location) -> bool {
        self.known_state(location).is_none_or(|state| state.is_lost)
    }

    /// Un concentratore da attraversare, o quello che si trova qui, non funziona più.
    fn is_unreachable(&self, location: Location) -> bool {
        let mut next = location.parent();
        while let Some((hub, _)) = next {
            if self.is_lost(hub) {
                return true;
            }
            next = hub.parent();
        }
        false
    }

    pub(crate) fn port(&self, location: Location) -> Port {
        match location.root_port() {
            Some(port) => self.controller.port(port),
            None => self.hubs.port(location),
        }
    }

    /// Lo stato di una porta è cambiato.
    pub(crate) fn port_changed(&mut self, location: Location, port: &Port) {
        let mut devices = self.devices.iter().flatten();
        let is_known = devices.any(|device| device.place.location == location);
        if let Some(state) = self.state(location) {
            state.is_new = true;
            if port.has_changed {
                state.failures = 0;
            }
            state.is_lost |= is_known && (port.has_changed || !port.is_enabled);
        }
    }

    /// Il dispositivo va riconosciuto da capo.
    fn lose(&mut self, location: Location) {
        if let Some(state) = self.state(location) {
            (state.is_new, state.is_lost) = (true, true);
            state.failures = state.failures.saturating_add(1);
        }
    }

    fn fail(&mut self, job: &Job, reason: &'static str) {
        let location = job.location();
        let Some(state) = self.state(location) else {
            return;
        };
        state.is_new = true;
        state.is_lost |= job.slot() != 0;
        state.failures = state.failures.saturating_add(1);
        let next = if state.failures < MAX_ATTEMPTS {
            "nuovo tentativo"
        } else {
            "va ricollegato"
        };
        if self.port(location).is_connected {
            log(format_args!("USB, porta {location}: {reason}, {next}"));
        }
    }

    /// Il controller non usa più la memoria del dispositivo.
    fn forget(&mut self, slot: u8) -> Result<(), Error> {
        self.set_context(slot, 0)?;
        if let Some(device) = self.devices[usize::from(slot) - 1].take() {
            log(format_args!("USB, porta {}: libera", device.place.location));
        }
        Ok(())
    }

    /// Comunica dove il controller tiene la descrizione di un dispositivo.
    fn set_context(&self, slot: u8, address: u64) -> Result<(), Error> {
        let (devices, _) = self.shared.page(DEVICES)?;
        devices.write_u64(8 * usize::from(slot), address);
        Ok(())
    }

    /// Prepara la memoria per il dispositivo a cui il controller ha assegnato questo numero.
    pub(crate) fn add_device(&mut self, slot: u8, place: Place) -> Result<bool, Error> {
        let index = usize::from(slot).wrapping_sub(1);
        let Some(None) = self.devices.get(index) else {
            return Ok(false);
        };
        let start = (FIRST_DEVICE + index) * PAGE;
        let (context, address) = self.shared.part(start, CONTEXT)?;
        for word in 0..CONTEXT / 4 {
            context.write(4 * word, 0_u32);
        }
        let (control, control_address) = self.shared.part(start + CONTEXT, CONTROL_RING)?;
        self.set_context(slot, address)?;
        self.devices[index] = Some(Device {
            place,
            control: Ring::new(control, control_address),
            identity: None,
        });
        Ok(true)
    }

    pub(crate) fn device(&self, slot: u8) -> Option<&Device> {
        let index = usize::from(slot).checked_sub(1)?;
        self.devices.get(index)?.as_ref()
    }

    /// Invia un comando e ne restituisce l'indirizzo.
    pub(crate) fn command(&mut self, command: Command) -> u64 {
        // SAFETY: il comando indica al massimo la memoria di `contexts`, che nessun riferimento Rust indica. Ogni
        // `Job` attende la fine di un comando prima del successivo.
        let work = unsafe { self.commands.push(command.into()) };
        self.controller.notify_commands();
        work
    }

    /// Descrizioni per i comandi: memoria e suo indirizzo.
    pub(crate) fn contexts(&self) -> Result<u64, Error> {
        Ok(self.shared.page(CONTEXTS)?.1)
    }

    /// Dati dell'ultima richiesta di controllo.
    pub(crate) fn data(&self) -> Result<(Registers, u64), Error> {
        self.shared.page(DATA)
    }

    /// Invia una richiesta di controllo. Restituisce l'indirizzo della parte con i dati, se c'è, e della
    /// conferma. I dati finiscono in [`Self::data`].
    pub(crate) fn request(&mut self, slot: u8, request: Request) -> Result<[u64; 2], Error> {
        let (_, address) = self.data()?;
        self.request_with(slot, request, address)
    }

    /// Come [`Self::request`], con i dati a questo indirizzo.
    pub(crate) fn request_with(
        &mut self,
        slot: u8,
        request: Request,
        address: u64,
    ) -> Result<[u64; 2], Error> {
        let [setup, data, status] = Work::control(request, address);
        let device = self.devices[usize::from(slot) - 1].as_mut();
        let device = device.ok_or(Error::Unusable("dispositivo USB assente"))?;
        // SAFETY: nessun riferimento Rust indica la memoria dei dati, lunga almeno quanto la richiesta. Chi la
        // invia ne attende la fine prima della successiva, e dopo un errore la coda ricomincia da qui o è nuova.
        let [_, data, status] = [setup, data, status]
            .map(|work| work.map_or(0, |work| unsafe { device.control.push(work) }));
        self.controller.notify(slot, 1);
        Ok([data, status])
    }
}

/// Avanzamento di un [`Job`].
pub(crate) enum Progress {
    Waiting,
    Done,
    Failed(&'static str),
}

/// Assegna al controller le pagine che chiede per sé. Restituisce l'indirizzo del loro elenco.
pub(crate) fn reserve(control: &Control, count: usize) -> Result<u64, Error> {
    if count == 0 {
        return Ok(0);
    }
    let list = (8 * count).next_multiple_of(PAGE);
    let memory = Shared::new(control.map_memory(list + count * PAGE)?);
    for index in 0..count {
        let page = memory.address + (list + index * PAGE) as u64;
        memory.registers.write_u64(8 * index, page);
    }
    Ok(memory.address)
}

pub(crate) fn wait_until(limit: Duration, is_done: impl Fn() -> bool) -> Result<(), Error> {
    let end = nova_rt::now() + limit;
    while !is_done() {
        if nova_rt::now() >= end {
            return Err(Error::TimedOut);
        }
        nova_rt::sleep(POLL)?;
    }
    Ok(())
}

/// Scrive nel registro. Se non è possibile il driver lavora lo stesso.
pub(crate) fn log(message: core::fmt::Arguments<'_>) {
    let _ = nova_rt::log_format(message);
}

/// Spazio per valori troppo grandi per lo stack, che dura quanto il programma.
pub(crate) fn allocate<T, const COUNT: usize>() -> Result<&'static mut [Option<T>; COUNT], Error> {
    let length = size_of::<[Option<T>; COUNT]>().next_multiple_of(PAGE);
    let start = nova_rt::map(length)?.cast::<Option<T>>();
    for index in 0..COUNT {
        // SAFETY: la memoria appena ottenuta contiene tutti i valori, comincia da una pagina e nessun altro la
        // usa.
        unsafe { start.add(index).write(None) };
    }
    let mut values: NonNull<[Option<T>; COUNT]> = start.cast();
    // SAFETY: ora ogni valore è valido, e la memoria resta accessibile fino alla fine del programma.
    Ok(unsafe { values.as_mut() })
}
