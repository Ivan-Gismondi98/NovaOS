use crate::{Address, Configuration, find_capability, register};

/// Registri da riscrivere dopo un ripristino: regioni, memoria di avvio, linea di interrupt.
const REGISTERS: [u16; 9] = [0x0c, 0x10, 0x14, 0x18, 0x1c, 0x20, 0x24, 0x30, 0x3c];

/// Configurazione di una funzione che sa tornare allo stato iniziale senza spegnere le altre (FLR).
///
/// Il ripristino interrompe anche i trasferimenti DMA in corso, cosa che spegnere il solo accesso
/// alla memoria non garantisce.
#[derive(Clone, Copy, Debug)]
pub struct SavedConfiguration {
    /// Posizione della funzionalità PCI Express.
    express: u16,
    control: u16,
    registers: [u32; REGISTERS.len()],
}

impl SavedConfiguration {
    const CONTROL: u16 = 8;
    const RESET: u16 = 1 << 15;
    const PENDING: u32 = 1 << 21;

    /// `None` se la funzione non prevede il ripristino.
    pub fn read(configuration: &mut impl Configuration, address: Address) -> Option<Self> {
        const EXPRESS: u8 = 0x10;
        const RESET_SUPPORTED: u32 = 1 << 28;
        let express = find_capability(configuration, address, EXPRESS)?;
        if configuration.read(address, express + 4) & RESET_SUPPORTED == 0 {
            return None;
        }
        let control = configuration.read(address, express + Self::CONTROL) as u16;
        Some(Self {
            express,
            control: control & !Self::RESET,
            registers: REGISTERS.map(|offset| configuration.read(address, offset)),
        })
    }

    /// Indica se il dispositivo attende ancora risposte alle proprie letture.
    pub fn is_busy(&self, configuration: &mut impl Configuration, address: Address) -> bool {
        configuration.read(address, self.express + Self::CONTROL) & Self::PENDING != 0
    }

    /// Avvia il ripristino. Per 100 ms il dispositivo non va usato.
    pub fn start_reset(&self, configuration: &mut impl Configuration, address: Address) {
        let value = self.control | Self::RESET;
        configuration.write(address, self.express + Self::CONTROL, value.into());
    }

    /// Dopo l'attesa rimette i valori salvati e lascia il dispositivo spento. Falso se non risponde
    /// ancora.
    #[must_use]
    pub fn restore(&self, configuration: &mut impl Configuration, address: Address) -> bool {
        if configuration.read(address, register::IDENTITY) as u16 == 0xffff {
            return false;
        }
        configuration.write(address, register::COMMAND, 0);
        for (offset, value) in REGISTERS.into_iter().zip(self.registers) {
            configuration.write(address, offset, value);
        }
        configuration.write(address, self.express + Self::CONTROL, self.control.into());
        true
    }
}
