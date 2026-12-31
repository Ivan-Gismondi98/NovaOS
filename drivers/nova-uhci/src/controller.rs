use nova_xhci::{Error, Port, Speed};

/// Valore che indica UHCI tra le interfacce PCI dei controller USB.
pub const INTERFACE: u8 = 0;

/// Registri del controller, che si raggiungono con le porte del processore.
pub trait Ports: Copy {
    /// Registro da 16 bit. Se il controller non c'è più, ogni bit vale uno.
    fn read(&self, offset: u16) -> u16;
    fn write(&self, offset: u16, value: u16);
    /// Scrive un registro da 32 bit.
    fn write_long(&self, offset: u16, value: u32);
}

const COMMAND: u16 = 0;
const STATUS: u16 = 2;
const INTERRUPTS: u16 = 4;
const FRAME: u16 = 6;
const LISTS: u16 = 8;
const PORTS: u16 = 0x10;
/// Byte dei registri, con le due porte che ogni controller ha.
const LENGTH: u16 = 0x14;
/// Porte che i registri possono descrivere.
const MAX_PORTS: u8 = 7;

const RUN: u16 = 1;
const RESET: u16 = 1 << 1;
/// Il sistema usa il controller.
const CONFIGURED: u16 = 1 << 6;
/// Fino a 64 byte per pacchetto anche verso la fine di un millisecondo.
const LONG_PACKETS: u16 = 1 << 7;

const SYSTEM_ERROR: u16 = 1 << 3;
const LIST_ERROR: u16 = 1 << 4;
const HALTED: u16 = 1 << 5;

/// Registri di un controller tolto.
const MISSING: u16 = u16::MAX;

mod port {
    pub(super) const CONNECTED: u16 = 1;
    pub(super) const CONNECTION_CHANGED: u16 = 1 << 1;
    pub(super) const ENABLED: u16 = 1 << 2;
    /// Avvisi di un cambiamento. Si azzerano scrivendoli.
    pub(super) const CHANGES: u16 = CONNECTION_CHANGED | 1 << 3;
    /// Vale sempre uno: distingue una porta da un registro assente.
    pub(super) const PRESENT: u16 = 1 << 7;
    pub(super) const IS_LOW: u16 = 1 << 8;
    pub(super) const RESET: u16 = 1 << 9;
}

/// Registri di un controller compatibile.
#[derive(Clone, Copy, Debug)]
pub struct Controller<P> {
    registers: P,
    ports: u8,
}

impl<P: Ports> Controller<P> {
    pub fn new(registers: P) -> Result<Self, Error> {
        if registers.read(COMMAND) == MISSING || registers.read(STATUS) == MISSING {
            return Err(Error::Failed);
        }
        let is_port = |index: &u8| {
            let state = registers.read(PORTS + 2 * u16::from(*index));
            state != MISSING && state & port::PRESENT != 0
        };
        let ports = (0..MAX_PORTS).take_while(is_port).count() as u8;
        if PORTS + 2 * u16::from(ports) < LENGTH {
            return Err(Error::Capabilities);
        }
        Ok(Self { registers, ports })
    }

    /// Porte, numerate da 1.
    #[must_use]
    pub fn ports(&self) -> u8 {
        self.ports
    }

    /// Ferma il controller e ne spegne gli avvisi.
    pub fn stop(&self) {
        self.registers.write(INTERRUPTS, 0);
        self.registers.write(COMMAND, 0);
    }

    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.registers.read(STATUS) & HALTED != 0
    }

    /// Riporta il controller, già fermo, allo stato iniziale. Dura pochi microsecondi.
    pub fn reset(&self) {
        self.registers.write(COMMAND, RESET);
    }

    /// Vero alla fine del ripristino.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.registers.read(COMMAND) & RESET == 0
    }

    /// Avvia il controller, appena ripristinato, con questi elenchi.
    pub(crate) fn start(&self, lists: u32) {
        let registers = &self.registers;
        registers.write(INTERRUPTS, 0);
        registers.write(FRAME, 0);
        registers.write_long(LISTS, lists);
        // Gli errori già visti si azzerano scrivendoli.
        registers.write(STATUS, 0x1f);
        registers.write(COMMAND, RUN | CONFIGURED | LONG_PACKETS);
    }

    /// Controlla che il controller funzioni.
    pub fn check(&self) -> Result<(), Error> {
        let status = self.registers.read(STATUS);
        if status & (SYSTEM_ERROR | LIST_ERROR | HALTED) != 0 {
            return Err(Error::Failed);
        }
        Ok(())
    }

    fn port_register(&self, port: u8) -> u16 {
        assert!((1..=self.ports).contains(&port), "porta inesistente");
        PORTS + 2 * u16::from(port - 1)
    }

    /// Cambia una porta senza confermarne gli avvisi, che si azzerano scrivendoli.
    fn change_port(&self, port: u8, clear: u16, set: u16) {
        let register = self.port_register(port);
        let state = self.registers.read(register);
        if state != MISSING {
            let kept = state & !(port::CHANGES | clear);
            self.registers.write(register, kept | set);
        }
    }

    #[must_use]
    pub fn port(&self, port: u8) -> Port {
        let state = match self.registers.read(self.port_register(port)) {
            MISSING => 0,
            state => state,
        };
        let has = |flag| state & flag != 0;
        let is_enabled = has(port::ENABLED);
        let speed = if has(port::IS_LOW) {
            Speed::Low
        } else {
            Speed::Full
        };
        Port {
            is_connected: has(port::CONNECTED),
            has_changed: has(port::CONNECTION_CHANGED),
            is_enabled,
            is_reset: !has(port::RESET),
            speed: is_enabled.then_some(speed),
        }
    }

    pub(crate) fn has_news(&self, port: u8) -> bool {
        let state = self.registers.read(self.port_register(port));
        state != MISSING && state & port::CHANGES != 0
    }

    /// Le porte sono sempre alimentate.
    pub fn power_port(&self, _: u8) {}

    /// Comincia il ripristino, che va concluso con [`Self::finish_port_reset`].
    pub fn reset_port(&self, port: u8) {
        self.change_port(port, port::ENABLED, port::RESET);
    }

    pub(crate) fn finish_port_reset(&self, port: u8) {
        self.change_port(port, port::RESET, 0);
    }

    /// Attiva la porta: a differenza degli altri, questo controller non lo fa da sé dopo il ripristino.
    pub(crate) fn enable_port(&self, port: u8) {
        /// La porta può rifiutare finché il dispositivo non ha ripreso il collegamento.
        const ATTEMPTS: usize = 10;
        for _ in 0..ATTEMPTS {
            if !self.port(port).is_connected {
                return;
            }
            // Il ripristino può lasciare avvisi che non indicano un altro dispositivo.
            self.change_port(port, 0, port::ENABLED | port::CHANGES);
            if self.port(port).is_enabled {
                return;
            }
        }
    }

    pub fn acknowledge_port(&self, port: u8) {
        let register = self.port_register(port);
        let state = self.registers.read(register);
        if state != MISSING {
            self.registers.write(register, state);
        }
    }
}
