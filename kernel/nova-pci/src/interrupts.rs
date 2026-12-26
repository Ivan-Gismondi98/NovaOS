use crate::{Address, Configuration, Region, find_capability};

/// Byte di ogni voce della tabella.
pub const ENTRY_SIZE: u64 = 16;
/// Valore dell'ultima parola di una voce spenta.
pub const ENTRY_MASKED: u32 = 1;

/// Tabella degli interrupt inviati come messaggi (MSI-X).
///
/// Ogni voce contiene un indirizzo in cui il dispositivo scrive: chi può modificarla può far
/// scrivere il dispositivo ovunque, quindi la tabella resta riservata al kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterruptTable {
    capability: u16,
    /// Voci, da 1 a 2048.
    pub count: u16,
    /// Posizione della tabella tra le regioni del dispositivo.
    pub region: usize,
    /// Indirizzo fisico della tabella.
    pub start: u64,
}

impl InterruptTable {
    const ENABLED: u32 = 1 << 31;
    const ALL_MASKED: u32 = 1 << 30;

    pub(crate) fn read(
        configuration: &mut impl Configuration,
        address: Address,
        regions: &[Option<Region>; 6],
    ) -> Option<Self> {
        const IDENTIFIER: u8 = 0x11;
        let capability = find_capability(configuration, address, IDENTIFIER)?;
        let count = (configuration.read(address, capability) >> 16 & 0x7ff) as u16 + 1;
        let position = configuration.read(address, capability.checked_add(4)?);
        let index = (position & 7) as usize;
        let region = (*regions.get(index)?)?;
        let offset = u64::from(position & !7);
        let table = Self {
            capability,
            count,
            region: index,
            start: region.start.checked_add(offset)?,
        };
        (table.end() <= region.end()).then_some(table)
    }

    /// Indirizzo fisico successivo alla tabella.
    #[must_use]
    pub fn end(&self) -> u64 {
        self.start
            .saturating_add(u64::from(self.count) * ENTRY_SIZE)
    }

    /// Attiva o spegne gli interrupt di questo tipo. Da attive, contano le singole voci.
    pub fn set_enabled(
        &self,
        configuration: &mut impl Configuration,
        address: Address,
        enabled: bool,
    ) {
        let value = configuration.read(address, self.capability);
        let value = value & !(Self::ENABLED | Self::ALL_MASKED);
        let state = if enabled { Self::ENABLED } else { 0 };
        configuration.write(address, self.capability, value | state);
        configuration.read(address, self.capability);
    }
}
