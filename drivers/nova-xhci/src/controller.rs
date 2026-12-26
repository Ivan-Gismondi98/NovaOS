use nova_registers::Registers;

use crate::{Error, EventRing, PAGE, Speed};

/// Registri che descrivono il controller.
const LENGTH: usize = 0x00;
const STRUCTURE_1: usize = 0x04;
const STRUCTURE_2: usize = 0x08;
const CAPABILITIES: usize = 0x10;
const DOORBELLS: usize = 0x14;
const RUNTIME: usize = 0x18;
/// Byte occupati da quei registri.
const CAPABILITIES_END: usize = 0x20;

/// Registri di comando, dalla posizione indicata in [`LENGTH`].
const COMMAND: usize = 0x00;
const STATUS: usize = 0x04;
const PAGE_SIZE: usize = 0x08;
const COMMAND_RING: usize = 0x18;
const DEVICES: usize = 0x30;
const CONFIGURE: usize = 0x38;
const PORTS: usize = 0x400;
const PORT_LENGTH: usize = 0x10;

/// Comando (`USBCMD`).
const RUN: u32 = 1;
const RESET: u32 = 1 << 1;
const INTERRUPTS: u32 = 1 << 2;

/// Stato (`USBSTS`).
const HALTED: u32 = 1;
const SYSTEM_ERROR: u32 = 1 << 2;
const EVENT: u32 = 1 << 3;
const NOT_READY: u32 = 1 << 11;
const CONTROLLER_ERROR: u32 = 1 << 12;
/// Letto da un controller che non risponde più.
const MISSING: u32 = u32::MAX;

/// Registri del primo interrupt, dalla posizione indicata in [`RUNTIME`].
const INTERRUPT: usize = 0x20;
const INTERVAL: usize = 0x24;
const SEGMENTS: usize = 0x28;
const SEGMENT_TABLE: usize = 0x30;
const EVENT_POSITION: usize = 0x38;
/// Interrupt attivo (`IE`) e in attesa (`IP`), che si azzera scrivendolo.
const ENABLED: u32 = 1 << 1;
const PENDING: u32 = 1;
/// Gli avvisi già arrivati sono stati letti (`EHB`).
const HANDLED: u64 = 1 << 3;
/// Pausa minima tra due interrupt, in unità di 250 ns: 125 microsecondi, quanto l'intervallo USB più breve.
const PAUSE: u32 = 500;

/// Stato di una porta (`PORTSC`).
mod port {
    pub(super) const CONNECTED: u32 = 1;
    pub(super) const ENABLED: u32 = 1 << 1;
    pub(super) const RESET: u32 = 1 << 4;
    pub(super) const POWER: u32 = 1 << 9;
    pub(super) const CONNECTION_CHANGED: u32 = 1 << 17;
    pub(super) const RESET_DONE: u32 = 1 << 21;
    /// Avvisi di un cambiamento. Si azzerano scrivendoli.
    pub(super) const CHANGES: u32 = 0x7f << 17;
    /// Valori da riscrivere uguali: alimentazione, spie e cause di risveglio. Riscrivere gli altri avrebbe
    /// un effetto; per esempio, l'attivazione spegne la porta.
    pub(super) const KEPT: u32 = POWER | 3 << 14 | 7 << 25;
}

/// Capacità con cui il firmware cede il controller (`USBLEGSUP`).
const LEGACY: u32 = 1;
const FIRMWARE: u32 = 1 << 16;
const SYSTEM: u32 = 1 << 24;

/// Indirizzi, per il controller, della memoria che usa sempre.
#[derive(Clone, Copy, Debug)]
pub struct Structures {
    /// Pagina con gli indirizzi delle descrizioni dei dispositivi.
    pub devices: u64,
    /// Coda dei comandi, vuota.
    pub commands: u64,
    /// Elenco delle parti della coda degli avvisi, vedere [`Controller::write_segment`].
    pub segments: u64,
}

/// Stato di una porta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Port {
    pub is_connected: bool,
    /// Dall'ultimo [`Controller::acknowledge_port`] qualcosa è stato collegato o scollegato.
    pub has_changed: bool,
    /// Il dispositivo può comunicare.
    pub is_enabled: bool,
    /// Il ripristino chiesto con [`Controller::reset_port`] è concluso.
    pub is_reset: bool,
    /// Assente se la porta non è attiva o la velocità è sconosciuta.
    pub speed: Option<Speed>,
}

/// Registri di un controller compatibile.
#[derive(Clone, Copy, Debug)]
pub struct Controller {
    registers: Registers,
    operational: usize,
    runtime: usize,
    doorbells: usize,
    /// Registro con cui il firmware cede il controller.
    legacy: Option<usize>,
}

impl Controller {
    pub fn new(registers: Registers) -> Result<Self, Error> {
        if registers.length() < CAPABILITIES_END {
            return Err(Error::Registers);
        }
        let read = |offset| registers.read::<u32>(offset);
        let capabilities = read(CAPABILITIES);
        if capabilities == MISSING {
            return Err(Error::Failed);
        }
        let mut controller = Self {
            registers,
            operational: (read(LENGTH) & 0xff) as usize,
            runtime: (read(RUNTIME) & !0x1f) as usize,
            doorbells: (read(DOORBELLS) & !3) as usize,
            legacy: None,
        };
        let ports = PORTS + usize::from(controller.ports()) * PORT_LENGTH;
        let ends = [
            controller.operational.checked_add(ports),
            controller.runtime.checked_add(EVENT_POSITION + 8),
            controller
                .doorbells
                .checked_add(4 * (usize::from(controller.slots()) + 1)),
        ];
        let fits = |end: &Option<usize>| end.is_some_and(|end| end <= registers.length());
        if !ends.iter().all(fits) || !controller.operational.is_multiple_of(4) {
            return Err(Error::Registers);
        }
        let has_long_addresses = capabilities & 1 != 0;
        let has_pages = controller.read(PAGE_SIZE) & 1 != 0;
        if !has_long_addresses || !has_pages || controller.ports() == 0 || controller.slots() == 0 {
            return Err(Error::Capabilities);
        }
        controller.legacy = controller.find_legacy((capabilities >> 16) as usize * 4);
        Ok(controller)
    }

    /// Cerca una capacità aggiuntiva in un elenco che comincia da `start`.
    fn find_legacy(&self, mut start: usize) -> Option<usize> {
        // Un elenco circolare non deve bloccare il driver.
        for _ in 0..64 {
            if start == 0 || start.checked_add(8)? > self.registers.length() {
                return None;
            }
            let value: u32 = self.registers.read(start);
            if value & 0xff == LEGACY {
                return Some(start);
            }
            let next = (value >> 8 & 0xff) as usize * 4;
            if next == 0 {
                return None;
            }
            start += next;
        }
        None
    }

    fn read(&self, offset: usize) -> u32 {
        self.registers.read(self.operational + offset)
    }

    fn write(&self, offset: usize, value: u32) {
        self.registers.write(self.operational + offset, value);
    }

    /// Porte, numerate da 1.
    #[must_use]
    pub fn ports(&self) -> u8 {
        (self.registers.read::<u32>(STRUCTURE_1) >> 24) as u8
    }

    /// Dispositivi che il controller può seguire insieme.
    #[must_use]
    pub fn slots(&self) -> u8 {
        self.registers.read::<u32>(STRUCTURE_1) as u8
    }

    /// Pagine che il controller chiede per sé.
    #[must_use]
    pub fn scratch_pages(&self) -> usize {
        let value: u32 = self.registers.read(STRUCTURE_2);
        ((value >> 21 & 0x1f) << 5 | value >> 27) as usize
    }

    /// Byte della descrizione di ogni canale.
    pub(crate) fn context_size(&self) -> usize {
        let is_large = self.registers.read::<u32>(CAPABILITIES) & 1 << 2 != 0;
        if is_large { 64 } else { 32 }
    }

    /// Chiede il controller al firmware, che può usarlo per simulare una tastiera più vecchia.
    pub fn request_ownership(&self) {
        if let Some(legacy) = self.legacy {
            let value: u32 = self.registers.read(legacy);
            self.registers.write(legacy, value | SYSTEM);
        }
    }

    #[must_use]
    pub fn is_owned(&self) -> bool {
        let value = |legacy| self.registers.read::<u32>(legacy);
        self.legacy
            .is_none_or(|legacy| value(legacy) & FIRMWARE == 0)
    }

    /// Impedisce al firmware di intervenire ancora, anche se non ha ceduto il controller.
    pub fn exclude_firmware(&self) {
        /// Avvisi già inviati, che si azzerano scrivendoli. Il resto attiva quelli futuri.
        const SENT: u32 = 7 << 29;
        if let Some(legacy) = self.legacy {
            let value: u32 = self.registers.read(legacy);
            self.registers.write(legacy, value & !FIRMWARE | SYSTEM);
            self.registers.write(legacy + 4, SENT);
        }
    }

    pub fn stop(&self) {
        self.write(COMMAND, self.read(COMMAND) & !(RUN | INTERRUPTS));
    }

    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.read(STATUS) & HALTED != 0
    }

    /// Riporta il controller, già fermo, allo stato iniziale.
    pub fn reset(&self) {
        self.write(COMMAND, RESET);
    }

    /// Vero alla fine del ripristino.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.read(COMMAND) & RESET == 0 && self.read(STATUS) & NOT_READY == 0
    }

    /// Scrive in `memory` la posizione della coda degli avvisi, prima di [`Self::start`].
    pub fn write_segment(memory: &Registers, events: &EventRing) {
        memory.write_u64(0, events.address());
        memory.write(8, events.length());
        memory.write(12, 0_u32);
    }

    /// Avvia il controller, appena ripristinato, per al massimo `slots` dispositivi.
    pub fn start(&self, structures: &Structures, slots: u8, events: &EventRing) {
        debug_assert!(structures.devices.is_multiple_of(PAGE as u64));
        let [devices, commands] = [DEVICES, COMMAND_RING].map(|offset| self.operational + offset);
        self.write(CONFIGURE, slots.into());
        self.registers.write_u64(devices, structures.devices);
        // Il bit più basso è il valore degli elementi nuovi.
        self.registers.write_u64(commands, structures.commands | 1);
        let interrupt = |offset| self.runtime + offset;
        self.registers.write(interrupt(SEGMENTS), 1_u32);
        self.registers
            .write_u64(interrupt(EVENT_POSITION), events.position());
        self.registers
            .write_u64(interrupt(SEGMENT_TABLE), structures.segments);
        self.registers.write(interrupt(INTERVAL), PAUSE);
        self.registers
            .write(interrupt(INTERRUPT), ENABLED | PENDING);
        self.write(COMMAND, RUN | INTERRUPTS);
    }

    /// Controlla che il controller funzioni.
    pub fn check(&self) -> Result<(), Error> {
        let status = self.read(STATUS);
        if status == MISSING || status & (HALTED | SYSTEM_ERROR | CONTROLLER_ERROR) != 0 {
            return Err(Error::Failed);
        }
        Ok(())
    }

    /// Prima di leggere gli avvisi: quelli che arrivano da ora producono un altro interrupt.
    pub fn start_events(&self) {
        self.write(STATUS, EVENT);
        self.registers
            .write(self.runtime + INTERRUPT, ENABLED | PENDING);
    }

    /// Dopo aver letto gli avvisi: il loro posto torna libero.
    pub fn finish_events(&self, events: &EventRing) {
        self.registers
            .write_u64(self.runtime + EVENT_POSITION, events.position() | HANDLED);
    }

    /// Ci sono nuovi comandi.
    pub fn notify_commands(&self) {
        self.registers.write(self.doorbells, 0_u32);
    }

    /// Ci sono nuovi lavori per un canale di un dispositivo.
    pub fn notify(&self, slot: u8, endpoint: u8) {
        let doorbell = self.doorbells + 4 * usize::from(slot);
        self.registers.write(doorbell, u32::from(endpoint));
    }

    fn port_offset(&self, port: u8) -> usize {
        assert!((1..=self.ports()).contains(&port), "porta inesistente");
        PORTS + usize::from(port - 1) * PORT_LENGTH
    }

    #[must_use]
    pub fn port(&self, port: u8) -> Port {
        let state = self.read(self.port_offset(port));
        let has = |flag| state & flag != 0;
        let is_enabled = has(port::ENABLED);
        Port {
            is_connected: has(port::CONNECTED),
            has_changed: has(port::CONNECTION_CHANGED),
            is_enabled,
            is_reset: has(port::RESET_DONE) && !has(port::RESET),
            speed: Speed::decode(state >> 10 & 0xf).filter(|_| is_enabled),
        }
    }

    fn change_port(&self, port: u8, flags: u32) {
        let offset = self.port_offset(port);
        self.write(offset, self.read(offset) & port::KEPT | flags);
    }

    pub fn power_port(&self, port: u8) {
        self.change_port(port, port::POWER);
    }

    pub fn reset_port(&self, port: u8) {
        self.change_port(port, port::RESET);
    }

    /// Azzera gli avvisi di cambiamento: solo così la porta ne invia altri.
    pub fn acknowledge_port(&self, port: u8) {
        let changes = self.read(self.port_offset(port)) & port::CHANGES;
        self.change_port(port, changes);
    }
}
