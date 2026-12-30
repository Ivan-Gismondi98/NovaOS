use nova_registers::Registers;
use nova_usb::Transfer;
use nova_xhci::{Error, Port, Speed};

/// Valore che indica OHCI tra le interfacce PCI dei controller USB.
pub const INTERFACE: u8 = 0x10;

const REVISION: usize = 0;
const CONTROL: usize = 4;
const COMMAND: usize = 8;
const STATUS: usize = 0xc;
const INTERRUPTS_OFF: usize = 0x14;
/// Memoria con gli elenchi periodici (`HcHCCA`).
const LISTS: usize = 0x18;
const FIRST_CONTROL: usize = 0x20;
const CURRENT_CONTROL: usize = 0x24;
const FIRST_BULK: usize = 0x28;
const CURRENT_BULK: usize = 0x2c;
/// Durata di un millisecondo, in bit.
const FRAME: usize = 0x34;
const PERIODIC_START: usize = 0x40;
const PORTS_A: usize = 0x48;
const PORTS_STATUS: usize = 0x50;
const PORTS: usize = 0x54;

/// A ogni pacchetto di controllo ne segue fino a quattro altri: entrambi gli elenchi avanzano.
const SHARE: u32 = 3;
const USE_PERIODIC: u32 = 1 << 2;
const USE_CONTROL: u32 = 1 << 4;
const USE_BULK: u32 = 1 << 5;
const STATE: u32 = 3 << 6;
const OPERATIONAL: u32 = 2 << 6;
/// Il controller è del firmware, che riceve i suoi avvisi.
const FIRMWARE: u32 = 1 << 8;
/// Il controller può risvegliare il computer: chi l'ha impostato decide.
const WAKE: u32 = 1 << 9;

const RESET: u32 = 1;
const NEW_CONTROL: u32 = 1 << 1;
const NEW_BULK: u32 = 1 << 2;
const REQUEST_OWNERSHIP: u32 = 1 << 3;

const SYSTEM_ERROR: u32 = 1 << 4;
const POWER_ALL: u32 = 1 << 16;

/// Bit in un millisecondo, meno uno.
const FRAME_BITS: u32 = 11_999;
/// Bit di dati che entrano in ciò che ne resta dopo le intestazioni.
const DATA_BITS: u32 = (FRAME_BITS - 210) * 6 / 7;
const FRAME_TOGGLE: u32 = 1 << 31;

/// Registri di un controller tolto.
const MISSING: u32 = u32::MAX;

mod port {
    pub(super) const CONNECTED: u32 = 1;
    /// Leggendo, la porta è attiva.
    pub(super) const ENABLED: u32 = 1 << 1;
    /// Leggendo, il ripristino è in corso; scrivendo, comincia. Finisce da solo.
    pub(super) const RESET: u32 = 1 << 4;
    pub(super) const POWER: u32 = 1 << 8;
    pub(super) const IS_LOW: u32 = 1 << 9;
    pub(super) const CONNECTION_CHANGED: u32 = 1 << 16;
    /// Avvisi di un cambiamento. Si azzerano scrivendoli.
    pub(super) const CHANGES: u32 = 0x1f << 16;
}

/// Registri di un controller compatibile.
#[derive(Clone, Copy, Debug)]
pub struct Controller {
    registers: Registers,
}

impl Controller {
    pub fn new(registers: Registers) -> Result<Self, Error> {
        if registers.length() < PORTS {
            return Err(Error::Registers);
        }
        let revision: u32 = registers.read(REVISION);
        if revision == MISSING {
            return Err(Error::Failed);
        }
        let controller = Self { registers };
        let ports = usize::from(controller.ports());
        if revision & 0xf0 != 0x10 || !(1..=15).contains(&ports) {
            return Err(Error::Capabilities);
        }
        if PORTS + 4 * ports > registers.length() {
            return Err(Error::Registers);
        }
        Ok(controller)
    }

    /// Porte, numerate da 1.
    #[must_use]
    pub fn ports(&self) -> u8 {
        self.registers.read::<u32>(PORTS_A) as u8
    }

    /// Chiede il controller al firmware, che può usarlo per la tastiera.
    pub fn request_ownership(&self) {
        if !self.is_owned() {
            self.registers.write(COMMAND, REQUEST_OWNERSHIP);
        }
    }

    #[must_use]
    pub fn is_owned(&self) -> bool {
        self.registers.read::<u32>(CONTROL) & FIRMWARE == 0
    }

    /// Ferma il controller, anche se il firmware non lo ha lasciato, e ne spegne gli avvisi.
    pub fn stop(&self) {
        self.registers.write(INTERRUPTS_OFF, u32::MAX);
        let wake = self.registers.read::<u32>(CONTROL) & WAKE;
        self.registers.write(CONTROL, wake);
    }

    /// Riporta il controller allo stato iniziale. Dura pochi microsecondi.
    pub fn reset(&self) {
        self.registers.write(COMMAND, RESET);
    }

    /// Vero alla fine del ripristino.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.registers.read::<u32>(COMMAND) & RESET == 0
    }

    /// Avvia il controller, appena ripristinato, con questi elenchi.
    pub(crate) fn start(&self, lists: u32, control: u32, bulk: u32) {
        let registers = &self.registers;
        registers.write(INTERRUPTS_OFF, u32::MAX);
        registers.write(LISTS, lists);
        registers.write(FIRST_CONTROL, control);
        registers.write(FIRST_BULK, bulk);
        let toggle = registers.read::<u32>(FRAME) & FRAME_TOGGLE ^ FRAME_TOGGLE;
        registers.write(FRAME, toggle | DATA_BITS << 16 | FRAME_BITS);
        registers.write(PERIODIC_START, FRAME_BITS * 9 / 10);
        self.use_lists(true);
        registers.write(PORTS_STATUS, POWER_ALL);
    }

    fn use_lists(&self, is_used: bool) {
        let lists = if is_used { USE_CONTROL | USE_BULK } else { 0 };
        let wake = self.registers.read::<u32>(CONTROL) & WAKE;
        let value = wake | OPERATIONAL | USE_PERIODIC | SHARE | lists;
        self.registers.write(CONTROL, value);
    }

    /// Controlla che il controller funzioni.
    pub fn check(&self) -> Result<(), Error> {
        let (control, status): (u32, u32) =
            (self.registers.read(CONTROL), self.registers.read(STATUS));
        if status == MISSING || status & SYSTEM_ERROR != 0 || control & STATE != OPERATIONAL {
            return Err(Error::Failed);
        }
        Ok(())
    }

    /// Smette di leggere gli elenchi da cui una coda è stata tolta, dal millisecondo successivo.
    pub(crate) fn pause(&self) {
        self.use_lists(false);
    }

    /// Ricomincia dall'inizio degli elenchi.
    pub(crate) fn resume(&self) {
        self.registers.write(CURRENT_CONTROL, 0_u32);
        self.registers.write(CURRENT_BULK, 0_u32);
        self.use_lists(true);
        self.registers.write(COMMAND, NEW_CONTROL | NEW_BULK);
    }

    /// Un elenco ha nuovi lavori: il controller lo rilegge. Quelli periodici li legge sempre.
    pub(crate) fn notify(&self, transfer: Transfer) {
        match transfer {
            Transfer::Control => self.registers.write(COMMAND, NEW_CONTROL),
            Transfer::Bulk => self.registers.write(COMMAND, NEW_BULK),
            _ => {}
        }
    }

    fn port_offset(&self, port: u8) -> usize {
        assert!((1..=self.ports()).contains(&port), "porta inesistente");
        PORTS + 4 * usize::from(port - 1)
    }

    #[must_use]
    pub fn port(&self, port: u8) -> Port {
        let state: u32 = self.registers.read(self.port_offset(port));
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
        self.registers.read::<u32>(self.port_offset(port)) & port::CHANGES != 0
    }

    pub fn power_port(&self, port: u8) {
        self.registers.write(self.port_offset(port), port::POWER);
    }

    /// Comincia il ripristino, che il controller conclude da solo.
    pub fn reset_port(&self, port: u8) {
        self.registers.write(self.port_offset(port), port::RESET);
    }

    pub fn acknowledge_port(&self, port: u8) {
        let offset = self.port_offset(port);
        let changes = self.registers.read::<u32>(offset) & port::CHANGES;
        self.registers.write(offset, changes);
    }
}
