use nova_registers::Registers;
use nova_xhci::{Error, Port, Speed};

/// Valore che indica EHCI tra le interfacce PCI dei controller USB.
pub const INTERFACE: u8 = 0x20;

/// Registri che descrivono il controller. Il primo byte è la distanza degli altri.
const STRUCTURE: usize = 4;
const CAPABILITIES: usize = 8;

/// Registri da usare durante il funzionamento.
const COMMAND: usize = 0;
const STATUS: usize = 4;
const INTERRUPTS: usize = 8;
const SEGMENT: usize = 0x10;
const PERIODIC: usize = 0x14;
const ASYNCHRONOUS: usize = 0x18;
/// Assegna le porte a questo controller, invece che a quelli per i soli dispositivi lenti.
const CONFIGURED: usize = 0x40;
const PORTS: usize = 0x44;

const RUN: u32 = 1;
const RESET: u32 = 1 << 1;
const USE_PERIODIC: u32 = 1 << 4;
const USE_ASYNCHRONOUS: u32 = 1 << 5;
/// Avvisa quando non usa più ciò che è stato tolto dall'elenco (`IAAD`).
const RELEASE: u32 = 1 << 6;
/// Al massimo un interrupt ogni millisecondo, come dopo il ripristino.
const PAUSE: u32 = 8 << 16;

const SYSTEM_ERROR: u32 = 1 << 4;
const RELEASED: u32 = 1 << 5;
const HALTED: u32 = 1 << 12;

/// Registri di un controller tolto.
const MISSING: u32 = u32::MAX;

mod port {
    pub(super) const CONNECTED: u32 = 1;
    pub(super) const CONNECTION_CHANGED: u32 = 1 << 1;
    pub(super) const ENABLED: u32 = 1 << 2;
    /// Avvisi di un cambiamento. Si azzerano scrivendoli.
    pub(super) const CHANGES: u32 = CONNECTION_CHANGED | 1 << 3 | 1 << 5;
    pub(super) const RESET: u32 = 1 << 8;
    pub(super) const POWER: u32 = 1 << 12;
    /// La porta è di un controller per i soli dispositivi lenti (`Port Owner`). Torna a questo quando si scollega.
    pub(super) const PASSED: u32 = 1 << 13;
}

/// Registri di un controller compatibile.
#[derive(Clone, Copy, Debug)]
pub struct Controller {
    registers: Registers,
    operational: usize,
}

impl Controller {
    pub fn new(registers: Registers) -> Result<Self, Error> {
        if registers.length() < 16 {
            return Err(Error::Registers);
        }
        let first: u32 = registers.read(0);
        if first == MISSING {
            return Err(Error::Failed);
        }
        let controller = Self {
            registers,
            operational: (first & 0xff) as usize,
        };
        let ports = usize::from(controller.ports());
        let end = controller.operational + PORTS + 4 * ports;
        if end > registers.length() || !controller.operational.is_multiple_of(4) {
            return Err(Error::Registers);
        }
        if ports == 0 {
            return Err(Error::Capabilities);
        }
        Ok(controller)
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
        (self.registers.read::<u32>(STRUCTURE) & 0xf) as u8
    }

    pub fn stop(&self) {
        self.write(INTERRUPTS, 0);
        self.write(COMMAND, self.read(COMMAND) & !RUN);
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
        self.read(COMMAND) & RESET == 0
    }

    /// Avvia il controller, appena ripristinato, con questi elenchi.
    pub(crate) fn start(&self, periodic: u32, asynchronous: u32) {
        let has_long_addresses = self.registers.read::<u32>(CAPABILITIES) & 1 != 0;
        if has_long_addresses {
            self.write(SEGMENT, 0);
        }
        self.write(INTERRUPTS, 0);
        self.write(PERIODIC, periodic);
        self.write(ASYNCHRONOUS, asynchronous);
        self.write(COMMAND, PAUSE | USE_ASYNCHRONOUS | USE_PERIODIC | RUN);
        self.write(CONFIGURED, 1);
    }

    /// Controlla che il controller funzioni.
    pub fn check(&self) -> Result<(), Error> {
        let status = self.read(STATUS);
        if status == MISSING || status & (HALTED | SYSTEM_ERROR) != 0 {
            return Err(Error::Failed);
        }
        Ok(())
    }

    /// Chiede di dimenticare ciò che è stato tolto dagli elenchi.
    pub(crate) fn release(&self) {
        self.write(STATUS, RELEASED);
        self.write(COMMAND, self.read(COMMAND) | RELEASE);
    }

    pub(crate) fn is_released(&self) -> bool {
        self.read(STATUS) & RELEASED != 0
    }

    /// L'avviso è stato letto. Finché resta acceso alcuni controller non eseguono più l'elenco circolare.
    pub(crate) fn acknowledge_release(&self) {
        self.write(STATUS, RELEASED);
    }

    fn port_offset(&self, port: u8) -> usize {
        assert!((1..=self.ports()).contains(&port), "porta inesistente");
        PORTS + 4 * usize::from(port - 1)
    }

    /// Solo i dispositivi veloci si attivano: per gli altri la velocità è sconosciuta.
    #[must_use]
    pub fn port(&self, port: u8) -> Port {
        let state = self.read(self.port_offset(port));
        let has = |flag| state & flag != 0;
        let is_enabled = has(port::ENABLED);
        Port {
            is_connected: has(port::CONNECTED),
            has_changed: has(port::CONNECTION_CHANGED),
            is_enabled,
            is_reset: !has(port::RESET),
            speed: is_enabled.then_some(Speed::High),
        }
    }

    /// La porta ha qualcosa da segnalare, fino a [`Self::acknowledge_port`].
    pub(crate) fn has_news(&self, port: u8) -> bool {
        self.read(self.port_offset(port)) & port::CHANGES != 0
    }

    fn change_port(&self, port: u8, clear: u32, set: u32) {
        let offset = self.port_offset(port);
        self.write(offset, self.read(offset) & !(port::CHANGES | clear) | set);
    }

    pub fn power_port(&self, port: u8) {
        self.change_port(port, 0, port::POWER);
    }

    /// Comincia il ripristino, che [`crate::Engine`] conclude al momento giusto.
    pub fn reset_port(&self, port: u8) {
        self.change_port(port, port::ENABLED, port::RESET);
    }

    pub(crate) fn finish_port_reset(&self, port: u8) {
        self.change_port(port, port::RESET, 0);
    }

    /// Dopo un ripristino si attivano solo i dispositivi veloci: gli altri passano al controller per i dispositivi lenti,
    /// se ce n'è uno.
    pub(crate) fn pass_slow_device(&self, port: u8) {
        let has_companions = self.registers.read::<u32>(STRUCTURE) >> 12 & 0xf != 0;
        let state = self.port(port);
        if has_companions && state.is_connected && !state.is_enabled {
            self.change_port(port, 0, port::PASSED);
        }
    }

    pub fn acknowledge_port(&self, port: u8) {
        let changes = self.read(self.port_offset(port)) & port::CHANGES;
        self.change_port(port, 0, changes);
    }
}
