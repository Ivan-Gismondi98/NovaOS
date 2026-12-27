//! Isolamento della memoria dai dispositivi, con l'unità del computer (IOMMU): Intel VT-d o AMD-Vi.
//!
//! Quando l'unità è attiva un dispositivo raggiunge soltanto le pagine condivise dal suo driver e
//! genera soltanto gli interrupt assegnati. Tutto il resto è vietato, anche ai dispositivi che
//! nessuno usa. I formati sono in `nova-iommu`, gli invarianti in `docs/kernel/dispositivi.md`.

mod amd;
mod intel;

use alloc::boxed::Box;
use alloc::sync::Arc;
use core::hint;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;

use nova_abi::CallError;
use nova_acpi::{DeviceIsolation, Vendor};
use nova_hal::{InterruptMessage, Lock};
use nova_iommu::{Domain, Fault, Format};
use nova_memory::Budget;

use crate::device;
use crate::memory::{self, ContiguousPages, MemoryError, TablePages};
use crate::time;

static UNIT: Lock<Option<Box<dyn Unit>>> = Lock::new(None);
/// Accessi rifiutati dall'avvio.
static REJECTED: AtomicUsize = AtomicUsize::new(0);

/// Interrupt che il kernel assegna ai dispositivi, al massimo.
const INTERRUPTS: usize = 256;

/// L'unità non ha risposto: il suo stato non è più noto.
#[derive(Debug)]
struct Unresponsive;

/// Come preparare le tabelle di un dispositivo.
#[derive(Clone, Copy)]
struct Layout {
    format: Format,
    levels: u32,
    has_large_pages: bool,
    /// L'unità non legge la cache del processore: le tabelle vanno scritte fino in memoria.
    needs_flush: bool,
    /// Domini utilizzabili, da zero escluso a questo valore escluso.
    domains: u32,
}

/// Ciò che cambia da un produttore all'altro. I dispositivi si indicano con `source`, il loro numero sul bus, e i
/// domini con `identifier`.
trait Unit: Send {
    fn layout(&self) -> Layout;

    /// Vieta tutto ai dispositivi e attiva l'unità.
    fn enable(&mut self) -> Result<(), Unresponsive>;

    /// Collega un dispositivo a un dominio, da [`Self::invalidate`] in poi. `None` se la memoria è esaurita: allora
    /// il dominio non è in uso.
    fn attach(&mut self, source: u16, identifier: u16, domain: &Domain) -> Option<()>;

    /// Toglie al dispositivo ogni accesso alla memoria.
    fn detach(&mut self, source: u16, identifier: u16) -> Result<(), Unresponsive>;

    /// Fa scartare all'unità ogni copia delle tabelle di un dispositivo. Al ritorno sono conclusi anche gli accessi
    /// che le usavano.
    fn invalidate(&mut self, source: u16, identifier: u16) -> Result<(), Unresponsive>;

    /// Permette al dispositivo l'interrupt descritto da `direct`, e restituisce il messaggio da usare al suo posto.
    fn connect(
        &mut self,
        number: u16,
        source: u16,
        direct: InterruptMessage,
    ) -> Result<InterruptMessage, CallError>;

    fn disconnect(&mut self, number: u16);

    /// Passa a `report` gli accessi rifiutati dopo l'ultima chiamata.
    fn take_faults(&mut self, report: &mut dyn FnMut(Fault));
}

/// Registri di un'unità.
struct Registers {
    start: u64,
    length: u64,
}

impl Registers {
    fn map(physical: u64, length: u64) -> Result<Self, MemoryError> {
        let start = memory::map_device(physical, length)?;
        Ok(Self { start, length })
    }

    fn check(&self, offset: u64, size: usize) {
        let size = size as u64;
        assert!(
            offset <= self.length - size && offset.is_multiple_of(size),
            "registro"
        );
    }

    fn read32(&self, offset: u64) -> u32 {
        self.check(offset, size_of::<u32>());
        // SAFETY: il registro, allineato, sta nelle pagine mappate per sempre da `map`.
        unsafe { ((self.start + offset) as *const u32).read_volatile() }
    }

    fn write32(&mut self, offset: u64, value: u32) {
        self.check(offset, size_of::<u32>());
        // SAFETY: come sopra. Le tabelle indicate all'unità restano valide finché le usa.
        unsafe { ((self.start + offset) as *mut u32).write_volatile(value) };
    }

    fn read64(&self, offset: u64) -> u64 {
        self.check(offset, size_of::<u64>());
        // SAFETY: come in `read32`.
        unsafe { ((self.start + offset) as *const u64).read_volatile() }
    }

    fn write64(&mut self, offset: u64, value: u64) {
        self.check(offset, size_of::<u64>());
        // SAFETY: come in `write32`.
        unsafe { ((self.start + offset) as *mut u64).write_volatile(value) };
    }
}

/// Attiva l'isolamento, se il computer lo offre. I dispositivi devono avere già l'accesso alla
/// memoria spento.
pub(crate) fn init(isolation: Option<DeviceIsolation<'_>>) {
    let unit = isolation
        // Un dispositivo escluso resterebbe libero senza che nessuno lo sappia.
        .filter(device::are_isolated_by)
        .and_then(|isolation| {
            let unit: Box<dyn Unit> = match isolation.vendor {
                Vendor::Intel => Box::new(intel::Vtd::new(isolation.registers)?),
                Vendor::Amd => Box::new(amd::AmdVi::new(isolation.registers)?),
            };
            Some(unit)
        });
    let Some(mut unit) = unit else {
        println!("Isolamento dei dispositivi: assente, i driver devono essere fidati");
        return;
    };
    match unit.enable() {
        Ok(()) => {
            let Layout { format, levels, .. } = unit.layout();
            println!("Isolamento dei dispositivi: attivo, {format:?}, {levels} livelli");
            *UNIT.lock() = Some(unit);
        }
        // Proseguire lascerebbe i dispositivi in uno stato intermedio non verificabile.
        Err(Unresponsive) => panic!("isolamento dei dispositivi non attivato"),
    }
}

pub(crate) fn is_active() -> bool {
    UNIT.lock().is_some()
}

/// Accessi alla memoria rifiutati dall'avvio.
pub(crate) fn rejected() -> usize {
    REJECTED.load(Ordering::Relaxed)
}

/// Segnala gli accessi rifiutati dopo l'ultima chiamata. Ne può mancare una parte: l'unità ne
/// conserva pochi.
pub(crate) fn report_rejected() {
    if let Some(unit) = UNIT.lock().as_mut() {
        unit.take_faults(&mut |fault| {
            REJECTED.fetch_add(1, Ordering::Relaxed);
            println!(
                "Accesso alla memoria rifiutato: dispositivo {:02x}:{:02x}.{}, indirizzo {:#x}, \
                 motivo {:#x}",
                fault.source >> 8,
                fault.source >> 3 & 31,
                fault.source & 7,
                fault.address,
                fault.reason
            );
        });
    }
}

/// Attesa breve: chi chiama tiene un blocco.
fn wait(done: impl Fn() -> bool) -> Result<(), Unresponsive> {
    const LIMIT: Duration = Duration::from_millis(50);
    let end = time::now() + LIMIT;
    while !done() {
        if time::now() > end {
            println!("Isolamento dei dispositivi: l'unità non risponde");
            return Err(Unresponsive);
        }
        hint::spin_loop();
    }
    Ok(())
}

/// Memoria raggiungibile da un dispositivo in uso.
pub(crate) struct Boundary {
    source: u16,
    identifier: u16,
    domain: Domain,
    tables: TablePages,
}

impl Boundary {
    /// Collega al dispositivo un dominio ancora vuoto. `identifier` distingue i dispositivi in uso.
    /// Le tabelle contano tra le pagine di `budget`.
    pub(crate) fn new(
        source: u16,
        identifier: u16,
        budget: Arc<Budget>,
    ) -> Result<Self, CallError> {
        let mut unit = UNIT.lock();
        let unit = unit.as_mut().ok_or(CallError::Closed)?;
        let layout = unit.layout();
        if u32::from(identifier) >= layout.domains {
            return Err(CallError::Busy);
        }
        let mut tables = TablePages::new(Some(budget), layout.needs_flush);
        let domain = Domain::new(
            layout.format,
            layout.levels,
            layout.has_large_pages,
            &mut tables,
        )
        .map_err(|_| CallError::Memory)?;
        if unit.attach(source, identifier, &domain).is_none() {
            domain.destroy(&mut tables);
            return Err(CallError::Memory);
        }
        let boundary = Self {
            source,
            identifier,
            domain,
            tables,
        };
        // In caso di errore le tabelle restano assegnate: l'unità potrebbe usarle.
        unit.invalidate(source, identifier)
            .map_err(|_| CallError::Closed)?;
        Ok(boundary)
    }

    /// Consente l'accesso a `memory`, che va conservata fino a [`Self::deny`] o [`Self::remove`]. Se le
    /// tabelle non bastano l'accesso resta vietato; con [`CallError::Closed`] non è più noto.
    pub(crate) fn allow(
        &mut self,
        memory: &[ContiguousPages],
        write: bool,
    ) -> Result<(), CallError> {
        let result = memory.iter().try_for_each(|block| {
            let (start, length) = (block.address(), block.length());
            self.domain.allow(start, length, write, &mut self.tables)
        });
        if result.is_err() {
            self.remove_access(memory);
        }
        // Alcune unità ricordano anche le voci assenti.
        let mut unit = UNIT.lock();
        let unit = unit.as_mut().ok_or(CallError::Closed)?;
        unit.invalidate(self.source, self.identifier)
            .map_err(|_| CallError::Closed)?;
        result.map_err(|_| CallError::Memory)
    }

    fn remove_access(&mut self, memory: &[ContiguousPages]) {
        for block in memory {
            self.domain
                .deny(block.address(), block.length(), &mut self.tables);
        }
    }

    /// Vieta di nuovo l'accesso a `memory`. Falso se l'unità non lo conferma: allora la memoria non
    /// si può riutilizzare.
    pub(crate) fn deny(&mut self, memory: &[ContiguousPages]) -> bool {
        self.remove_access(memory);
        UNIT.lock()
            .as_mut()
            .is_some_and(|unit| unit.invalidate(self.source, self.identifier).is_ok())
    }

    /// Toglie al dispositivo ogni accesso alla memoria, anche se ha trasferimenti in corso. Falso
    /// se l'unità non lo conferma: allora la memoria non si può riutilizzare.
    pub(crate) fn remove(mut self) -> bool {
        let removed = UNIT
            .lock()
            .as_mut()
            .is_some_and(|unit| unit.detach(self.source, self.identifier).is_ok());
        if removed {
            self.domain.destroy(&mut self.tables);
        }
        removed
    }
}

/// Messaggio con cui il dispositivo `source` genera l'interrupt `number`. Con l'isolamento attivo lo
/// stesso messaggio inviato da un altro dispositivo viene rifiutato.
pub(crate) fn connect_interrupt(number: usize, source: u16) -> Result<InterruptMessage, CallError> {
    let direct = nova_hal::device_message(number);
    let mut unit = UNIT.lock();
    let Some(unit) = unit.as_mut() else {
        return Ok(direct);
    };
    unit.connect(interrupt(number), source, direct)
}

/// Rifiuta da ora l'interrupt `number`.
pub(crate) fn disconnect_interrupt(number: usize) {
    if let Some(unit) = UNIT.lock().as_mut() {
        // Se l'unità non risponde, l'interrupt trova comunque il posto vuoto: vedere `on_interrupt`.
        unit.disconnect(interrupt(number));
    }
}

fn interrupt(number: usize) -> u16 {
    assert!(number < INTERRUPTS, "interrupt inesistente");
    number as u16
}
