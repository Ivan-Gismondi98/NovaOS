use nova_registers::Registers;

use crate::{Error, Port};

/// Posizioni dei registri.
const CAPABILITIES: usize = 0x00;
const CONTROL: usize = 0x04;
const INTERRUPTS: usize = 0x08;
const PORTS: usize = 0x0c;
const MORE_CAPABILITIES: usize = 0x24;
const OWNERSHIP: usize = 0x28;
const FIRST_PORT: usize = 0x100;
const PORT_LENGTH: usize = 0x80;

/// Funzioni (`CAP`): indirizzi di 64 bit. Altre funzioni (`CAP2`): il firmware può usare ancora il controller.
const WIDE_ADDRESSES: u32 = 1 << 31;
const HAS_OWNERSHIP: u32 = 1;
/// Controllo (`GHC`).
const RESET: u32 = 1;
const INTERRUPTS_ENABLED: u32 = 1 << 1;
const AHCI_ENABLED: u32 = 1 << 31;
/// Passaggio dal firmware (`BOHC`).
const FIRMWARE_OWNS: u32 = 1;
const SYSTEM_OWNS: u32 = 1 << 1;

/// Registri di un controller compatibile.
#[derive(Clone, Copy, Debug)]
pub struct Controller {
    registers: Registers,
}

impl Controller {
    pub fn new(registers: Registers) -> Result<Self, Error> {
        if registers.length() < FIRST_PORT + PORT_LENGTH {
            return Err(Error::Registers);
        }
        let capabilities: u32 = registers.read(CAPABILITIES);
        if capabilities == u32::MAX || capabilities & WIDE_ADDRESSES == 0 {
            return Err(Error::Capabilities);
        }
        Ok(Self { registers })
    }

    /// Chiede al firmware di non usare più il controller. Va poi atteso [`Self::is_released`].
    pub fn take(&self) {
        if self.has_ownership() {
            let value: u32 = self.registers.read(OWNERSHIP);
            self.registers.write(OWNERSHIP, value | SYSTEM_OWNS);
        }
    }

    #[must_use]
    pub fn is_released(&self) -> bool {
        !self.has_ownership() || self.registers.read::<u32>(OWNERSHIP) & FIRMWARE_OWNS == 0
    }

    fn has_ownership(&self) -> bool {
        self.registers.read::<u32>(MORE_CAPABILITIES) & HAS_OWNERSHIP != 0
    }

    /// Riporta il controller allo stato iniziale. Va poi atteso [`Self::is_reset`].
    pub fn reset(&self) {
        // Gli altri registri valgono solo in questa modalità.
        self.registers.write(CONTROL, AHCI_ENABLED);
        self.registers.write(CONTROL, AHCI_ENABLED | RESET);
    }

    #[must_use]
    pub fn is_reset(&self) -> bool {
        // Un controller assente si legge come tutti uno, quindi non risulta mai pronto.
        self.registers.read::<u32>(CONTROL) & RESET == 0
    }

    /// Dopo il ripristino consente al controller di inviare interrupt.
    pub fn enable(&self) {
        self.registers.write(INTERRUPTS, u32::MAX);
        self.registers
            .write(CONTROL, AHCI_ENABLED | INTERRUPTS_ENABLED);
    }

    /// Porte presenti, con il loro numero.
    pub fn ports(&self) -> impl Iterator<Item = (u8, Port)> {
        let present: u32 = self.registers.read(PORTS);
        let registers = self.registers;
        (0..32_u8).filter_map(move |index| {
            let start = FIRST_PORT + usize::from(index) * PORT_LENGTH;
            let port = registers.part(start, PORT_LENGTH)?;
            (present & 1 << index != 0).then(|| (index, Port::new(port)))
        })
    }

    /// Dopo [`Port::outcome`], consente l'interrupt successivo della porta.
    pub fn acknowledge(&self, port: u8) {
        self.registers.write(INTERRUPTS, 1_u32 << port);
    }
}
