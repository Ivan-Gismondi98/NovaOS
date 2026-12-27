use crate::{Address, CAPABILITIES_END, Configuration, Region, find_capability};

/// Interrupt che una funzione può inviare. Sono scritture in memoria: chi sceglie l'indirizzo può far
/// scrivere il dispositivo ovunque, quindi le impostazioni restano riservate al kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interrupts {
    Table(InterruptTable),
    Single(SingleInterrupt),
}

impl Interrupts {
    /// Preferisce la tabella. Spegne entrambi i tipi, che il firmware può aver lasciato attivi: usarli
    /// insieme non è permesso.
    pub(crate) fn read(
        configuration: &mut impl Configuration,
        address: Address,
        regions: &[Option<Region>; 6],
    ) -> Option<Self> {
        let single = SingleInterrupt::read(configuration, address);
        if let Some(single) = single {
            single.disconnect(configuration, address);
        }
        let table = InterruptTable::read(configuration, address, regions);
        if let Some(table) = table {
            table.set_enabled(configuration, address, false);
        }
        table.map(Self::Table).or(single.map(Self::Single))
    }

    /// Interrupt distinti che si possono collegare.
    #[must_use]
    pub fn count(&self) -> u16 {
        match self {
            Self::Table(table) => table.count,
            Self::Single(_) => 1,
        }
    }

    pub fn disable(&self, configuration: &mut impl Configuration, address: Address) {
        match self {
            Self::Table(table) => table.set_enabled(configuration, address, false),
            Self::Single(single) => single.disconnect(configuration, address),
        }
    }
}

/// Interrupt impostato nella configurazione (MSI). Un dispositivo può prevederne più di uno, ma con lo
/// stesso indirizzo e valori consecutivi: se ne usa uno solo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SingleInterrupt {
    capability: u16,
    /// L'indirizzo occupa due registri.
    is_wide: bool,
    /// Il dispositivo ha un registro per sospendere gli interrupt.
    is_maskable: bool,
}

impl SingleInterrupt {
    const ENABLED: u32 = 1 << 16;
    /// Quanti interrupt distinti sono permessi: zero ne indica uno.
    const COUNT: u32 = 0b111 << 20;

    fn read(configuration: &mut impl Configuration, address: Address) -> Option<Self> {
        const IDENTIFIER: u8 = 0x05;
        const WIDE: u32 = 1 << 23;
        const MASKABLE: u32 = 1 << 24;
        let capability = find_capability(configuration, address, IDENTIFIER)?;
        let control = configuration.read(address, capability);
        let single = Self {
            capability,
            is_wide: control & WIDE != 0,
            is_maskable: control & MASKABLE != 0,
        };
        let end = if single.is_maskable { 8 } else { 4 };
        (single.value_register() + end <= CAPABILITIES_END).then_some(single)
    }

    fn value_register(&self) -> u16 {
        self.capability + if self.is_wide { 12 } else { 8 }
    }

    /// Fa scrivere al dispositivo `value` in `target` a ogni interrupt. Falso se non può raggiungere
    /// quell'indirizzo.
    #[must_use]
    pub fn connect(
        &self,
        configuration: &mut impl Configuration,
        address: Address,
        target: u64,
        value: u16,
    ) -> bool {
        let high = (target >> 32) as u32;
        if high != 0 && !self.is_wide {
            return false;
        }
        self.disconnect(configuration, address);
        configuration.write(address, self.capability + 4, target as u32);
        if self.is_wide {
            configuration.write(address, self.capability + 8, high);
        }
        let register = self.value_register();
        let other = configuration.read(address, register) & 0xffff_0000;
        configuration.write(address, register, other | u32::from(value));
        if self.is_maskable {
            configuration.write(address, register + 4, 0);
        }
        let control = configuration.read(address, self.capability) & !Self::COUNT;
        configuration.write(address, self.capability, control | Self::ENABLED);
        configuration.read(address, self.capability);
        true
    }

    fn disconnect(&self, configuration: &mut impl Configuration, address: Address) {
        let control = configuration.read(address, self.capability);
        configuration.write(address, self.capability, control & !Self::ENABLED);
        // La lettura garantisce che la scrittura sia arrivata.
        configuration.read(address, self.capability);
    }
}

/// Byte di ogni voce della tabella.
pub const ENTRY_SIZE: u64 = 16;
/// Valore dell'ultima parola di una voce spenta.
pub const ENTRY_MASKED: u32 = 1;

/// Tabella degli interrupt inviati come messaggi (MSI-X).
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

    fn read(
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
