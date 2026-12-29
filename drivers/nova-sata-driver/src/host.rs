//! Controller AHCI e suoi dischi. Esegue una richiesta alla volta e ne attende la fine.

use core::time::Duration;

use nova_ahci::{Command, Controller, Identity, Kind, Outcome, PAGE, Port, REGION, Slot};
use nova_driver::Error;
use nova_registers::Registers;
use nova_rt::CallError;
use nova_rt::device::Control;
use nova_rt::ipc::{Event, wait};

/// Dischi usati insieme, al massimo.
const MAX_DISKS: usize = 6;

/// Tempo concesso al firmware per lasciare il controller, e al controller per ripristinarsi.
const FIRMWARE_TIMEOUT: Duration = Duration::from_secs(2);
const RESET_TIMEOUT: Duration = Duration::from_secs(1);
/// Tempo entro cui un disco collegato si fa notare, e in cui poi completa il collegamento.
const NOTICE: Duration = Duration::from_millis(300);
const LINK_TIMEOUT: Duration = Duration::from_secs(2);
/// Tempo concesso a tutti i dischi per avviarsi, compresi quelli meccanici.
const START_TIMEOUT: Duration = Duration::from_secs(15);

/// Tempo concesso a un comando. Se scade si recupera la porta, con i limiti che seguono: la somma resta inferiore al
/// tempo concesso dal gestore, così chi aspetta riceve un errore.
const TIMEOUT: Duration = Duration::from_secs(15);
const STOP_TIMEOUT: Duration = Duration::from_millis(500);
const READY_TIMEOUT: Duration = Duration::from_secs(6);
const IDENTIFY_TIMEOUT: Duration = Duration::from_secs(2);

const POLL: Duration = Duration::from_millis(1);
/// Un interrupt perso ritarda una richiesta, non la blocca.
const RECHECK: Duration = Duration::from_millis(100);

struct Disk {
    number: u8,
    port: Port,
    slot: Slot,
    identity: Identity,
    is_lost: bool,
}

pub(crate) struct Host {
    controller: Controller,
    interrupt: Option<Event>,
    disks: [Option<Disk>; MAX_DISKS],
}

fn unusable(error: nova_ahci::Error) -> Error {
    Error::Unusable(error.message())
}

fn log(port: u8, text: &str) {
    let _ = nova_rt::log_format(format_args!("SATA, porta {port}: {text}"));
}

/// Falso se la condizione non si è avverata in tempo.
fn wait_until(end: Duration, mut condition: impl FnMut() -> bool) -> Result<bool, Error> {
    while !condition() {
        if nova_rt::now() >= end {
            return Ok(false);
        }
        nova_rt::sleep(POLL)?;
    }
    Ok(true)
}

fn after(timeout: Duration) -> Duration {
    nova_rt::now() + timeout
}

impl Host {
    pub(crate) fn start(control: &Control) -> Result<Self, Error> {
        let (start, length) = control.map_registers(REGION)?;
        // SAFETY: i registri restano accessibili fino alla fine del programma.
        let registers = unsafe { Registers::new(start, length) };
        let controller = Controller::new(registers).map_err(unusable)?;
        controller.take();
        // Un firmware che non risponde non deve impedire l'uso dei dischi.
        let _ = wait_until(after(FIRMWARE_TIMEOUT), || controller.is_released())?;
        // Prima di concedere memoria al controller, che il kernel può non aver ripristinato.
        controller.reset();
        if !wait_until(after(RESET_TIMEOUT), || controller.is_reset())? {
            return Err(Error::TimedOut);
        }
        controller.enable();
        for (_, port) in controller.ports() {
            port.power_on();
        }
        let start = nova_rt::now();
        wait_until(start + LINK_TIMEOUT, || {
            let is_noticed = nova_rt::now() >= start + NOTICE;
            controller
                .ports()
                .all(|(_, port)| port.is_linked() || is_noticed && port.is_empty())
        })?;

        let mut host = Self {
            controller,
            interrupt: None,
            disks: [const { None }; MAX_DISKS],
        };
        // Senza dischi il controller non riceve memoria.
        let count = controller.ports().filter(|(_, port)| port.is_linked());
        let count = count.count().min(MAX_DISKS);
        if count == 0 {
            return Ok(host);
        }
        let memory = control.map_memory(count * PAGE)?;
        // SAFETY: la memoria resta accessibile fino alla fine del programma e solo i valori `Slot` la usano.
        let shared = unsafe { Registers::new(memory.start, memory.length) };
        host.interrupt = Some(control.connect_interrupt(0)?);
        let end = after(START_TIMEOUT);
        let linked = controller.ports().filter(|(_, port)| port.is_linked());
        for (index, (number, port)) in linked.enumerate() {
            let part = shared.part(index * PAGE, PAGE);
            let Some(part) = part.filter(|_| index < count) else {
                log(number, "troppi dischi");
                continue;
            };
            let slot = Slot::new(part, memory.address + (index * PAGE) as u64);
            if let Some(identity) = host.connect(number, port, slot, false, end)? {
                let size = identity.sectors / 2048;
                let _ = nova_rt::log_format(format_args!(
                    "SATA, porta {number}: disco pronto, {size} MiB"
                ));
                host.disks[index] = Some(Disk {
                    number,
                    port,
                    slot,
                    identity,
                    is_lost: false,
                });
            }
        }
        Ok(host)
    }

    pub(crate) fn capacity(&self) -> usize {
        self.disks.len()
    }

    /// Posti dei dischi utilizzabili.
    pub(crate) fn disks(&self) -> impl Iterator<Item = usize> + Clone {
        (0..MAX_DISKS).filter(|index| self.sectors(*index).is_some())
    }

    /// Settori di un disco, se è utilizzabile.
    pub(crate) fn sectors(&self, disk: usize) -> Option<u64> {
        let disk = self.disks[disk].as_ref()?;
        (!disk.is_lost).then_some(disk.identity.sectors)
    }

    /// Distingue il disco da un altro messo al suo posto, se è utilizzabile.
    pub(crate) fn mark(&self, disk: usize) -> Option<u32> {
        let disk = self.disks.get(disk)?.as_ref()?;
        (!disk.is_lost).then(|| disk.identity.mark())
    }

    /// Esegue un comando. Falso se il disco ha segnalato un errore, oppure non è più utilizzabile.
    pub(crate) fn execute(&mut self, disk: usize, command: &Command) -> Result<bool, Error> {
        let Some(disk) = self.disks[disk].as_ref().filter(|disk| !disk.is_lost) else {
            return Ok(false);
        };
        let Disk {
            number, port, slot, ..
        } = *disk;
        // Se nel frattempo è stato sostituito, il disco nuovo non deve ricevere il comando.
        if !port.is_replaced() && self.run(number, port, slot, command, TIMEOUT)? {
            return Ok(true);
        }
        if !self.recover(disk)? {
            log(number, "disco perso");
            let lost = self.disks.iter_mut().flatten();
            for disk in lost.filter(|disk| disk.number == number) {
                disk.is_lost = true;
            }
        }
        Ok(false)
    }

    /// Dopo un errore rende di nuovo utilizzabile la porta. Falso se non risponde o se il disco è un altro.
    fn recover(&self, disk: &Disk) -> Result<bool, Error> {
        stop(disk.port)?;
        // Un settore illeggibile non richiede di ripristinare il disco, che può durare secondi.
        let is_intact = !disk.port.is_replaced() && !disk.port.is_busy();
        if is_intact {
            let [commands, received] = disk.slot.addresses();
            disk.port.receive(commands, received);
            if !disk.port.clear() {
                disk.port.start();
                return Ok(true);
            }
            stop(disk.port)?;
        }
        disk.port.start_link_reset();
        nova_rt::sleep(2 * POLL)?;
        disk.port.finish_link_reset();
        if !wait_until(after(LINK_TIMEOUT), || disk.port.is_linked())? {
            return Ok(false);
        }
        let end = after(READY_TIMEOUT);
        let found = self.connect(disk.number, disk.port, disk.slot, true, end)?;
        Ok(found == Some(disk.identity))
    }

    /// Riconosce il dispositivo collegato a una porta ferma. `None` se non è un disco utilizzabile.
    fn connect(
        &self,
        number: u8,
        port: Port,
        slot: Slot,
        is_known: bool,
        end: Duration,
    ) -> Result<Option<Identity>, Error> {
        let [commands, received] = slot.addresses();
        port.receive(commands, received);
        port.clear();
        let is_ready = wait_until(end, || !port.is_busy())?;
        let reason = if !is_ready {
            "il disco non si avvia"
        } else if port.kind() == Kind::Other {
            "non è un disco"
        } else {
            port.clear();
            port.start();
            if self.run(number, port, slot, &Command::Identify, IDENTIFY_TIMEOUT)? {
                match Identity::read(&slot.identity()) {
                    Ok(identity) => return Ok(Some(identity)),
                    Err(error) => error.message(),
                }
            } else {
                "il disco non si descrive"
            }
        };
        if !is_known {
            log(number, reason);
        }
        stop(port)?;
        Ok(None)
    }

    /// Esegue un comando e ne attende la fine. Se è falso la porta va recuperata.
    fn run(
        &self,
        number: u8,
        port: Port,
        slot: Slot,
        command: &Command,
        timeout: Duration,
    ) -> Result<bool, Error> {
        let Some(interrupt) = &self.interrupt else {
            return Ok(false);
        };
        slot.prepare(command);
        // SAFETY: nessun riferimento Rust indica mai la memoria usata, qui o nei client. Se il comando non si conclude
        // si attende che la porta sia ferma; se non si ferma il driver termina, e il kernel toglie al controller
        // l'accesso alla memoria prima di liberarla.
        unsafe { port.issue() };
        let end = after(timeout);
        loop {
            let outcome = port.outcome();
            self.controller.acknowledge(number);
            match outcome {
                Outcome::Done => return Ok(slot.is_complete(command)),
                Outcome::Failed => return Ok(false),
                Outcome::Pending => {}
            }
            let left = end.saturating_sub(nova_rt::now());
            if left.is_zero() {
                log(number, "il disco non risponde");
                return Ok(false);
            }
            match wait(&[&interrupt.0], Some(left.min(RECHECK))) {
                Ok(_) | Err(CallError::TimedOut) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
}

impl Drop for Host {
    /// Ferma i dischi, perché il kernel può non saper ripristinare il controller.
    fn drop(&mut self) {
        for disk in self.disks.iter().flatten() {
            let _ = stop(disk.port);
        }
    }
}

/// Ferma una porta. Da allora non usa più la memoria.
fn stop(port: Port) -> Result<(), Error> {
    port.stop();
    let is_stopped = wait_until(after(STOP_TIMEOUT), || port.is_stopped())?;
    if is_stopped {
        port.stop_receiving();
        if wait_until(after(STOP_TIMEOUT), || port.is_silent())? {
            return Ok(());
        }
    }
    Err(Error::Unusable("una porta SATA non si ferma"))
}
