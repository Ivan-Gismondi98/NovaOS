//! Dispositivi PCI: riconoscimento e uso da parte dei programmi.
//!
//! Il kernel non contiene driver. Riconosce i dispositivi, ne tiene la configurazione e concede a un
//! programma registri, interrupt e memoria condivisa, tramite [`Control`]. Quando il programma
//! termina, per qualsiasi motivo, il dispositivo torna allo stato iniziale prima che la sua memoria
//! venga riutilizzata.
//!
//! Gli invarianti sono in `docs/kernel/dispositivi.md`.

mod slots;
mod suspend;

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use core::time::Duration;
use core::{mem, slice};

use nova_abi::{CallError, ColorBits, DevicePort, KEYBOARD_CONTROLLER, PortRegister, ScreenMode};
use nova_acpi::PciConfiguration;
use nova_boot_protocol::Framebuffer;
use nova_hal::{
    Cache, DEVICE_INTERRUPTS, DevicePorts, KeyboardController, Lock, PAGE_SIZE, PciPorts,
};
use nova_memory::Budget;
use nova_pci::{
    Address, Configuration, ENTRY_MASKED, ENTRY_SIZE, FirmwareLock, Function, InterruptTable,
    Interrupts, Kind, PortRange, Region, SavedConfiguration, Slot, command,
};
use nova_speculation::{barrier, confine};

use crate::isolation::{self, Boundary};
use crate::memory::{self, ContiguousPages, UserSpace};
use crate::object::{Charge, Event, SharedMemory};
use crate::wait::Waiters;
use crate::{boot_screen, threads, time};

pub(crate) use slots::{exist as has_slots, init as init_slots, report_to, stop_reports};
pub(crate) use suspend::Suspended;

/// Interrupt dei processori e loro controller: nessun dispositivo può avere registri qui.
const PROCESSOR_AREA: Range<u64> = 0xfec0_0000..0xff00_0000;
/// Schede grafiche: il firmware può averle lasciate a mostrare l'immagine iniziale.
const DISPLAY_CLASS: u8 = 0x03;
/// Classe, sottoclasse e interfaccia dei controller USB 2.0 e 1.1 che il firmware può usare.
const EHCI: u32 = 0x0c_03_20;
const UHCI: u32 = 0x0c_03_00;

struct Devices {
    configuration: DeviceConfiguration,
    list: Vec<Arc<Device>>,
}

static DEVICES: Lock<Option<Devices>> = Lock::new(None);
/// Evento da segnalare per ogni interrupt assegnato.
static INTERRUPTS: Lock<[Option<Arc<Event>>; DEVICE_INTERRUPTS]> =
    Lock::new([const { None }; DEVICE_INTERRUPTS]);

pub(crate) struct Device {
    pub(crate) function: Function,
    /// Diverso per ogni dispositivo presente, mai zero.
    identifier: u16,
    /// Il programma iniziale ne ha ricevuto l'handle.
    announced: AtomicBool,
    /// Assente se il dispositivo non si può ripristinare senza toccare gli altri.
    saved: Option<SavedConfiguration>,
    in_use: AtomicBool,
    /// Vero se il dispositivo si trova nello stato iniziale.
    clean: AtomicBool,
    /// Vero se il dispositivo potrebbe scrivere ancora nella memoria di un programma terminato.
    lost: AtomicBool,
    /// Vero quando il dispositivo sta per essere tolto: chi lo usa deve lasciarlo.
    leaving: AtomicBool,
    /// Vero quando non è più raggiungibile. Al suo posto può comparirne un altro solo dopo la fine dell'uso.
    gone: AtomicBool,
    /// Chi attende [`Self::is_leaving`].
    waiters: Waiters,
    /// Indirizzo virtuale della tabella degli interrupt, dopo il primo uso.
    table: Lock<Option<u64>>,
    /// Immagine lasciata dal firmware, fino al primo ripristino.
    screen: Lock<Option<Framebuffer>>,
    /// Presente solo per il controller PS/2, che non è un dispositivo PCI: non ha configurazione, registri in memoria,
    /// interrupt né accesso alla RAM.
    ports: Option<KeyboardController>,
    /// Il programma che lo usa può raggiungere le porte di [`Function::ports`]. Vale solo per i controller UHCI, che non
    /// hanno altri registri: in altri dispositivi da lì si può cambiare la tabella degli interrupt.
    has_ports: bool,
}

/// Regioni di tutti i dispositivi, in memoria e con le porte.
#[derive(Clone, Copy)]
struct Occupied<'a> {
    regions: &'a [(Address, Region)],
    ports: &'a [(Address, PortRange)],
}

/// Come si raggiunge la configurazione dei dispositivi.
enum DeviceConfiguration {
    Mapped(MappedConfiguration),
    /// Nei computer senza PCI Express. Offre solo i primi 256 byte di ogni dispositivo.
    Ports(PciPorts),
}

impl Configuration for DeviceConfiguration {
    fn read(&mut self, address: Address, offset: u16) -> u32 {
        match self {
            Self::Mapped(mapped) => mapped.read(address, offset),
            Self::Ports(ports) => ports.read(address.bus, address.device, address.function, offset),
        }
    }

    fn write(&mut self, address: Address, offset: u16, value: u32) {
        match self {
            Self::Mapped(mapped) => mapped.write(address, offset, value),
            Self::Ports(ports) => {
                let Address {
                    bus,
                    device,
                    function,
                } = address;
                // SAFETY: come per la configurazione in memoria, scrive solo questo modulo.
                unsafe { ports.write(bus, device, function, offset, value) };
            }
        }
    }
}

/// Configurazione dei dispositivi, accessibile come memoria.
struct MappedConfiguration {
    area: PciConfiguration,
    /// Indirizzi virtuali dei bus già mappati.
    buses: Vec<(u8, u64)>,
}

impl MappedConfiguration {
    fn register(&mut self, address: Address, offset: u16) -> Option<*mut u32> {
        const BUS_SIZE: u64 = 1 << 20;
        let bus = address.bus;
        let start = match self.buses.iter().find(|(number, _)| *number == bus) {
            Some((_, start)) => *start,
            None if (self.area.first_bus..=self.area.last_bus).contains(&bus) => {
                let physical = self.area.base + u64::from(bus) * BUS_SIZE;
                let start = memory::map_device(physical, BUS_SIZE).ok()?;
                self.buses.push((bus, start));
                start
            }
            None => return None,
        };
        let function = u64::from(address.device & 31) << 15 | u64::from(address.function & 7) << 12;
        Some((start + function + u64::from(offset & 0xffc)) as *mut u32)
    }
}

impl Configuration for MappedConfiguration {
    fn read(&mut self, address: Address, offset: u16) -> u32 {
        match self.register(address, offset) {
            // SAFETY: `register` indica un registro di configurazione, mappato per sempre.
            Some(register) => unsafe { register.read_volatile() },
            None => u32::MAX,
        }
    }

    fn write(&mut self, address: Address, offset: u16, value: u32) {
        if let Some(register) = self.register(address, offset) {
            // SAFETY: come sopra. Solo questo modulo scrive nella configurazione e attiva il DMA
            // soltanto per i programmi autorizzati.
            unsafe { register.write_volatile(value) };
        }
    }
}

/// Riconosce i dispositivi e ferma il loro accesso alla memoria, che il firmware può aver lasciato
/// attivo.
pub(crate) fn init(area: Option<PciConfiguration>, screen: Option<Framebuffer>) {
    // SAFETY: `init` si chiama una volta sola, all'avvio.
    let ports = || unsafe { PciPorts::detect() };
    let mut configuration = if let Some(area) = area {
        DeviceConfiguration::Mapped(MappedConfiguration {
            area,
            buses: Vec::new(),
        })
    } else if let Some(ports) = ports() {
        println!("Configurazione PCI attraverso le porte");
        DeviceConfiguration::Ports(ports)
    } else {
        println!("Dispositivi PCI: configurazione non accessibile");
        return;
    };
    let mut functions = Vec::new();
    nova_pci::scan(
        &mut configuration,
        area.map_or(0, |area| area.first_bus),
        |_, function| {
            functions.push(function);
        },
    );

    println!("Dispositivi PCI: {}", functions.len());
    let regions: Vec<_> = functions
        .iter()
        .flat_map(|function| {
            let regions = function.regions.into_iter().flatten();
            regions.map(|region| (function.address, region))
        })
        .collect();
    let ports: Vec<_> = functions
        .iter()
        .flat_map(|function| {
            let ports = function.ports.into_iter().flatten();
            ports.map(|range| (function.address, range))
        })
        .collect();
    let saved: Vec<_> = functions
        .iter()
        .map(|function| SavedConfiguration::read(&mut configuration, function.address, &functions))
        .collect();
    let mut list: Vec<_> = functions
        .into_iter()
        .zip(saved)
        .zip(1..)
        .map(|((function, saved), identifier)| {
            Arc::new(Device::new(
                &mut configuration,
                function,
                saved,
                identifier,
                Occupied {
                    regions: &regions,
                    ports: &ports,
                },
                screen,
            ))
        })
        .collect();
    if let Some(ports) = KeyboardController::detect() {
        println!("Controller PS/2 presente");
        let identifier = list.len() as u16 + 1;
        list.push(Arc::new(Device::keyboard_controller(ports, identifier)));
    }
    *DEVICES.lock() = Some(Devices {
        configuration,
        list,
    });
}

/// Pagine occupate da una regione.
fn pages(region: Region) -> Range<u64> {
    let end = region.end().checked_next_multiple_of(PAGE_SIZE);
    region.start & !(PAGE_SIZE - 1)..end.unwrap_or(u64::MAX)
}

fn screen_pages(screen: &Framebuffer) -> Range<u64> {
    let range = screen.range;
    range.start() & !(PAGE_SIZE - 1)..range.end().next_multiple_of(PAGE_SIZE)
}

fn overlap(first: &Range<u64>, second: &Range<u64>) -> bool {
    first.start < second.end && second.start < first.end
}

/// Dispositivi riconosciuti, esclusi i collegamenti tra bus.
pub(crate) fn all() -> Vec<Arc<Device>> {
    let devices = DEVICES.lock();
    devices
        .iter()
        .flat_map(|devices| &devices.list)
        .filter(|device| device.function.kind == Kind::Device)
        .map(Arc::clone)
        .collect()
}

/// Posizione di un dispositivo o di un collegamento tra i bus, per trovare l'unità che lo isola.
pub(crate) struct Route {
    /// Lo identifica nei suoi accessi alla memoria.
    pub(crate) source: u16,
    pub(crate) identifier: u16,
    /// Vero se può accedere alla memoria anche senza un driver, come ha impostato il firmware.
    pub(crate) is_running: bool,
    /// Vero per i collegamenti tra bus, che possono solo inviare interrupt.
    pub(crate) is_bridge: bool,
    /// Il dispositivo e i collegamenti da cui dipende, dal più vicino.
    pub(crate) path: Vec<nova_acpi::Function>,
}

/// Posizione di ogni dispositivo, e collegamenti tra bus con il numero del bus oltre ciascuno.
pub(crate) fn routes() -> (Vec<Route>, Vec<(nova_acpi::Function, u8)>) {
    let devices = DEVICES.lock();
    let list = devices.as_ref().map_or(&[][..], |devices| &devices.list);
    let place = |address: Address| (address.bus, address.device, address.function);
    let bridges: Vec<_> = list
        .iter()
        .filter_map(|device| match device.function.kind {
            Kind::Bridge(bus) => Some((place(device.function.address), bus)),
            Kind::Device => None,
        })
        .collect();
    let on_bus = list.iter().filter(|device| device.ports.is_none());
    let routes = on_bus.map(|device| {
        let mut path = Vec::new();
        let mut current = Some(place(device.function.address));
        while let Some(function) = current {
            // Un elenco incoerente non deve bloccare l'avvio.
            if path.contains(&function) {
                break;
            }
            path.push(function);
            let mut above = bridges.iter().filter(|(_, bus)| *bus == function.0);
            current = above.next().map(|(bridge, _)| *bridge);
        }
        Route {
            source: device.source(),
            identifier: device.identifier,
            is_running: device.function.class == DISPLAY_CLASS,
            is_bridge: device.function.kind != Kind::Device,
            path,
        }
    });
    (routes.collect(), bridges)
}

fn with_configuration<T>(operation: impl FnOnce(&mut DeviceConfiguration) -> T) -> T {
    match DEVICES.lock().as_mut() {
        Some(devices) => operation(&mut devices.configuration),
        None => panic!("dispositivi non ancora riconosciuti"),
    }
}

/// Chiamata a ogni interrupt di un dispositivo. Il numero può non essere più assegnato.
pub(crate) fn on_interrupt(index: usize) {
    if let Some(Some(event)) = INTERRUPTS.lock().get(index) {
        event.signal();
    }
}

/// Attende anche se il programma corrente deve terminare.
fn pause(duration: Duration) {
    if time::sleep(duration).is_err() {
        // Nessun timer libero: si controlla l'orologio.
        let end = time::now() + duration;
        while time::now() < end {
            threads::yield_now();
        }
    }
}

impl Device {
    /// Dispositivo appena riconosciuto, a cui viene tolto l'accesso alla memoria.
    fn new(
        configuration: &mut DeviceConfiguration,
        mut function: Function,
        saved: Option<SavedConfiguration>,
        identifier: u16,
        Occupied { regions, ports }: Occupied<'_>,
        screen: Option<Framebuffer>,
    ) -> Self {
        println!(
            "  {} {:04x}:{:04x} classe {:02x}.{:02x}",
            function.address, function.vendor, function.device, function.class, function.subclass
        );
        let configuration_area = match configuration {
            DeviceConfiguration::Mapped(MappedConfiguration { area, .. }) => {
                area.base..area.base + ((u64::from(area.last_bus) + 1) << 20)
            }
            DeviceConfiguration::Ports(_) => 0..0,
        };
        for slot in &mut function.regions {
            let Some(region) = *slot else {
                continue;
            };
            let area = pages(region);
            let shared = regions.iter().any(|(address, other)| {
                *address != function.address && overlap(&area, &pages(*other))
            });
            if shared || overlap(&area, &PROCESSOR_AREA) || overlap(&area, &configuration_area) {
                println!("    regione {:#x} non utilizzabile", region.start);
                *slot = None;
            }
        }
        for slot in &mut function.ports {
            let is_shared = |range: &PortRange| {
                let mut others = ports.iter();
                others.any(|(address, other)| *address != function.address && range.overlaps(other))
            };
            *slot = slot.filter(|range| !is_shared(range));
        }
        let class = configuration.read(function.address, 8) >> 8;
        let has_ports = function.kind == Kind::Device && class == UHCI;
        if function.kind == Kind::Device && function.class != DISPLAY_CLASS {
            let address = function.address;
            nova_pci::change_command(configuration, address, command::BUS_MASTER, 0);
        }
        let usable = function.regions.into_iter().flatten().map(pages);
        let mut usable = usable.filter(|_| function.kind == Kind::Device);
        let screen = screen.filter(|screen| {
            let area = screen_pages(screen);
            usable.any(|region| region.start <= area.start && area.end <= region.end)
        });
        Self {
            has_ports,
            ..Self::with(function, saved, identifier, screen, None)
        }
    }

    fn keyboard_controller(ports: KeyboardController, identifier: u16) -> Self {
        /// Classe delle tastiere.
        const INPUT_CLASS: u8 = 0x09;
        let [vendor, device] = KEYBOARD_CONTROLLER;
        let function = Function {
            // Un bus ha 32 posti: nessun dispositivo può avere questo indirizzo.
            address: Address {
                bus: 0,
                device: 32,
                function: 0,
            },
            vendor,
            device,
            class: INPUT_CLASS,
            subclass: 0,
            kind: Kind::Device,
            regions: [None; 6],
            ports: [None; 6],
            interrupts: None,
        };
        Self::with(function, None, identifier, None, Some(ports))
    }

    fn with(
        function: Function,
        saved: Option<SavedConfiguration>,
        identifier: u16,
        screen: Option<Framebuffer>,
        ports: Option<KeyboardController>,
    ) -> Self {
        Self {
            screen: Lock::new(screen),
            ports,
            has_ports: false,
            identifier,
            announced: AtomicBool::new(false),
            saved,
            function,
            in_use: AtomicBool::new(false),
            clean: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            leaving: AtomicBool::new(false),
            gone: AtomicBool::new(false),
            waiters: Waiters::new(),
            table: Lock::new(None),
        }
    }

    /// Bus dell'alloggiamento che contiene il dispositivo, anche oltre altri collegamenti, se si può togliere a computer
    /// acceso. Zero se è fisso. Vale anche per gli alloggiamenti lasciati al firmware.
    pub(crate) fn bay(&self) -> u8 {
        let mut devices = DEVICES.lock();
        let Some(Devices {
            configuration,
            list,
        }) = devices.as_mut()
        else {
            return 0;
        };
        let mut bus = self.function.address.bus;
        // Un elenco incoerente non deve bloccare l'avvio.
        for _ in 0..list.len() {
            let mut bridges = list.iter().map(|device| &device.function);
            let Some(bridge) = bridges.find(|bridge| bridge.kind == Kind::Bridge(bus)) else {
                return 0;
            };
            if Slot::read(configuration, bridge).is_some() {
                return bus;
            }
            bus = bridge.address.bus;
        }
        0
    }

    /// Vero quando chi usa il dispositivo deve lasciarlo, perché sta per essere tolto o non c'è più.
    pub(crate) fn is_leaving(&self) -> bool {
        self.leaving.load(Ordering::SeqCst)
    }

    pub(crate) fn waiters(&self) -> &Waiters {
        &self.waiters
    }

    /// Registra che il programma iniziale lo conosce già.
    pub(crate) fn set_announced(&self) {
        self.announced.store(true, Ordering::Relaxed);
    }

    fn is_gone(&self) -> bool {
        self.gone.load(Ordering::SeqCst)
    }

    /// Identifica il dispositivo nei suoi accessi alla memoria.
    fn source(&self) -> u16 {
        let address = self.function.address;
        nova_iommu::source(address.bus, address.device, address.function)
    }

    pub(crate) fn can_reset(&self) -> bool {
        self.saved.is_some() || self.ports.is_some()
    }

    pub(crate) fn read_configuration(&self, offset: u64) -> Result<u32, CallError> {
        let offset = u16::try_from(offset)
            .ok()
            .filter(|offset| *offset < nova_pci::CONFIGURATION_SIZE && offset.is_multiple_of(4))
            .ok_or(CallError::Argument)?;
        if self.is_gone() {
            return Err(CallError::Closed);
        }
        if self.ports.is_some() {
            let function = &self.function;
            return Ok(match offset {
                0 => u32::from(function.device) << 16 | u32::from(function.vendor),
                8 => u32::from(function.class) << 24 | u32::from(function.subclass) << 16,
                _ => 0,
            });
        }
        let address = self.function.address;
        Ok(with_configuration(|configuration| {
            configuration.read(address, offset)
        }))
    }

    fn change_command(&self, clear: u16, set: u16) {
        if self.is_gone() || self.ports.is_some() {
            return;
        }
        with_configuration(|configuration| {
            nova_pci::change_command(configuration, self.function.address, clear, set);
        });
    }

    /// Toglie al firmware un controller USB 2.0, che può usare per tastiere e chiavette. La richiesta si trova nella
    /// configurazione, quindi il driver non può farla.
    fn exclude_firmware(&self) {
        /// Registro con le funzionalità, all'inizio della prima regione.
        const CAPABILITIES: u64 = 8;
        const PAUSE: Duration = Duration::from_millis(5);
        const ATTEMPTS: usize = 100;
        let address = self.function.address;
        if self.has_ports {
            return with_configuration(|configuration| {
                nova_pci::exclude_old_usb_firmware(configuration, address);
            });
        }
        let class = self.read_configuration(8).unwrap_or_default() >> 8;
        let Some(region) = self.function.regions[0]
            .filter(|region| class == EHCI && region.length >= CAPABILITIES + 4)
        else {
            return;
        };
        let area = pages(region);
        let Ok(start) = memory::map_device(area.start, area.end - area.start) else {
            return;
        };
        let register = start + (region.start - area.start) + CAPABILITIES;
        // SAFETY: il registro appartiene alla regione, appena mappata per sempre, e leggerlo non ha effetti.
        let capabilities = unsafe { (register as *const u32).read_volatile() };
        let lock = with_configuration(|configuration| {
            let lock = FirmwareLock::find(configuration, address, capabilities)?;
            lock.request(configuration, address);
            Some(lock)
        });
        let Some(lock) = lock else {
            return;
        };
        for _ in 0..ATTEMPTS {
            if with_configuration(|configuration| lock.is_free(configuration, address)) {
                break;
            }
            pause(PAUSE);
        }
        with_configuration(|configuration| lock.exclude_firmware(configuration, address));
    }

    /// La scheda potrebbe non mostrare più l'immagine del firmware.
    fn lose_screen(&self) {
        if self.screen.lock().take().is_some() {
            boot_screen::forget();
        }
    }

    /// Riporta il dispositivo allo stato iniziale, interrompendo anche i trasferimenti in corso.
    /// Falso se non è possibile. Uno che non c'è più non ha niente in corso.
    fn reset(&self) -> bool {
        const START: Duration = Duration::from_millis(2);
        const SETTLE: Duration = Duration::from_millis(100);
        const ATTEMPTS: usize = 10;
        // Il controller PS/2 non esegue trasferimenti: lo prepara il driver.
        if self.is_gone() || self.ports.is_some() {
            return true;
        }
        let Some(saved) = &self.saved else {
            return false;
        };
        self.lose_screen();
        let address = self.function.address;
        self.change_command(command::BUS_MASTER | command::MEMORY | command::PORTS, 0);
        for _ in 0..100 {
            if !with_configuration(|configuration| saved.is_busy(configuration, address)) {
                break;
            }
            pause(Duration::from_millis(1));
        }
        with_configuration(|configuration| saved.start_reset(configuration, address));
        pause(START);
        with_configuration(|configuration| saved.finish_reset(configuration));
        for _ in 0..ATTEMPTS {
            pause(SETTLE);
            if self.is_gone() {
                return true;
            }
            if with_configuration(|configuration| saved.restore(configuration, address)) {
                return true;
            }
        }
        false
    }

    /// Indirizzo virtuale di una voce della tabella degli interrupt.
    fn entry(&self, table: &InterruptTable, index: u16) -> Result<*mut u32, CallError> {
        let mut mapped = self.table.lock();
        let start = match *mapped {
            Some(start) => start,
            None => {
                let first = table.start & !(PAGE_SIZE - 1);
                let length = table.end().next_multiple_of(PAGE_SIZE) - first;
                let start = memory::map_device(first, length).map_err(|_| CallError::Memory)?;
                *mapped.insert(start + (table.start - first))
            }
        };
        Ok((start + u64::from(index) * ENTRY_SIZE) as *mut u32)
    }

    /// Scrive una voce della tabella degli interrupt: indirizzo, valore e stato.
    fn write_entry(
        &self,
        table: &InterruptTable,
        index: u16,
        values: [u32; 4],
    ) -> Result<(), CallError> {
        assert!(index < table.count, "voce inesistente");
        let entry = self.entry(table, index)?;
        // SAFETY: la voce appartiene alla tabella, che `InterruptTable` garantisce contenuta nella
        // regione del dispositivo e che nessun programma può mappare. Resta spenta finché
        // l'indirizzo non è completo.
        unsafe {
            entry.add(3).write_volatile(ENTRY_MASKED);
            for (index, value) in values.into_iter().enumerate() {
                entry.add(index).write_volatile(value);
            }
        }
        Ok(())
    }

    /// Attiva la tabella degli interrupt, se il dispositivo ne ha una, con tutte le voci spente.
    fn prepare_interrupts(&self) -> Result<(), CallError> {
        let Some(Interrupts::Table(table)) = self.function.interrupts else {
            return Ok(());
        };
        for index in 0..table.count {
            self.write_entry(&table, index, [0, 0, 0, ENTRY_MASKED])?;
        }
        with_configuration(|configuration| {
            table.set_enabled(configuration, self.function.address, true);
        });
        Ok(())
    }

    /// Fa inviare al dispositivo l'interrupt `number` per la voce indicata, che deve esistere.
    fn connect_interrupt(&self, entry: u16, number: usize) -> Result<(), CallError> {
        let interrupts = self.function.interrupts.ok_or(CallError::Argument)?;
        let message = isolation::connect_interrupt(number, self.source())?;
        match interrupts {
            Interrupts::Table(table) => {
                let [low, high] = [message.address, message.address >> 32].map(|part| part as u32);
                self.write_entry(&table, entry, [low, high, message.value, 0])
            }
            Interrupts::Single(single) => {
                let value = u16::try_from(message.value).map_err(|_| CallError::Argument)?;
                let address = self.function.address;
                let is_connected = with_configuration(|configuration| {
                    single.connect(configuration, address, message.address, value)
                });
                is_connected.then_some(()).ok_or(CallError::Argument)
            }
        }
    }
}

/// Assegna un interrupt libero, che segnalerà l'evento.
fn reserve_interrupt(event: &Arc<Event>) -> Result<usize, CallError> {
    let mut interrupts = INTERRUPTS.lock();
    let number = interrupts.iter().position(Option::is_none);
    let number = number.ok_or(CallError::Busy)?;
    interrupts[number] = Some(Arc::clone(event));
    Ok(number)
}

/// Uso esclusivo di un dispositivo da parte di un programma.
///
/// Esiste finché il programma ne ha l'handle o ne vede registri e memoria. Va eliminato da un thread,
/// senza blocchi, perché il ripristino richiede un'attesa.
pub(crate) struct Control {
    device: Arc<Device>,
    /// Il programma può far accedere il dispositivo alla memoria.
    allow_dma: bool,
    state: Lock<State>,
    _charge: Charge,
}

/// Memorie condivise sottratte per sempre, perché un dispositivo che non si ripristina potrebbe ancora scriverci.
static LOST_OBJECTS: AtomicUsize = AtomicUsize::new(0);

/// Serve alle prove, che contano gli oggetti rimasti.
pub(crate) fn lost_objects() -> usize {
    LOST_OBJECTS.load(Ordering::Relaxed)
}

/// Memoria che il dispositivo può raggiungere.
enum Buffer {
    /// Solo del suo driver.
    Own(ContiguousPages),
    Shared(Arc<SharedMemory>),
}

impl Buffer {
    fn blocks(&self) -> &[ContiguousPages] {
        match self {
            Self::Own(pages) => slice::from_ref(pages),
            Self::Shared(memory) => memory.blocks(),
        }
    }

    fn is_shared_at(&self, address: u64) -> bool {
        matches!(self, Self::Shared(_)) && self.address() == address
    }

    /// Indirizzo per il dispositivo del primo byte, che identifica la memoria.
    fn address(&self) -> u64 {
        self.blocks()[0].address()
    }
}

#[derive(Default)]
struct State {
    /// Il dispositivo può accedere alla memoria.
    active: bool,
    /// Il programma può aver modificato i registri.
    changed: bool,
    buffers: Vec<Buffer>,
    /// Limita gli accessi a `buffers`. Assente senza isolamento o finché non c'è memoria condivisa.
    boundary: Option<Boundary>,
    /// Voce della tabella del dispositivo e interrupt assegnato.
    interrupts: Vec<(u16, usize)>,
}

impl Control {
    pub(crate) fn open(
        device: &Arc<Device>,
        allow_dma: bool,
        charge: Charge,
    ) -> Result<Arc<Self>, CallError> {
        if device.lost.load(Ordering::Acquire) {
            return Err(CallError::Closed);
        }
        if device.in_use.swap(true, Ordering::SeqCst) {
            return Err(CallError::Busy);
        }
        // Dopo aver occupato il dispositivo: chi lo toglie segnala prima di controllare se è in uso.
        if device.is_leaving() {
            device.in_use.store(false, Ordering::SeqCst);
            return Err(CallError::Closed);
        }
        if suspend::is_suspending() {
            device.in_use.store(false, Ordering::SeqCst);
            return Err(CallError::Busy);
        }
        // Chi non può usare la memoria vuole l'immagine del firmware, se c'è: la scheda resta com'è.
        let keeps_screen = !allow_dma && device.screen.lock().is_some();
        if !keeps_screen {
            let is_first = !device.clean.swap(true, Ordering::Relaxed);
            if is_first {
                // Senza ripristino resta lo stato lasciato dal firmware: ci pensa il driver.
                device.reset();
            }
            let ports = if device.has_ports { command::PORTS } else { 0 };
            device.change_command(
                command::BUS_MASTER,
                command::MEMORY | command::NO_LEGACY_INTERRUPT | ports,
            );
            if is_first {
                device.exclude_firmware();
            }
        }
        Ok(Arc::new(Self {
            device: Arc::clone(device),
            allow_dma,
            state: Lock::new(State::default()),
            _charge: charge,
        }))
    }

    pub(crate) fn device(&self) -> &Device {
        &self.device
    }

    /// Mappa i registri di una regione nel programma. Restituisce indirizzo e lunghezza. Le pagine
    /// con la tabella degli interrupt restano assenti. Una regione più corta di una pagina può cominciare al suo interno: il
    /// resto non appartiene a nessun altro dispositivo, come controlla [`Device::new`].
    pub(crate) fn map_region(
        self: &Arc<Self>,
        space: &Lock<UserSpace>,
        index: u64,
    ) -> Result<(u64, u64), CallError> {
        /// Bastano ai registri; le memorie video grandi avranno un percorso proprio.
        const MAX_LENGTH: u64 = 64 * 1024 * 1024;
        let function = &self.device.function;
        let region = usize::try_from(index)
            .ok()
            .filter(|index| *index < function.regions.len())
            .and_then(|index| function.regions[confine(index, function.regions.len())])
            .filter(|region| region.length <= MAX_LENGTH)
            .ok_or(CallError::Argument)?;
        let reserved = match function.interrupts {
            Some(Interrupts::Table(table)) => pages(Region {
                start: table.start,
                length: table.end() - table.start,
            }),
            // Le impostazioni sono nella configurazione, che nessun programma può scrivere.
            Some(Interrupts::Single(_)) | None => 0..0,
        };
        self.state.lock().changed = true;
        let address = space
            .lock()
            .add_registers(self, pages(region), reserved, Cache::Device)
            .map_err(|_| CallError::Memory)?;
        Ok((address + region.start % PAGE_SIZE, region.length))
    }

    /// Porta del processore che corrisponde a un registro, se il programma può usarla.
    fn device_port(&self, number: u64) -> Result<(DevicePorts, u16, u16), CallError> {
        let function = &self.device.function;
        if !self.device.has_ports {
            return Err(CallError::Unavailable);
        }
        // SAFETY: si usano solo le porte calcolate qui sotto, della funzione concessa a questo programma.
        let ports = unsafe { DevicePorts::new() }.ok_or(CallError::Unavailable)?;
        let register = PortRegister::from_number(number).ok_or(CallError::Argument)?;
        let region = confine(register.region.into(), function.ports.len());
        let width = register.width.into();
        let port = function.ports[region]
            .and_then(|range| range.port(register.offset, width))
            .ok_or(CallError::Argument)?;
        // Un processore che anticipa le istruzioni non deve usare una porta non ancora controllata.
        barrier();
        Ok((ports, port, width))
    }

    /// Legge da una porta del controller PS/2 o di un controller UHCI.
    pub(crate) fn read_port(&self, number: u64) -> Result<u32, CallError> {
        let Some(keyboard) = self.device.ports else {
            let (ports, port, width) = self.device_port(number)?;
            return Ok(ports.read(port, width));
        };
        let port = DevicePort::from_number(number).ok_or(CallError::Argument)?;
        Ok(match port {
            DevicePort::Data => keyboard.read().into(),
            DevicePort::Command => keyboard.status().into(),
        })
    }

    /// Scrive in una porta. Il controller PS/2 accetta solo ciò che non può fermare o riavviare il computer.
    pub(crate) fn write_port(&self, number: u64, value: u32) -> Result<(), CallError> {
        let Some(keyboard) = self.device.ports else {
            let (ports, port, width) = self.device_port(number)?;
            if width < 4 && value >> (8 * width) != 0 {
                return Err(CallError::Argument);
            }
            self.state.lock().changed = true;
            ports.write(port, width, value);
            return Ok(());
        };
        let port = DevicePort::from_number(number).ok_or(CallError::Argument)?;
        let value = u8::try_from(value).map_err(|_| CallError::Argument)?;
        match port {
            DevicePort::Data => keyboard.write(value),
            DevicePort::Command if !keyboard.command(value) => return Err(CallError::Rights),
            DevicePort::Command => {}
        }
        Ok(())
    }

    /// Forma dell'immagine lasciata dal firmware.
    pub(crate) fn screen_mode(&self) -> Result<ScreenMode, CallError> {
        let screen = self.device.screen.lock().ok_or(CallError::Unavailable)?;
        Ok(ScreenMode {
            width: screen.width,
            height: screen.height,
            pitch: screen.pitch,
            colors: [screen.red, screen.green, screen.blue].map(|color| ColorBits {
                size: color.size,
                shift: color.shift,
            }),
        })
    }

    /// Rende accessibile l'immagine lasciata dal firmware. Restituisce l'indirizzo del primo punto.
    pub(crate) fn map_screen(self: &Arc<Self>, space: &Lock<UserSpace>) -> Result<u64, CallError> {
        let screen = *self.device.screen.lock();
        let screen = screen.ok_or(CallError::Unavailable)?;
        let area = screen_pages(&screen);
        let offset = screen.range.start() - area.start;
        // Il processore può unire le scritture: a differenza dei registri, contano solo i valori finali.
        let address = space
            .lock()
            .add_registers(self, area, 0..0, Cache::WriteCombining)
            .map_err(|_| CallError::Memory)?;
        boot_screen::hand_over();
        Ok(address + offset)
    }

    /// Assegna memoria condivisa con il dispositivo. Restituisce l'indirizzo per il programma e
    /// quello per il dispositivo.
    pub(crate) fn allocate(
        self: &Arc<Self>,
        space: &Lock<UserSpace>,
        length: u64,
    ) -> Result<(u64, u64), CallError> {
        const MAX_LENGTH: u64 = 4 * 1024 * 1024;
        if length == 0 || length > MAX_LENGTH || !length.is_multiple_of(PAGE_SIZE) {
            return Err(CallError::Argument);
        }
        self.activate()?;
        let budget = space.lock().budget().ok_or(CallError::Memory)?;
        let memory = ContiguousPages::new(length, &budget).map_err(|_| CallError::Memory)?;
        let physical = memory.address();
        self.share(Buffer::Own(memory), true, budget)?;
        let address = space
            .lock()
            .add_device_memory(self, physical..physical + length)
            .map_err(|_| CallError::Memory)?;
        Ok((address, physical))
    }

    /// Consente al dispositivo di raggiungere memoria condivisa, anche per scriverla con `write`.
    /// Restituisce l'indirizzo da comunicargli. Le tabelle contano tra le pagine di `budget`.
    pub(crate) fn attach(
        &self,
        memory: Arc<SharedMemory>,
        write: bool,
        budget: Arc<Budget>,
    ) -> Result<u64, CallError> {
        self.activate()?;
        let buffer = Buffer::Shared(memory);
        let address = buffer.address();
        self.share(buffer, write, budget)?;
        Ok(address)
    }

    /// Indirizzo per il dispositivo del byte `offset` della memoria condivisa che inizia a `address`.
    pub(crate) fn translate(&self, address: u64, offset: u64) -> Result<u64, CallError> {
        let state = self.state.lock();
        let mut buffers = state.buffers.iter();
        let buffer = buffers.find(|buffer| buffer.is_shared_at(address));
        let mut rest = offset;
        for block in buffer.ok_or(CallError::Argument)?.blocks() {
            if rest < block.length() {
                return Ok(block.address() + rest);
            }
            rest -= block.length();
        }
        Err(CallError::Argument)
    }

    /// Toglie al dispositivo la memoria condivisa che inizia a `address`. Senza isolamento è il driver
    /// a garantire che il dispositivo non la usi più.
    pub(crate) fn detach(&self, address: u64) -> Result<(), CallError> {
        let mut state = self.state.lock();
        let mut buffers = state.buffers.iter();
        let index = buffers.position(|buffer| buffer.is_shared_at(address));
        let buffer = state.buffers.swap_remove(index.ok_or(CallError::Argument)?);
        let removed = match &mut state.boundary {
            Some(boundary) => boundary.deny(buffer.blocks()),
            None => true,
        };
        if !removed {
            // Resta assegnata al dispositivo, che potrebbe ancora raggiungerla.
            state.buffers.push(buffer);
            return Err(CallError::Closed);
        }
        drop(state);
        drop(buffer);
        Ok(())
    }

    fn share(&self, buffer: Buffer, write: bool, budget: Arc<Budget>) -> Result<(), CallError> {
        /// L'elenco sta nella memoria del kernel, che un processo non deve poter esaurire.
        const MAX_BUFFERS: usize = 64;
        let isolated = isolation::is_active();
        let mut state = self.state.lock();
        if state.buffers.len() == MAX_BUFFERS {
            return Err(CallError::Limit);
        }
        let address = buffer.address();
        let is_known = |known: &Buffer| known.address() == address;
        if state.buffers.iter().any(is_known) {
            return Err(CallError::Busy);
        }
        if isolated {
            if state.boundary.is_none() {
                let device = &self.device;
                state.boundary = Some(Boundary::new(device.source(), device.identifier, budget)?);
            }
            let State {
                boundary, buffers, ..
            } = &mut *state;
            let Some(boundary) = boundary else {
                return Err(CallError::Closed);
            };
            let result = boundary.allow(buffer.blocks(), write);
            // Se l'unità non risponde l'accesso potrebbe essere già consentito: la memoria resta
            // assegnata.
            if matches!(result, Ok(()) | Err(CallError::Closed)) {
                buffers.push(buffer);
            }
            result?;
        } else {
            state.buffers.push(buffer);
        }
        Ok(())
    }

    /// Collega un interrupt del dispositivo a un evento.
    pub(crate) fn connect(&self, index: u64, event: &Arc<Event>) -> Result<(), CallError> {
        let function = &self.device.function;
        let interrupts = function.interrupts.ok_or(CallError::Argument)?;
        let entry = u16::try_from(index)
            .ok()
            .filter(|index| *index < interrupts.count())
            .ok_or(CallError::Argument)?;
        // Il numero sceglie dove scrivere tra i registri del dispositivo.
        barrier();
        let state = self.state.lock();
        if state.interrupts.iter().any(|(used, _)| *used == entry) {
            return Err(CallError::Busy);
        }
        let is_first = state.interrupts.is_empty();
        drop(state);
        // Anche un interrupt è una scrittura in memoria.
        self.activate()?;
        if is_first {
            self.device.prepare_interrupts()?;
        }
        let number = reserve_interrupt(event)?;
        self.state.lock().interrupts.push((entry, number));
        self.device.connect_interrupt(entry, number)
    }

    /// Consente al dispositivo di accedere alla memoria.
    fn activate(&self) -> Result<(), CallError> {
        if !self.allow_dma {
            return Err(CallError::Rights);
        }
        if self.device.ports.is_some() {
            return Err(CallError::Unavailable);
        }
        let was_active = mem::replace(&mut self.state.lock().active, true);
        if !was_active {
            self.device.change_command(0, command::BUS_MASTER);
        }
        Ok(())
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let device = &self.device;
        let State {
            active,
            changed,
            buffers,
            boundary,
            interrupts,
        } = mem::take(&mut *self.state.lock());
        if active || changed {
            device.lose_screen();
        } else if device.screen.lock().is_some() {
            // Nessuno ha cambiato la scheda, che continua a mostrare l'immagine del firmware.
            device.in_use.store(false, Ordering::SeqCst);
            return;
        }
        device.change_command(command::BUS_MASTER, 0);
        if let Some(available) = device.function.interrupts.filter(|_| !device.is_gone()) {
            with_configuration(|configuration| {
                available.disable(configuration, device.function.address);
            });
        }
        for (_, number) in interrupts {
            // Prima di liberare il numero, che un altro programma può ricevere subito.
            isolation::disconnect_interrupt(number, device.source());
            let event = INTERRUPTS.lock()[number].take();
            // Fuori dal blocco, perché può restituire memoria.
            drop(event);
        }
        // Il programma successivo deve trovare lo stato iniziale. Soprattutto, i trasferimenti già
        // avviati devono essere interrotti prima di riutilizzare la memoria.
        let reset = (active || changed) && device.reset();
        // Senza memoria condivisa, l'isolamento non ha mai concesso quella di un programma.
        let contained = isolation::is_active() && boundary.is_none_or(Boundary::remove);
        if active && !reset {
            if !contained {
                // Un trasferimento in ritardo potrebbe finire nella memoria del programma successivo.
                device.lost.store(true, Ordering::Release);
                println!(
                    "Dispositivo {} non ripristinabile: resta spento, {} aree di memoria perse",
                    device.function.address,
                    buffers.len()
                );
                let shared = buffers
                    .iter()
                    .filter(|buffer| matches!(buffer, Buffer::Shared(_)));
                LOST_OBJECTS.fetch_add(shared.count(), Ordering::Relaxed);
                mem::forget(buffers);
                return;
            }
            // Non raggiunge più nulla, e in seguito raggiungerà solo la memoria del prossimo driver, che
            // deve fermarlo prima di chiederne.
            println!(
                "Dispositivo {} non ripristinabile: isolato, affidato al prossimo driver",
                device.function.address
            );
        }
        drop(buffers);
        isolation::report_rejected();
        device.change_command(command::MEMORY | command::PORTS, 0);
        device.in_use.store(false, Ordering::SeqCst);
    }
}

/// Indica se il dispositivo può accedere alla memoria. Serve alle prove.
pub(crate) fn can_access_memory(device: &Device) -> bool {
    device
        .read_configuration(4)
        .is_ok_and(|value| value & u32::from(command::BUS_MASTER) != 0)
}
