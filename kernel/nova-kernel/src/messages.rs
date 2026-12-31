//! Interrupt dei dispositivi: quale controller riceve i loro messaggi.
//!
//! Su x86-64 li ricevono direttamente i processori. Su ARM64 serve un controller, descritto dal firmware insieme al numero
//! con cui riconosce ogni dispositivo. Senza, i dispositivi si vedono ma non possono inviare interrupt.

use core::mem;

use alloc::vec::Vec;

use nova_abi::CallError;
use nova_acpi::MessageUnit;
use nova_hal::{InterruptError, InterruptMessage, Lock, MAX_PROCESSORS, MessageMemory, PAGE_SIZE};
use nova_memory::Budget;

use crate::acpi::AcpiTables;
use crate::memory::{self, ContiguousPages};

/// Numero di ogni dispositivo PCI per il controller, nell'ordine dei dispositivi. Copiato perché le tabelle del firmware si
/// possono leggere solo durante l'avvio.
static ROUTES: Lock<Routes> = Lock::new(Routes::Direct);

/// Intervallo di dispositivi: primo, ultimo e numero del primo per il controller.
type Range = (u16, u16, u32);

/// Numeri con cui un'unità del computer riconosce i dispositivi PCI, diversi da quelli sul bus.
pub(crate) struct DeviceNumbers(Vec<Range>);

impl DeviceNumbers {
    /// Raccoglie in intervalli i numeri di tutti i dispositivi possibili.
    pub(crate) fn new(number: impl Fn(u16) -> Option<u32>) -> Self {
        let mut ranges: Vec<Range> = Vec::new();
        for source in 0..=u16::MAX {
            let Some(device) = number(source) else {
                continue;
            };
            match ranges.last_mut() {
                Some((first, last, start))
                    if last.checked_add(1) == Some(source)
                        && start.checked_add(u32::from(source - *first)) == Some(device) =>
                {
                    *last = source;
                }
                _ => ranges.push((source, source, device)),
            }
        }
        Self(ranges)
    }

    /// Numero del dispositivo PCI `source`.
    pub(crate) fn of(&self, source: u16) -> Option<u32> {
        let mut ranges = self.0.iter();
        let (first, _, start) =
            ranges.find(|(first, last, _)| (*first..=*last).contains(&source))?;
        Some(start + u32::from(source - first))
    }

    /// Dispositivo PCI con il numero indicato.
    pub(crate) fn source_of(&self, device: u32) -> Option<u16> {
        self.0.iter().find_map(|(first, last, start)| {
            let position = u16::try_from(device.checked_sub(*start)?).ok()?;
            (position <= last - first).then(|| first + position)
        })
    }
}

enum Routes {
    /// I messaggi arrivano ai processori.
    Direct,
    Missing,
    Unit {
        numbers: DeviceNumbers,
        /// Pagina di registri in cui i dispositivi scrivono i messaggi.
        page: u64,
    },
}

/// Prepara il controller, dove serve. Va chiamata dopo [`crate::time::init`] e prima di avviare altri processori.
pub(crate) fn init(tables: &AcpiTables<'_>) {
    if !cfg!(target_arch = "aarch64") {
        return;
    }
    let routes = match prepare(tables) {
        Ok((unit, numbers)) => {
            println!("Interrupt dei dispositivi: controller a {:#x}", unit.start);
            let page = unit.start + MessageUnit::MESSAGE_PAGE;
            Routes::Unit { numbers, page }
        }
        Err(reason) => {
            println!("Interrupt dei dispositivi NON DISPONIBILI: {reason}");
            Routes::Missing
        }
    };
    *ROUTES.lock() = routes;
}

fn prepare(tables: &AcpiTables<'_>) -> Result<(MessageUnit, DeviceNumbers), &'static str> {
    let processors = tables.processors.ok_or("processori non descritti")?;
    let routes = tables.message_routes.ok_or("percorsi non descritti")?;
    // Un solo controller: i computer con più gruppi di processori ne hanno altri, che il kernel non usa.
    let mut units = processors.message_units();
    let unit = units.next().ok_or("controller assente")?;
    let numbers = DeviceNumbers::new(|source| {
        let route = routes.route_of(source)?;
        (route.unit == unit.id).then_some(route.device)
    });

    let unsupported = |_: InterruptError| "controller non utilizzabile";
    let registers = memory::map_device(unit.start, MessageUnit::LENGTH);
    let registers = registers.map_err(|_| "registri non mappati")?;
    let count = processors.iter().count().clamp(1, MAX_PROCESSORS);
    // SAFETY: i registri sono quelli indicati dal firmware, appena mappati per sempre e senza cache.
    let length = unsafe { nova_hal::message_memory(registers, count) }.map_err(unsupported)?;
    let budget = Budget::new((length / PAGE_SIZE) as usize);
    let pages = ContiguousPages::new(length, &budget).map_err(|_| "memoria esaurita")?;
    let memory = MessageMemory {
        start: pages.kernel_address(),
        physical: pages.address(),
        length,
    };
    // Il controller può averne letto una parte anche se poi non risponde: non torna mai libera.
    mem::forget(pages);
    // SAFETY: come sopra. La memoria è azzerata, della lunghezza richiesta e da ora solo del controller; è allineata alla
    // propria lunghezza, che è almeno 64 KiB. `init` si chiama una sola volta, prima degli altri processori.
    unsafe { nova_hal::init_messages(registers, unit.start, memory) }.map_err(unsupported)?;
    Ok((unit, numbers))
}

/// Messaggio con cui il dispositivo PCI `source` genera l'interrupt `number`.
pub(crate) fn connect(number: usize, source: u16) -> Result<InterruptMessage, CallError> {
    let device = match &*ROUTES.lock() {
        Routes::Direct => Some(u32::from(source)),
        Routes::Missing => None,
        Routes::Unit { numbers, .. } => numbers.of(source),
    };
    device
        .and_then(|device| nova_hal::connect_device(number, device))
        .ok_or(CallError::Unavailable)
}

/// Pagina di registri che ogni dispositivo deve raggiungere per inviare messaggi, se passano da un controller.
pub(crate) fn page() -> Option<u64> {
    match &*ROUTES.lock() {
        Routes::Unit { page, .. } => Some(*page),
        Routes::Direct | Routes::Missing => None,
    }
}

/// Annulla [`connect`], anche se non è riuscita.
pub(crate) fn disconnect(number: usize) {
    nova_hal::disconnect_device(number);
}
