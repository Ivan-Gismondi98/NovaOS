use crate::{Address, Configuration, Function, Kind, find_capability, register};

/// Registri da riscrivere dopo un ripristino: regioni, memoria di avvio, linea di interrupt.
const REGISTERS: [u16; 9] = [0x0c, 0x10, 0x14, 0x18, 0x1c, 0x20, 0x24, 0x30, 0x3c];

/// Come riportare una funzione allo stato iniziale senza spegnere le altre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    /// La funzione sa farlo da sola (FLR).
    Function,
    /// Lo fa il collegamento indicato per tutto il suo bus, che non contiene altro.
    Bus(Address),
}

/// Configurazione di una funzione che si può riportare allo stato iniziale.
///
/// Il ripristino interrompe anche i trasferimenti DMA in corso, cosa che spegnere il solo accesso
/// alla memoria non garantisce.
#[derive(Clone, Copy, Debug)]
pub struct SavedConfiguration {
    method: Method,
    /// Posizione della funzionalità PCI Express.
    express: u16,
    control: u16,
    registers: [u32; REGISTERS.len()],
}

impl SavedConfiguration {
    const CONTROL: u16 = 8;
    const RESET: u16 = 1 << 15;
    const PENDING: u32 = 1 << 21;

    /// `None` se la funzione non prevede il ripristino. `all` sono tutte le funzioni del computer.
    pub fn read(
        configuration: &mut impl Configuration,
        address: Address,
        all: &[Function],
    ) -> Option<Self> {
        const EXPRESS: u8 = 0x10;
        const RESET_SUPPORTED: u32 = 1 << 28;
        // Senza questa funzionalità potrebbe trovarsi dietro un collegamento che non ripristina il bus come previsto.
        let express = find_capability(configuration, address, EXPRESS)?;
        let method = if configuration.read(address, express + 4) & RESET_SUPPORTED != 0 {
            Method::Function
        } else {
            Method::Bus(own_bridge(address, all)?)
        };
        let control = configuration.read(address, express + Self::CONTROL) as u16;
        Some(Self {
            method,
            express,
            control: control & !Self::RESET,
            registers: REGISTERS.map(|offset| configuration.read(address, offset)),
        })
    }

    /// Indica se il dispositivo attende ancora risposte alle proprie letture.
    pub fn is_busy(&self, configuration: &mut impl Configuration, address: Address) -> bool {
        configuration.read(address, self.express + Self::CONTROL) & Self::PENDING != 0
    }

    /// Avvia il ripristino. Dopo almeno 1 ms va chiamata [`Self::finish_reset`].
    pub fn start_reset(&self, configuration: &mut impl Configuration, address: Address) {
        match self.method {
            Method::Function => {
                let value = self.control | Self::RESET;
                configuration.write(address, self.express + Self::CONTROL, value.into());
            }
            Method::Bus(bridge) => reset_bus(configuration, bridge, true),
        }
    }

    /// Lascia ripartire il dispositivo. Per altri 100 ms non va usato.
    pub fn finish_reset(&self, configuration: &mut impl Configuration) {
        if let Method::Bus(bridge) = self.method {
            reset_bus(configuration, bridge, false);
        }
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

/// Collegamento che porta solo alla funzione indicata.
fn own_bridge(address: Address, all: &[Function]) -> Option<Address> {
    let mut neighbours = all.iter().filter(|other| other.address.bus == address.bus);
    if neighbours.any(|other| other.address != address) {
        return None;
    }
    let mut bridges = all
        .iter()
        .filter(|other| other.kind == Kind::Bridge(address.bus));
    bridges.next().map(|bridge| bridge.address)
}

/// Comincia o termina il ripristino del bus a cui porta un collegamento.
fn reset_bus(configuration: &mut impl Configuration, bridge: Address, is_active: bool) {
    /// Parola che contiene il controllo del collegamento, e suo bit per il ripristino.
    const CONTROL: u16 = 0x3c;
    const RESET: u32 = 1 << 22;
    let value = configuration.read(bridge, CONTROL) & !RESET;
    let state = if is_active { RESET } else { 0 };
    configuration.write(bridge, CONTROL, value | state);
    // La lettura garantisce che la scrittura sia arrivata.
    configuration.read(bridge, CONTROL);
}
