//! Dischi collegati. Ogni comando procede a passi, così un disco lento non ferma tastiere, mouse e altri dischi.
//!
//! I dati passano da una memoria del driver: il controller non raggiunge mai quella dei client.

use core::time::Duration;

use nova_block::{Description, SECTOR, reply};
use nova_disk_server::{Data, Group, Memory, Operation, Server, Step};
use nova_driver::{Action, Error, MAX_CLIENTS, MAX_MESSAGE, Reply, Request};
use nova_registers::Registers;
use nova_rt::device::Control;
use nova_rt::memory::{Mapping, SharedMemory};
use nova_usb::{Configuration, Endpoint, Request as ControlRequest, Transfer};
use nova_usb_storage::{
    CLASS, COMMAND_LENGTH, Capacity, Command, STATUS_LENGTH, Sense, Status, is_disk, is_protected,
};
use nova_xhci::{Command as ControllerCommand, Location, Outcome, PAGE, Ring, Work, address_of};

use crate::host::{Host, Shared, allocate, log};

/// Dischi usati insieme, al massimo.
pub(crate) const MAX_DISKS: usize = 4;
/// Dati di una richiesta, al massimo. Il controller non accetta di più in un solo elemento, che inoltre non può
/// attraversare un multiplo di questa dimensione.
const BUFFER: usize = 1 << 16;

/// Ogni disco ha una pagina: due code, il comando e la risposta.
const RING: usize = 1024;
const COMMAND: usize = 2 * RING;
const STATUS: usize = COMMAND + 64;

/// Tempo concesso a un comando: un disco meccanico può doversi avviare. È inferiore a quello dei client.
const TIMEOUT: Duration = Duration::from_secs(20);
/// Attesa prima di ripetere un comando a un disco che si sta preparando, e numero di tentativi.
const PAUSE: Duration = Duration::from_millis(100);
const MAX_ATTEMPTS: u32 = 100;

/// Memoria di un client, letta e scritta dal driver.
pub(crate) struct Copied;

impl Memory for Copied {
    type Place = Mapping;

    fn attach(&mut self, _: &SharedMemory, mapping: Mapping) -> Result<Option<Mapping>, Error> {
        Ok(Some(mapping))
    }

    fn detach(&mut self, _: Mapping) -> Result<(), Error> {
        Ok(())
    }
}

/// Scopo del comando in corso.
#[derive(Clone, Copy)]
enum Task {
    /// In attesa di una richiesta.
    Idle,
    Identify,
    Test,
    Measure,
    MeasureLarge,
    Settings,
    Client(usize, Operation),
    /// Il disco non è utilizzabile finché non lo si ricollega.
    Unusable,
}

#[derive(Clone, Copy)]
enum Phase {
    /// Il prossimo comando può partire a questo istante.
    Ready(Duration),
    Command,
    Data,
    Status,
    /// Il canale si è fermato: va riattivato nel controller e nel dispositivo, in tre passi, poi si legge la
    /// risposta.
    Restart(bool),
    Skip(bool),
    Clear,
}

/// Esito di [`Disk::advance`].
pub(crate) enum Flow {
    Waiting,
    /// Il disco va ripristinato e riconosciuto da capo.
    Lost(&'static str),
}

pub(crate) struct Disk {
    slot: u8,
    port: Location,
    input: Endpoint,
    output: Endpoint,
    input_ring: Ring,
    output_ring: Ring,
    /// Comando e risposta.
    messages: Registers,
    messages_address: u64,
    data: Registers,
    data_address: u64,
    task: Task,
    phase: Phase,
    command: Command,
    /// Il comando in corso chiede il motivo dell'errore precedente.
    is_explaining: bool,
    attempts: u32,
    /// Numero del comando.
    tag: u32,
    /// Lavoro atteso dal controller, suo esito e byte non trasferiti.
    work: u64,
    outcome: Option<(Outcome, u32)>,
    deadline: Duration,
    /// Byte dei dati arrivati.
    received: u32,
    /// La risposta è già stata rifiutata una volta.
    is_repeated: bool,
    sectors: u64,
    /// Settori da [`SECTOR`] byte in ognuno di quelli del disco.
    block: u32,
    /// Presente quando il disco è pronto.
    description: Option<Description>,
    is_lost: bool,
}

impl Disk {
    pub(crate) fn port(&self) -> Location {
        self.port
    }

    fn is_active(&self) -> bool {
        !self.is_lost && !matches!(self.task, Task::Idle | Task::Unusable)
    }

    fn deadline(&self) -> Option<Duration> {
        self.is_active().then_some(match self.phase {
            Phase::Ready(start) => start,
            _ => self.deadline,
        })
    }

    /// Prosegue finché non c'è qualcosa da aspettare. Un errore riguarda il controller.
    pub(crate) fn advance(&mut self, index: usize, host: &mut Host) -> Result<Flow, Error> {
        loop {
            if self.is_lost || matches!(self.task, Task::Unusable) {
                return Ok(Flow::Waiting);
            }
            if matches!(self.task, Task::Idle) {
                let Some((client, operation)) = host.disks.next_request(index) else {
                    return Ok(Flow::Waiting);
                };
                self.begin(Task::Client(client, operation), host);
            }
            let result = if let Phase::Ready(start) = self.phase {
                if nova_rt::now() < start {
                    return Ok(Flow::Waiting);
                }
                self.send_command(host);
                Ok(())
            } else if let Some((outcome, left)) = self.outcome.take() {
                self.proceed(outcome, left, host)?
            } else if nova_rt::now() >= self.deadline {
                Err("il disco non risponde")
            } else {
                return Ok(Flow::Waiting);
            };
            if let Err(reason) = result {
                self.is_lost = true;
                self.description = None;
                return Ok(Flow::Lost(reason));
            }
        }
    }

    /// Prepara il primo comando di un compito.
    fn begin(&mut self, task: Task, host: &Host) {
        self.attempts = 0;
        self.repeat(task, host, Duration::ZERO);
    }

    fn client_command(&self, is_write: bool, sector: u64, data: Data) -> Command {
        // [`Description::largest`] ne ammette pochi.
        let count = data.length / SECTOR as u32 / self.block;
        let sector = sector / u64::from(self.block);
        Command::transfer(is_write, sector, count as u16, data.length)
    }

    fn repeat(&mut self, task: Task, host: &Host, pause: Duration) {
        self.command = match task {
            Task::Idle | Task::Unusable | Task::Test => Command::test(),
            Task::Identify => Command::identify(),
            Task::Measure => Command::measure(),
            Task::MeasureLarge => Command::measure_large(),
            Task::Settings => Command::settings(),
            Task::Client(_, Operation::Flush) => Command::flush(),
            Task::Client(_, Operation::Read { sector, data }) => {
                self.client_command(false, sector, data)
            }
            Task::Client(client, Operation::Write { sector, data }) => {
                if let Some(memory) = host.disks.server.place(client) {
                    self.fill(memory, data);
                }
                self.client_command(true, sector, data)
            }
        };
        self.task = task;
        self.is_explaining = false;
        self.phase = Phase::Ready(nova_rt::now() + pause);
    }

    fn send_command(&mut self, host: &Host) {
        self.tag = self.tag.wrapping_add(1);
        self.messages
            .write_bytes(COMMAND, &self.command.encode(self.tag));
        (self.received, self.is_repeated) = (0, false);
        self.deadline = nova_rt::now() + TIMEOUT;
        self.phase = Phase::Command;
        let address = self.messages_address + COMMAND as u64;
        self.transfer(false, address, COMMAND_LENGTH as u32, host);
    }

    /// Affida al controller un trasferimento.
    fn transfer(&mut self, is_input: bool, address: u64, length: u32, host: &Host) {
        let (ring, endpoint) = if is_input {
            (&mut self.input_ring, &self.input)
        } else {
            (&mut self.output_ring, &self.output)
        };
        // SAFETY: nessun riferimento Rust indica la memoria, che si legge e si scrive solo quando nessun
        // trasferimento è in corso. Ce n'è al massimo uno per disco.
        self.work = unsafe { ring.push(Work::transfer(address, length)) };
        self.outcome = None;
        host.controller.notify(self.slot, address_of(endpoint));
    }

    fn receive_status(&mut self, host: &Host) {
        self.phase = Phase::Status;
        // La risposta precedente non deve sembrare quella nuova.
        self.messages.write_bytes(STATUS, &[0; STATUS_LENGTH]);
        let address = self.messages_address + STATUS as u64;
        self.transfer(true, address, STATUS_LENGTH as u32, host);
    }

    fn order(&mut self, host: &mut Host, command: ControllerCommand) {
        self.work = host.command(command);
        self.outcome = None;
    }

    /// Il canale si è fermato.
    fn restart(&mut self, is_input: bool, host: &mut Host) {
        self.phase = Phase::Restart(is_input);
        let endpoint = if is_input { &self.input } else { &self.output };
        let (slot, endpoint) = (self.slot, address_of(endpoint));
        self.order(host, ControllerCommand::Restart { slot, endpoint });
    }

    /// È finito il passo in corso. L'errore interno è il motivo per cui il disco va riconosciuto da capo.
    fn proceed(
        &mut self,
        outcome: Outcome,
        left: u32,
        host: &mut Host,
    ) -> Result<Result<(), &'static str>, Error> {
        const BROKEN: Result<(), &str> = Err("il disco non segue il protocollo");
        let slot = self.slot;
        match (self.phase, outcome) {
            (Phase::Command, Outcome::Done) if self.command.length() == 0 => {
                self.receive_status(host);
            }
            (Phase::Command, Outcome::Done) => {
                self.phase = Phase::Data;
                let (is_read, length) = (self.command.is_read(), self.command.length());
                self.transfer(is_read, self.data_address, length, host);
            }
            (Phase::Data, Outcome::Done | Outcome::Stalled) => {
                self.received = self.command.length().saturating_sub(left);
                if outcome == Outcome::Done {
                    self.receive_status(host);
                } else {
                    self.restart(self.command.is_read(), host);
                }
            }
            (Phase::Status, Outcome::Stalled) if !self.is_repeated => {
                self.is_repeated = true;
                self.restart(true, host);
            }
            (Phase::Status, Outcome::Done) => {
                let mut data = [0; STATUS_LENGTH];
                self.messages.read_bytes(STATUS, &mut data);
                let received = STATUS_LENGTH.saturating_sub(left as usize);
                let length = self.command.length();
                let Some(status) = Status::read(&data[..received], self.tag, length) else {
                    return Ok(BROKEN);
                };
                if let Status::Done { left } = status {
                    self.received = self.received.min(length - left);
                }
                return Ok(self.finish(status, host));
            }
            (Phase::Restart(is_input), Outcome::Done) => {
                self.phase = Phase::Skip(is_input);
                let (endpoint, ring) = self.channel(is_input);
                let (endpoint, position) = (address_of(endpoint), ring.position());
                self.order(
                    host,
                    ControllerCommand::Skip {
                        slot,
                        endpoint,
                        position,
                    },
                );
            }
            (Phase::Skip(is_input), Outcome::Done) => {
                self.phase = Phase::Clear;
                let request = ControlRequest::clear_stall(self.channel(is_input).0);
                let [_, status] = host.request(slot, request)?;
                (self.work, self.outcome) = (status, None);
            }
            (Phase::Clear, Outcome::Done) => self.receive_status(host),
            _ => return Ok(BROKEN),
        }
        Ok(Ok(()))
    }

    fn channel(&self, is_input: bool) -> (&Endpoint, &Ring) {
        if is_input {
            (&self.input, &self.input_ring)
        } else {
            (&self.output, &self.output_ring)
        }
    }

    /// Il comando è concluso.
    fn finish(&mut self, status: Status, host: &mut Host) -> Result<(), &'static str> {
        let mut buffer = [0; 192];
        let length = buffer.len().min(self.received as usize);
        let data = &mut buffer[..length];
        if self.command.is_read() {
            self.data.read_bytes(0, data);
        }
        if self.is_explaining {
            let sense = if status == Status::Failed {
                Sense::Failed
            } else {
                Sense::read(data)
            };
            return self.explain(sense, host);
        }
        if status == Status::Failed {
            self.is_explaining = true;
            self.command = Command::explain();
            self.phase = Phase::Ready(Duration::ZERO);
            return Ok(());
        }
        let port = self.port;
        match self.task {
            Task::Idle | Task::Unusable => {}
            Task::Identify if !is_disk(data) => self.refuse("non è un disco"),
            Task::Identify => self.begin(Task::Test, host),
            Task::Test => self.begin(Task::Measure, host),
            Task::Measure | Task::MeasureLarge => {
                let capacity = if matches!(self.task, Task::Measure) {
                    Capacity::read(data)
                } else {
                    Capacity::read_large(data)
                };
                match capacity {
                    Capacity::Sectors(sectors, bytes) => {
                        self.block = bytes / SECTOR as u32;
                        // La dimensione in byte sta in 64 bit.
                        self.sectors = sectors * u64::from(self.block);
                        self.begin(Task::Settings, host);
                    }
                    Capacity::Large => self.begin(Task::MeasureLarge, host),
                    Capacity::Unsupported => self.refuse("dimensione dei settori non supportata"),
                }
            }
            Task::Settings => self.complete(is_protected(data), host),
            Task::Client(client, operation) => {
                let is_done = match operation {
                    Operation::Flush => true,
                    Operation::Read { data, .. } | Operation::Write { data, .. }
                        if self.received != data.length =>
                    {
                        false
                    }
                    Operation::Write { .. } => true,
                    Operation::Read { data, .. } => {
                        if let Some(memory) = host.disks.server.place(client) {
                            self.empty(memory, data);
                        }
                        true
                    }
                };
                if !is_done {
                    log(format_args!("USB, porta {port}: dati incompleti"));
                }
                self.answer(client, is_done, host);
            }
        }
        Ok(())
    }

    /// Decide che cosa fare dopo un errore, conoscendone il motivo.
    fn explain(&mut self, sense: Sense, host: &mut Host) -> Result<(), &'static str> {
        let is_client = matches!(self.task, Task::Client(..));
        self.attempts += 1;
        let can_repeat = self.attempts < MAX_ATTEMPTS;
        match (self.task, sense) {
            (_, Sense::Changed | Sense::Empty) if is_client => return Err("supporto cambiato"),
            (_, Sense::Empty) => self.refuse("nessun supporto inserito"),
            (_, Sense::Attention | Sense::Changed) if can_repeat => {
                self.repeat(self.task, host, Duration::ZERO);
            }
            (_, Sense::NotReady) if can_repeat => self.repeat(self.task, host, PAUSE),
            // Molti dischi non hanno queste funzioni.
            (Task::Settings, _) => self.complete(false, host),
            (Task::Client(client, Operation::Flush), Sense::Unknown) => {
                self.answer(client, true, host);
            }
            (Task::Client(client, _), _) => self.answer(client, false, host),
            _ => self.refuse("il disco non si prepara"),
        }
        Ok(())
    }

    fn refuse(&mut self, reason: &str) {
        log(format_args!("USB, porta {}: {reason}", self.port));
        self.task = Task::Unusable;
    }

    /// Il disco è pronto.
    fn complete(&mut self, read_only: bool, host: &mut Host) {
        self.task = Task::Idle;
        self.description = Some(Description {
            sectors: self.sectors,
            largest: (BUFFER / SECTOR) as u32,
            read_only,
            block: self.block,
        });
        let size = self.sectors / 2048;
        let sectors = if self.block == 1 {
            ""
        } else {
            ", settori grandi"
        };
        let suffix = if read_only { ", in sola lettura" } else { "" };
        log(format_args!(
            "USB, porta {}: disco pronto, {size} MiB{sectors}{suffix}",
            self.port
        ));
        host.disks.group.announce();
    }

    fn answer(&mut self, client: usize, is_done: bool, host: &mut Host) {
        let kind = if is_done { reply::DONE } else { reply::FAILED };
        host.disks.replies[client] = Some(kind);
        self.task = Task::Idle;
    }

    /// Copia i dati da scrivere dalla memoria del client.
    fn fill(&self, memory: &Mapping, data: Data) {
        let mut sector = [0; SECTOR];
        for start in (0..data.length as usize).step_by(SECTOR) {
            memory.read(data.offset as usize + start, &mut sector);
            self.data.write_bytes(start, &sector);
        }
    }

    /// Copia i dati letti nella memoria del client.
    fn empty(&self, memory: &Mapping, data: Data) {
        let mut sector = [0; SECTOR];
        for start in (0..data.length as usize).step_by(SECTOR) {
            self.data.read_bytes(start, &mut sector);
            memory.write(data.offset as usize + start, &sector);
        }
    }
}

pub(crate) struct Disks {
    shared: Shared,
    /// Prima pagina in `shared`.
    start: usize,
    /// Memoria dei dati, uno spazio per ogni disco.
    buffers: Shared,
    /// Inizio del primo spazio, a un indirizzo multiplo di [`BUFFER`] per il controller.
    first_buffer: usize,
    pub(crate) list: &'static mut [Option<Disk>; MAX_DISKS],
    pub(crate) server: Server<Copied>,
    group: Group,
    requests: [Option<Operation>; MAX_CLIENTS],
    /// Ultimo client servito: il turno passa al successivo.
    last: usize,
    replies: [Option<u32>; MAX_CLIENTS],
}

impl Disks {
    pub(crate) fn new(control: &Control, shared: Shared, start: usize) -> Result<Self, Error> {
        let buffers = Shared::new(control.map_memory((MAX_DISKS + 1) * BUFFER)?);
        let address = buffers.part(0, BUFFER)?.1;
        Ok(Self {
            shared,
            start,
            buffers,
            first_buffer: (address.next_multiple_of(BUFFER as u64) - address) as usize,
            list: allocate()?,
            server: Server::new(Copied),
            group: Group::default(),
            requests: [None; MAX_CLIENTS],
            last: 0,
            replies: [None; MAX_CLIENTS],
        })
    }

    /// Riserva un posto al disco di un dispositivo. Falso se non ne contiene o se i posti sono finiti.
    pub(crate) fn add(
        &mut self,
        slot: u8,
        port: Location,
        configuration: &Configuration<'_>,
    ) -> Result<bool, Error> {
        let channels = configuration.interfaces().find_map(|interface| {
            let find = |is_input| {
                let mut endpoints = interface.endpoints.into_iter().flatten();
                endpoints.find(|endpoint| {
                    endpoint.is_input == is_input && endpoint.transfer == Transfer::Bulk
                })
            };
            let channels = find(true).zip(find(false));
            channels.filter(|_| interface.class == CLASS)
        });
        let index = self.list.iter().position(Option::is_none);
        let (Some((input, output)), Some(index)) = (channels, index) else {
            return Ok(false);
        };
        let (messages, messages_address) = self.shared.page(self.start + index)?;
        let page = (self.start + index) * PAGE;
        let (input_ring, input_address) = self.shared.part(page, RING)?;
        let (output_ring, output_address) = self.shared.part(page + RING, RING)?;
        let buffer = self.first_buffer + index * BUFFER;
        let (data, data_address) = self.buffers.part(buffer, BUFFER)?;
        self.list[index] = Some(Disk {
            slot,
            port,
            input,
            output,
            input_ring: Ring::new(input_ring, input_address),
            output_ring: Ring::new(output_ring, output_address),
            messages,
            messages_address,
            data,
            data_address,
            task: Task::Unusable,
            phase: Phase::Ready(Duration::ZERO),
            command: Command::identify(),
            is_explaining: false,
            attempts: 0,
            tag: 0,
            work: 0,
            outcome: None,
            deadline: Duration::ZERO,
            received: 0,
            is_repeated: false,
            sectors: 0,
            block: 1,
            description: None,
            is_lost: false,
        });
        Ok(true)
    }

    fn disk(&mut self, slot: u8) -> Option<&mut Disk> {
        let mut disks = self.list.iter_mut().flatten();
        disks.find(|disk| disk.slot == slot)
    }

    /// Canali del disco di un dispositivo, da descrivere al controller.
    pub(crate) fn endpoints(&self, slot: u8) -> impl Iterator<Item = (Endpoint, &Ring)> {
        let disks = self.list.iter().flatten();
        let mut disks = disks.filter(move |disk| disk.slot == slot);
        let channels = disks.next().map(|disk| {
            [
                (disk.input, &disk.input_ring),
                (disk.output, &disk.output_ring),
            ]
        });
        channels.into_iter().flatten()
    }

    /// Il dispositivo è attivo: comincia a riconoscere il disco. Falso se non ne contiene.
    pub(crate) fn start(&mut self, slot: u8) -> bool {
        let Some(disk) = self.disk(slot) else {
            return false;
        };
        (disk.task, disk.phase) = (Task::Identify, Phase::Ready(Duration::ZERO));
        true
    }

    /// Il dispositivo non c'è più, e il controller non ne usa la memoria.
    pub(crate) fn remove(&mut self, slot: u8) {
        for index in 0..MAX_DISKS {
            let place = &mut self.list[index];
            if place.take_if(|disk| disk.slot == slot).is_none() {
                continue;
            }
            for client in self.group.remove(index) {
                (self.requests[client], self.replies[client]) = (None, None);
            }
        }
    }

    pub(crate) fn command_done(&mut self, work: u64, outcome: Outcome) {
        let is_waiting = |disk: &&mut Disk| {
            disk.work == work && matches!(disk.phase, Phase::Restart(_) | Phase::Skip(_))
        };
        if let Some(disk) = self.list.iter_mut().flatten().find(is_waiting) {
            disk.outcome = Some((outcome, 0));
        }
    }

    /// Vero se il trasferimento riguarda un disco.
    pub(crate) fn transfer_done(
        &mut self,
        slot: u8,
        work: u64,
        outcome: Outcome,
        left: u32,
    ) -> bool {
        // Un dispositivo può avere anche una tastiera.
        let is_waiting = |disk: &&mut Disk| disk.slot == slot && disk.work == work;
        let disk = self.list.iter_mut().flatten().find(is_waiting);
        if let Some(disk) = disk {
            disk.outcome = Some((outcome, left));
            return true;
        }
        false
    }

    pub(crate) fn deadline(&self) -> Option<Duration> {
        let disks = self.list.iter().flatten();
        let has_action = self.replies.iter().any(Option::is_some) || self.group.has_closing();
        let now = has_action.then_some(Duration::ZERO);
        now.into_iter()
            .chain(disks.filter_map(Disk::deadline))
            .min()
    }

    /// Toglie la prossima richiesta per un disco, a turno tra i client.
    fn next_request(&mut self, disk: usize) -> Option<(usize, Operation)> {
        let turns = (1..=MAX_CLIENTS).map(|step| (self.last + step) % MAX_CLIENTS);
        let mut turns = turns.filter(|client| self.group.disk(*client) == Some(disk));
        let client = turns.find(|client| self.requests[*client].is_some())?;
        self.last = client;
        Some((client, self.requests[client].take()?))
    }

    pub(crate) fn next_action(&mut self) -> Option<Action> {
        if let Some(client) = self.group.next_closing() {
            return Some(Action::Close(client));
        }
        let client = self.replies.iter().position(Option::is_some)?;
        let kind = self.replies[client].take()?;
        Some(Action::Reply(client, Reply::new(kind)))
    }

    pub(crate) fn is_client(&self, client: usize) -> bool {
        self.group.disk(client).is_some()
    }

    pub(crate) fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.group.disconnect(client);
        self.server.disconnect(client)
    }

    /// Richiesta di chi usa un disco.
    pub(crate) fn handle(
        &mut self,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply, Error> {
        let (client, free) = (request.client, request.free);
        let disk = self.group.disk(client);
        let disk = disk.and_then(|index| self.list[index].as_ref());
        let Some(description) = disk.and_then(|disk| disk.description) else {
            // Il disco non c'è più e il canale sta per chiudersi.
            return Ok(Reply::new(reply::FAILED));
        };
        Ok(match self.server.handle(request, buffer, description)? {
            Step::Execute(operation) => {
                self.requests[client] = Some(operation);
                Reply::later()
            }
            Step::Reply(reply) => {
                if let (true, Some(free)) = (reply.share, free) {
                    self.group.share(client, free);
                }
                reply
            }
        })
    }

    /// Richiesta di chi cerca dischi, vedere [`nova_block::removable`].
    pub(crate) fn offer(&mut self, request: &Request) -> Reply {
        let disks = self.list.iter().enumerate();
        let ready = disks.filter_map(|(index, disk)| disk.as_ref()?.description.map(|_| index));
        self.group.offer(request, ready)
    }
}
