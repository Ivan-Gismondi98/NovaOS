//! Controller USB 2.0 usato dal firmware, per esempio per far funzionare una tastiera durante l'avvio.

use crate::{Address, Configuration};

/// Richiesta di cedere un controller EHCI (`USBLEGSUP`). Si trova nella configurazione, che i driver non possono scrivere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirmwareLock {
    position: u16,
}

impl FirmwareLock {
    const FIRMWARE: u32 = 1 << 16;
    const SYSTEM: u32 = 1 << 24;

    /// Cerca la richiesta. `capabilities` è il registro del controller con le sue funzionalità (`HCCPARAMS`).
    pub fn find(
        configuration: &mut impl Configuration,
        address: Address,
        capabilities: u32,
    ) -> Option<Self> {
        const LEGACY: u32 = 1;
        let mut position = (capabilities >> 8 & 0xff) as u16;
        // Un elenco circolare non deve bloccare l'avvio.
        for _ in 0..48 {
            // Prima si trovano i registri comuni a ogni dispositivo.
            if position < 0x40 || !position.is_multiple_of(4) {
                return None;
            }
            let value = configuration.read(address, position);
            if value & 0xff == LEGACY {
                return Some(Self { position });
            }
            position = (value >> 8 & 0xff) as u16;
        }
        None
    }

    /// Chiede il controller al firmware.
    pub fn request(&self, configuration: &mut impl Configuration, address: Address) {
        let value = configuration.read(address, self.position);
        configuration.write(address, self.position, value | Self::SYSTEM);
    }

    #[must_use]
    pub fn is_free(&self, configuration: &mut impl Configuration, address: Address) -> bool {
        configuration.read(address, self.position) & Self::FIRMWARE == 0
    }

    /// Impedisce al firmware di intervenire ancora, anche se non ha risposto.
    pub fn exclude_firmware(&self, configuration: &mut impl Configuration, address: Address) {
        /// Avvisi già inviati, che si azzerano scrivendoli. Il resto attiva quelli futuri.
        const SENT: u32 = 7 << 29;
        let value = configuration.read(address, self.position);
        let taken = value & !Self::FIRMWARE | Self::SYSTEM;
        configuration.write(address, self.position, taken);
        configuration.write(address, self.position + 4, SENT);
    }
}
