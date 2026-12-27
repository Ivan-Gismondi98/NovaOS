//! Disco NVMe, con un solo spazio di dati e una richiesta alla volta.

use core::time::Duration;

use nova_block::{Description, SECTOR};
use nova_driver::Error;
use nova_nvme::{
    Command, Controller, ControllerData, INTERFACE, Namespace, PAGE, Queue, first_namespace,
    list_entries,
};
use nova_registers::Registers;
use nova_rt::CallError;
use nova_rt::device::Control;
use nova_rt::ipc::{Event, wait};

use crate::{Data, Operation, TIMEOUT};

/// Attesa tra due letture dello stato, quando il disco non può inviare un interrupt.
const POLL: Duration = Duration::from_millis(1);
/// Tempo concesso allo spegnimento, inferiore a quello che il gestore dà ai driver per chiudersi.
const CLOSE_TIMEOUT: Duration = Duration::from_millis(500);

/// Pagine del driver condivise con il disco: due code di amministrazione, due per i dati, una pagina per le
/// descrizioni e per gli elenchi.
const ADMIN_SUBMISSIONS: usize = 0;
const ADMIN_COMPLETIONS: usize = 1;
const SUBMISSIONS: usize = 2;
const COMPLETIONS: usize = 3;
const SCRATCH: usize = 4;
const PAGES: usize = 5;

/// Numero della coda dei dati.
const DATA_QUEUE: u16 = 1;

pub(crate) struct NvmeDisk {
    controller: Controller,
    queue: Queue,
    interrupt: Event,
    namespace: u32,
    has_cache: bool,
    /// Settori da [`SECTOR`] byte in ognuno di quelli del disco.
    block: u32,
    scratch: Registers,
    /// Indirizzo di `scratch` per il disco.
    scratch_address: u64,
}

fn unusable(error: nova_nvme::Error) -> Error {
    Error::Unusable(error.message())
}

impl NvmeDisk {
    pub(crate) fn start(control: &Control) -> Result<(Self, Description), Error> {
        if control.read_configuration(8)? >> 8 & 0xff != u32::from(INTERFACE) {
            return Err(Error::Unusable("disco con un'interfaccia diversa da NVMe"));
        }
        let (start, length) = control.map_registers(0)?;
        // SAFETY: i registri restano accessibili fino alla fine del programma.
        let registers = unsafe { Registers::new(start, length) };
        let controller = Controller::new(registers).map_err(unusable)?;

        let memory = control.map_memory(PAGES * PAGE)?;
        // SAFETY: la memoria resta accessibile fino alla fine del programma e solo questo modulo la usa.
        let shared = unsafe { Registers::new(memory.start, memory.length) };
        let page = |index: usize| {
            shared
                .part(index * PAGE, PAGE)
                .ok_or(Error::Unusable("memoria del driver troppo piccola"))
        };
        let address = |index: usize| memory.address + (index * PAGE) as u64;
        // Tutte le code usano lo stesso interrupt, l'unico che ogni disco possiede di sicuro.
        let interrupt = control.connect_interrupt(0)?;

        controller.disable();
        wait_until(&controller, false)?;
        controller.enable(address(ADMIN_SUBMISSIONS), address(ADMIN_COMPLETIONS));
        wait_until(&controller, true)?;

        let mut admin = Queue::new(
            &controller,
            0,
            page(ADMIN_SUBMISSIONS)?,
            page(ADMIN_COMPLETIONS)?,
        );
        let mut ask = |command| match run(&mut admin, &interrupt, &command)? {
            true => Ok(()),
            false => Err(Error::Unusable("il disco NVMe rifiuta la preparazione")),
        };
        let scratch = page(SCRATCH)?;
        let scratch_address = address(SCRATCH);
        ask(Command::identify_controller(scratch_address))?;
        let data = ControllerData::read(&scratch);
        ask(Command::list_namespaces(scratch_address))?;
        let namespace = first_namespace(&scratch).map_err(unusable)?;
        ask(Command::identify_namespace(namespace, scratch_address))?;
        let Namespace {
            sectors,
            sector_bytes,
            read_only,
        } = Namespace::read(&scratch).map_err(unusable)?;
        let block = sector_bytes / SECTOR as u32;
        ask(Command::request_queues())?;
        ask(Command::create_completions(
            DATA_QUEUE,
            address(COMPLETIONS),
        ))?;
        ask(Command::create_submissions(
            DATA_QUEUE,
            address(SUBMISSIONS),
        ))?;

        let queue = Queue::new(
            &controller,
            DATA_QUEUE,
            page(SUBMISSIONS)?,
            page(COMPLETIONS)?,
        );
        let disk = Self {
            controller,
            queue,
            interrupt,
            namespace,
            has_cache: data.has_cache,
            block,
            scratch,
            scratch_address,
        };
        let description = Description {
            sectors: sectors.saturating_mul(block.into()),
            largest: data.largest / SECTOR as u32,
            read_only,
            block,
        };
        Ok((disk, description))
    }

    /// Esegue un'operazione e ne attende la fine. Falso se il disco ha segnalato un errore.
    pub(crate) fn execute(&mut self, operation: Operation) -> Result<bool, Error> {
        let command = match operation {
            Operation::Read { sector, data } => self.transfer(false, sector, data),
            Operation::Write { sector, data } => self.transfer(true, sector, data),
            // Senza una memoria temporanea ogni scrittura conclusa è già permanente.
            Operation::Flush if !self.has_cache => return Ok(true),
            Operation::Flush => Command::flush(self.namespace),
        };
        run(&mut self.queue, &self.interrupt, &command)
    }

    fn transfer(&self, is_write: bool, sector: u64, data: Data) -> Command {
        for (index, page) in list_entries(data.address, data.length).enumerate() {
            self.scratch.write_u64(8 * index, page);
        }
        Command::transfer(
            self.namespace,
            is_write,
            sector / u64::from(self.block),
            data.length / SECTOR as u32 / self.block,
            (data.address, data.length),
            self.scratch_address,
        )
    }
}

impl Drop for NvmeDisk {
    /// Lascia il disco in ordine. Se il driver viene fermato a forza non succede, ma ciò che era stato reso
    /// permanente resta tale.
    fn drop(&mut self) {
        self.controller.shut_down();
        let end = nova_rt::now() + CLOSE_TIMEOUT;
        while !self.controller.is_shut_down() && nova_rt::now() < end {
            let _ = nova_rt::sleep(POLL);
        }
    }
}

/// Attende che il controller sia attivo, oppure fermo.
fn wait_until(controller: &Controller, ready: bool) -> Result<(), Error> {
    let limit = Duration::from_millis(controller.timeout().into()).min(TIMEOUT);
    let end = nova_rt::now() + limit;
    loop {
        match controller.is_ready() {
            Ok(state) if state == ready => return Ok(()),
            // Fermandolo si esce anche da un errore precedente.
            Err(error) if ready => return Err(unusable(error)),
            _ if nova_rt::now() >= end => return Err(Error::TimedOut),
            _ => nova_rt::sleep(POLL)?,
        }
    }
}

/// Esegue una richiesta e ne attende la fine. Falso se il disco ha segnalato un errore.
fn run(queue: &mut Queue, interrupt: &Event, command: &Command) -> Result<bool, Error> {
    // SAFETY: nessun riferimento Rust indica mai la memoria usata, qui o nei client. Se la risposta non
    // arriva il driver termina e il kernel ripristina il disco prima di liberarla.
    if !unsafe { queue.submit(command) } {
        return Err(Error::Unusable("richiesta NVMe ancora in corso"));
    }
    let end = nova_rt::now() + TIMEOUT;
    loop {
        if let Some(completion) = queue.complete().map_err(unusable)? {
            return Ok(completion.status == 0);
        }
        let left = end.saturating_sub(nova_rt::now());
        // Un interrupt può arrivare anche per una risposta già letta.
        match wait(&[&interrupt.0], Some(left)) {
            Ok(_) => {}
            Err(CallError::TimedOut) => return Err(Error::TimedOut),
            Err(error) => return Err(error.into()),
        }
    }
}
