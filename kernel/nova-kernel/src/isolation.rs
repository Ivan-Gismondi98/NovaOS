//! Isolamento della memoria dai dispositivi, con l'unità del computer (IOMMU): Intel VT-d, AMD-Vi
//! o Arm SMMUv3.
//!
//! Quando l'unità è attiva un dispositivo raggiunge soltanto le pagine condivise dal suo driver e
//! genera soltanto gli interrupt assegnati. Tutto il resto è vietato, anche ai dispositivi che
//! nessuno usa. I formati sono in `nova-iommu`, gli invarianti in `docs/kernel/dispositivi.md`.

mod amd;
mod intel;
mod smmu;

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::hint;
use core::ops::Range;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;

use nova_abi::CallError;
use nova_acpi::{DeviceIsolation, MessageRoutes, Vendor};
use nova_boot_protocol::{BootInfo, RegionKind};
use nova_hal::{InterruptMessage, Lock};
use nova_iommu::{Domain, Fault, Format};
use nova_memory::Budget;

use crate::acpi::AcpiTables;
use crate::device::{self, Route};
use crate::memory::{self, ContiguousPages, MemoryError, TablePages};
use crate::messages::{self, DeviceNumbers};
use crate::time;

static UNITS: Lock<Option<Units>> = Lock::new(None);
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
    /// Pagina di registri che ogni dispositivo raggiunge per inviare interrupt, se per l'unità sono scritture come le
    /// altre.
    messages: Option<u64>,
}

/// Ciò che cambia da un produttore all'altro. I dispositivi si indicano con `source`, il loro numero sul bus, e i
/// domini con `identifier`.
trait Unit: Send {
    fn layout(&self) -> Layout;

    /// Attiva l'unità: da ora i dispositivi raggiungono solo la memoria dei domini collegati.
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

/// Unità del computer. Ogni dispositivo dipende da una sola.
struct Units {
    list: Vec<Box<dyn Unit>>,
    /// Numero di ogni dispositivo e posizione della sua unità.
    owners: Vec<(u16, usize)>,
}

impl Units {
    /// Prepara le unità senza attivarle. `None` se una manca di una funzione necessaria, se un dispositivo resterebbe
    /// libero o se la memoria non basta.
    fn new(isolation: &DeviceIsolation<'_>, info: &BootInfo<'_>) -> Option<Self> {
        let (routes, bridges) = device::routes();
        let secondary = |bridge| {
            let mut bridges = bridges.iter();
            bridges.find_map(|(address, bus)| (*address == bridge).then_some(*bus))
        };
        let mut owners = Vec::new();
        for route in &routes {
            match isolation.unit_of(&route.path, secondary) {
                Some(unit) => owners.push((route.source, unit)),
                // Non accede alla memoria di sua iniziativa: perde soltanto gli interrupt.
                None if route.is_bridge => {}
                None => return None,
            }
        }
        let list = isolation.registers().map(|physical| {
            let unit: Box<dyn Unit> = match isolation.vendor {
                Vendor::Intel => Box::new(intel::Vtd::new(physical)?),
                Vendor::Amd => Box::new(amd::AmdVi::new(physical)?),
            };
            Some(unit)
        });
        let mut units = Self {
            list: list.collect::<Option<_>>()?,
            owners,
        };
        // Gli altri dispositivi sono fermi, e i loro driver condividono la memoria che serve.
        for route in routes.iter().filter(|route| route.is_running) {
            let areas = isolation.reserved_for(&route.path, secondary);
            units.keep_reserved(route, areas, info)?;
        }
        Some(units)
    }

    /// Come [`Self::new`], per le unità descritte insieme agli interrupt: quelle dei computer ARM64.
    fn from_routes(routes: &MessageRoutes<'_>) -> Option<Self> {
        if routes.has_reserved_memory() {
            println!("  aree riservate dal firmware non gestite");
            return None;
        }
        let mut found: Vec<u64> = Vec::new();
        let mut owners = Vec::new();
        for route in &device::routes().0 {
            let Some(unit) = routes.isolation_of(route.source) else {
                if route.is_bridge {
                    continue;
                }
                return None;
            };
            let mut known = found.iter();
            let index = known.position(|registers| *registers == unit.registers);
            owners.push((route.source, index.unwrap_or(found.len())));
            if index.is_none() {
                found.push(unit.registers);
            }
        }
        let list = found.iter().map(|registers| {
            let numbers = DeviceNumbers::new(|source| {
                let route = routes.isolation_of(source)?;
                (route.registers == *registers).then_some(route.device)
            });
            let unit: Box<dyn Unit> = Box::new(smmu::Smmu::new(*registers, numbers)?);
            Some(unit)
        });
        let list: Vec<_> = list.collect::<Option<_>>()?;
        (!list.is_empty()).then_some(Self { list, owners })
    }

    /// Lascia al dispositivo le aree che il firmware gli ha riservato, finché non lo usa un driver. Non viene mai
    /// concessa memoria del kernel o dei programmi, anche se il firmware la indica.
    fn keep_reserved(
        &mut self,
        route: &Route,
        areas: impl Iterator<Item = Range<u64>>,
        info: &BootInfo<'_>,
    ) -> Option<()> {
        let unit = self.of(route.source)?;
        let layout = unit.layout();
        let mut reserved = None;
        for area in areas {
            let Range { start, end } = area;
            if is_in_use(info, &area) {
                println!("  area riservata {start:#x}-{end:#x} rifiutata: è memoria in uso");
                continue;
            }
            println!("  area riservata {start:#x}-{end:#x}");
            let (domain, tables) = match &mut reserved {
                Some(reserved) => reserved,
                None => reserved.insert(layout.domain(route.identifier, None).ok()?),
            };
            domain.allow(start, end - start, true, tables).ok()?;
        }
        if let Some((domain, _)) = reserved {
            // Le sue tabelle restano assegnate per sempre: sono poche pagine.
            unit.attach(route.source, route.identifier, &domain)?;
        }
        Some(())
    }

    /// Unità del dispositivo `source`.
    fn of(&mut self, source: u16) -> Option<&mut dyn Unit> {
        let mut owners = self.owners.iter();
        let index = owners.find_map(|(owned, unit)| (*owned == source).then_some(*unit))?;
        Some(self.list.get_mut(index)?.as_mut())
    }
}

/// Indica se una parte dell'area contiene dati del kernel, dei programmi o del firmware che il kernel legge.
fn is_in_use(info: &BootInfo<'_>, area: &Range<u64>) -> bool {
    info.memory().iter().any(|region| {
        let (start, end) = (region.range.start(), region.range.end());
        let is_free = matches!(
            region.kind,
            RegionKind::Reserved | RegionKind::AcpiNvs | RegionKind::Framebuffer
        );
        !is_free && start < area.end && area.start < end
    })
}

impl Layout {
    /// Dominio ancora vuoto, con la memoria per le sue tabelle.
    fn domain(
        self,
        identifier: u16,
        budget: Option<Arc<Budget>>,
    ) -> Result<(Domain, TablePages), CallError> {
        if u32::from(identifier) >= self.domains {
            return Err(CallError::Busy);
        }
        let mut tables = TablePages::new(budget, self.needs_flush);
        let domain = Domain::new(self.format, self.levels, self.has_large_pages, &mut tables)
            .map_err(|_| CallError::Memory)?;
        if let Some(page) = self.messages
            && domain.allow_registers(page, &mut tables).is_err()
        {
            domain.destroy(&mut tables);
            return Err(CallError::Memory);
        }
        Ok((domain, tables))
    }
}

/// Esegue `operation` con l'unità del dispositivo, o restituisce `None` se l'isolamento è spento.
fn with_unit<T>(source: u16, operation: impl FnOnce(&mut dyn Unit) -> T) -> Option<T> {
    UNITS.lock().as_mut()?.of(source).map(operation)
}

/// Affida il dispositivo `source`, appena collegato, all'unità del collegamento `bridge` che lo precede. Falso se
/// resterebbe libero di raggiungere tutta la memoria.
pub(crate) fn add_device(source: u16, bridge: u16) -> bool {
    let mut units = UNITS.lock();
    let Some(units) = units.as_mut() else {
        // Senza isolamento è così per tutti.
        return true;
    };
    let mut owners = units.owners.iter();
    let unit = owners.find_map(|(owned, unit)| (*owned == bridge).then_some(*unit));
    if let Some(unit) = unit {
        units.owners.push((source, unit));
    }
    unit.is_some()
}

/// Dimentica un dispositivo tolto, che nessuno usa più.
pub(crate) fn remove_device(source: u16) {
    if let Some(units) = UNITS.lock().as_mut() {
        units.owners.retain(|(owned, _)| *owned != source);
    }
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

/// Attiva l'isolamento, se il computer lo offre per tutti i dispositivi. Uno escluso resterebbe libero senza che
/// nessuno lo sappia. L'accesso alla memoria deve essere già spento, tranne che per le schede grafiche.
pub(crate) fn init(tables: &AcpiTables<'_>, info: &BootInfo<'_>) {
    let units = match (&tables.isolation, &tables.message_routes) {
        (Some(isolation), _) => Units::new(isolation, info),
        (None, Some(routes)) => Units::from_routes(routes),
        (None, None) => None,
    };
    let Some(mut units) = units else {
        println!("Isolamento dei dispositivi: assente, i driver devono essere fidati");
        return;
    };
    for unit in &mut units.list {
        // Proseguire lascerebbe i dispositivi in uno stato intermedio non verificabile.
        let Ok(()) = unit.enable() else {
            panic!("isolamento dei dispositivi non attivato");
        };
        let Layout { format, levels, .. } = unit.layout();
        println!("Isolamento dei dispositivi: attivo, {format:?}, {levels} livelli");
    }
    *UNITS.lock() = Some(units);
}

/// Riattiva le unità dopo la sospensione del computer, che le spegne. Le tabelle sono rimaste in memoria.
///
/// # Panics
///
/// Se un'unità non risponde: i dispositivi raggiungerebbero tutta la memoria.
pub(crate) fn resume() {
    for unit in UNITS.lock().iter_mut().flat_map(|units| &mut units.list) {
        assert!(unit.enable().is_ok(), "isolamento non riattivato");
    }
}

pub(crate) fn is_active() -> bool {
    UNITS.lock().is_some()
}

/// Accessi alla memoria rifiutati dall'avvio.
pub(crate) fn rejected() -> usize {
    REJECTED.load(Ordering::Relaxed)
}

/// Segnala gli accessi rifiutati dopo l'ultima chiamata. Ne può mancare una parte: l'unità ne
/// conserva pochi.
pub(crate) fn report_rejected() {
    let mut units = UNITS.lock();
    for unit in units.iter_mut().flat_map(|units| &mut units.list) {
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
        let mut units = UNITS.lock();
        let units = units.as_mut().ok_or(CallError::Closed)?;
        let unit = units.of(source).ok_or(CallError::Closed)?;
        let (domain, mut tables) = unit.layout().domain(identifier, Some(budget))?;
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
        if !self.invalidate() {
            return Err(CallError::Closed);
        }
        result.map_err(|_| CallError::Memory)
    }

    /// Falso se l'unità non lo conferma.
    fn invalidate(&self) -> bool {
        let invalidate = |unit: &mut dyn Unit| unit.invalidate(self.source, self.identifier);
        with_unit(self.source, invalidate).is_some_and(|result| result.is_ok())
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
        self.invalidate()
    }

    /// Toglie al dispositivo ogni accesso alla memoria, anche se ha trasferimenti in corso. Falso
    /// se l'unità non lo conferma: allora la memoria non si può riutilizzare.
    pub(crate) fn remove(mut self) -> bool {
        let detach = |unit: &mut dyn Unit| unit.detach(self.source, self.identifier);
        let removed = with_unit(self.source, detach).is_some_and(|result| result.is_ok());
        if removed {
            self.domain.destroy(&mut self.tables);
        }
        removed
    }
}

/// Messaggio con cui il dispositivo `source` genera l'interrupt `number`. Con l'isolamento attivo lo
/// stesso messaggio inviato da un altro dispositivo viene rifiutato.
pub(crate) fn connect_interrupt(number: usize, source: u16) -> Result<InterruptMessage, CallError> {
    let direct = messages::connect(number, source)?;
    let connect = |unit: &mut dyn Unit| unit.connect(interrupt(number), source, direct);
    with_unit(source, connect).unwrap_or(Ok(direct))
}

/// Rifiuta da ora l'interrupt `number` del dispositivo `source`.
pub(crate) fn disconnect_interrupt(number: usize, source: u16) {
    // Se l'unità non risponde, l'interrupt trova comunque il posto vuoto: vedere `on_interrupt`.
    with_unit(source, |unit| unit.disconnect(interrupt(number)));
    messages::disconnect(number);
}

fn interrupt(number: usize) -> u16 {
    assert!(number < INTERRUPTS, "interrupt inesistente");
    number as u16
}
