//! Isolamento della memoria dai dispositivi, con l'unità Intel VT-d (IOMMU).
//!
//! Quando l'unità è attiva un dispositivo raggiunge soltanto le pagine condivise dal suo driver e
//! genera soltanto gli interrupt assegnati. Tutto il resto è vietato, anche ai dispositivi che
//! nessuno usa. I formati sono in `nova-vtd`, gli invarianti in `docs/kernel/dispositivi.md`.

use alloc::sync::Arc;
use core::hint;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;

use nova_abi::CallError;
use nova_acpi::DeviceIsolation;
use nova_hal::{InterruptMessage, Lock, PAGE_SIZE};
use nova_memory::Budget;
use nova_vtd::{Domain, Fault, Features, Tables, command, invalidate, register};

use crate::device;
use crate::memory::{self, ContiguousPages, TablePages};
use crate::time;

static UNIT: Lock<Option<Unit>> = Lock::new(None);
/// Accessi rifiutati dall'avvio.
static REJECTED: AtomicUsize = AtomicUsize::new(0);

/// L'unità non ha risposto: il suo stato non è più noto.
#[derive(Debug)]
struct Unresponsive;

struct Unit {
    /// Indirizzo virtuale dei registri.
    registers: u64,
    features: Features,
    tables: TablePages,
    /// Tabella principale, con una voce per bus.
    root: u64,
    interrupts: u64,
    queue: u64,
    /// Prossimo posto libero nella coda.
    tail: u64,
    /// Parola in cui l'unità conferma i comandi eseguiti.
    status: u64,
    /// Ultimo valore atteso in `status`.
    sequence: u32,
}

/// Attiva l'isolamento, se il computer lo offre. I dispositivi devono avere già l'accesso alla
/// memoria spento.
pub(crate) fn init(isolation: Option<DeviceIsolation<'_>>) {
    let unit = isolation
        // Un dispositivo escluso resterebbe libero senza che nessuno lo sappia.
        .filter(device::are_isolated_by)
        .and_then(|isolation| Unit::new(isolation.registers));
    let Some(mut unit) = unit else {
        println!("Isolamento dei dispositivi: assente, i driver devono essere fidati");
        return;
    };
    match unit.enable() {
        Ok(()) => {
            println!(
                "Isolamento dei dispositivi: attivo, {} livelli",
                unit.features.levels
            );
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
    let mut unit = UNIT.lock();
    let Some(unit) = unit.as_mut() else {
        return;
    };
    for index in 0..unit.features.fault_count {
        let offset = unit.features.faults + index * 16;
        let low = unit.read64(offset);
        let high = unit.read64(offset + 8);
        if let Some(fault) = Fault::decode([low, high]) {
            unit.write64(offset + 8, Fault::RECORDED);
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
        }
    }
    // Ogni bit si cancella scrivendolo.
    let status = unit.read32(register::FAULT_STATUS);
    unit.write32(register::FAULT_STATUS, status);
}

impl Unit {
    /// Interrupt descritti da una pagina.
    const INTERRUPTS: u16 = 256;

    /// `None` se l'unità manca di una funzione necessaria o se la memoria non basta.
    fn new(physical: u64) -> Option<Self> {
        let registers = memory::map_device(physical, PAGE_SIZE).ok()?;
        // SAFETY: registri allineati nella pagina appena mappata, che resta tale per sempre.
        let read = |offset| unsafe { ((registers + offset) as *const u64).read_volatile() };
        let features = Features::new(
            read(register::CAPABILITY),
            read(register::EXTENDED_CAPABILITY),
        )
        .filter(|features| features.faults + features.fault_count * 16 <= PAGE_SIZE)?;
        let mut tables = TablePages::new(None, features.needs_flush);
        Some(Self {
            registers,
            features,
            root: tables.allocate()?,
            interrupts: tables.allocate()?,
            queue: tables.allocate()?,
            status: tables.allocate()?,
            tail: 0,
            sequence: 0,
            tables,
        })
    }

    fn read32(&self, offset: u64) -> u32 {
        assert!(offset < PAGE_SIZE && offset.is_multiple_of(4), "registro");
        // SAFETY: il registro sta nella pagina mappata per sempre da `new`.
        unsafe { ((self.registers + offset) as *const u32).read_volatile() }
    }

    fn write32(&mut self, offset: u64, value: u32) {
        assert!(offset < PAGE_SIZE && offset.is_multiple_of(4), "registro");
        // SAFETY: come sopra. Le tabelle indicate all'unità restano valide finché le usa.
        unsafe { ((self.registers + offset) as *mut u32).write_volatile(value) };
    }

    fn read64(&self, offset: u64) -> u64 {
        assert!(offset < PAGE_SIZE && offset.is_multiple_of(8), "registro");
        // SAFETY: come in `read32`.
        unsafe { ((self.registers + offset) as *const u64).read_volatile() }
    }

    fn write64(&mut self, offset: u64, value: u64) {
        assert!(offset < PAGE_SIZE && offset.is_multiple_of(8), "registro");
        // SAFETY: come in `write32`.
        unsafe { ((self.registers + offset) as *mut u64).write_volatile(value) };
    }

    fn enable(&mut self) -> Result<(), Unresponsive> {
        /// Dimensione della tabella: 2 elevato a questo valore più uno.
        const INTERRUPT_SIZE: u64 = Unit::INTERRUPTS.ilog2() as u64 - 1;
        // Il firmware può averla lasciata in funzione con le proprie tabelle.
        for active in [command::TRANSLATION, command::INTERRUPTS, command::QUEUE] {
            self.set(active, false)?;
        }
        self.write64(register::QUEUE_TAIL, 0);
        self.write64(register::QUEUE_ADDRESS, self.queue);
        self.set(command::QUEUE, true)?;

        self.write64(register::ROOT_TABLE, self.root);
        self.set(command::SET_ROOT_TABLE, true)?;
        self.write64(register::INTERRUPT_TABLE, self.interrupts | INTERRUPT_SIZE);
        self.set(command::SET_INTERRUPT_TABLE, true)?;
        self.invalidate()?;

        self.set(command::TRANSLATION, true)?;
        self.set(command::INTERRUPTS, true)
    }

    /// Esegue un comando e attende che abbia effetto.
    fn set(&mut self, bit: u32, enabled: bool) -> Result<(), Unresponsive> {
        let current = self.read32(register::STATUS) & command::PERSISTENT;
        let value = if enabled {
            current | bit
        } else {
            current & !bit
        };
        self.write32(register::COMMAND, value);
        wait(|| (self.read32(register::STATUS) & bit != 0) == enabled)
    }

    /// Fa scartare all'unità ogni copia delle tabelle. Al ritorno sono conclusi anche gli accessi
    /// che le usavano.
    fn invalidate(&mut self) -> Result<(), Unresponsive> {
        self.sequence = self.sequence.wrapping_add(1);
        let commands = [
            invalidate::CONTEXTS,
            invalidate::TRANSLATIONS,
            invalidate::INTERRUPTS,
            invalidate::then_write(self.sequence, self.status),
        ];
        for [low, high] in commands {
            self.tables.write(self.queue + self.tail, low);
            self.tables.write(self.queue + self.tail + 8, high);
            self.tail = (self.tail + 16) % PAGE_SIZE;
        }
        self.write64(register::QUEUE_TAIL, self.tail);
        wait(|| self.tables.read(self.status) as u32 == self.sequence)
    }

    /// Scrive una voce in modo che l'unità non ne veda mai una valida e incompleta.
    fn write_entry(&mut self, address: u64, [low, high]: [u64; 2]) {
        self.tables.write(address, 0);
        self.tables.write(address + 8, high);
        self.tables.write(address, low);
    }

    /// Indirizzo della voce di un dispositivo.
    fn context(&mut self, source: u16) -> Option<u64> {
        let root = self.root + u64::from(source >> 8) * 16;
        let mut entry = self.tables.read(root);
        if entry == 0 {
            // Resta assegnata: i bus sono pochi.
            let table = self.tables.allocate()?;
            self.write_entry(root, nova_vtd::root_entry(table));
            entry = table;
        }
        Some((entry & !(PAGE_SIZE - 1)) + u64::from(source & 0xff) * 16)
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
        if u32::from(identifier) >= unit.features.domains {
            return Err(CallError::Busy);
        }
        let context = unit.context(source).ok_or(CallError::Memory)?;
        let mut tables = TablePages::new(Some(budget), unit.features.needs_flush);
        let domain = Domain::new(
            unit.features.levels,
            unit.features.has_large_pages,
            &mut tables,
        )
        .map_err(|_| CallError::Memory)?;
        unit.write_entry(context, nova_vtd::context_entry(&domain, identifier));
        let boundary = Self {
            source,
            domain,
            tables,
        };
        // In caso di errore le tabelle restano assegnate: l'unità potrebbe usarle.
        unit.invalidate().map_err(|_| CallError::Closed)?;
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
        unit.invalidate().map_err(|_| CallError::Closed)?;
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
            .is_some_and(|unit| unit.invalidate().is_ok())
    }

    /// Toglie al dispositivo ogni accesso alla memoria, anche se ha trasferimenti in corso. Falso
    /// se l'unità non lo conferma: allora la memoria non si può riutilizzare.
    pub(crate) fn remove(mut self) -> bool {
        let removed = UNIT.lock().as_mut().is_some_and(|unit| {
            let Some(context) = unit.context(self.source) else {
                return false;
            };
            unit.write_entry(context, [0, 0]);
            unit.invalidate().is_ok()
        });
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
    let entry = number as u16;
    assert!(entry < Unit::INTERRUPTS, "interrupt inesistente");
    let controller = (direct.address >> 12) as u8;
    let values = nova_vtd::interrupt_entry(direct.value as u8, controller, source);
    unit.write_entry(unit.interrupts + u64::from(entry) * 16, values);
    unit.invalidate().map_err(|_| CallError::Closed)?;
    Ok(InterruptMessage {
        address: nova_vtd::interrupt_address(entry),
        value: 0,
    })
}

/// Rifiuta da ora l'interrupt `number`.
pub(crate) fn disconnect_interrupt(number: usize) {
    if let Some(unit) = UNIT.lock().as_mut() {
        unit.write_entry(unit.interrupts + number as u64 * 16, [0, 0]);
        // Se l'unità non risponde, l'interrupt trova comunque il posto vuoto: vedere `on_interrupt`.
        let _ = unit.invalidate();
    }
}
