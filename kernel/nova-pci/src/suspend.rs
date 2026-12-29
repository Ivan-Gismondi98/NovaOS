use crate::{Address, Configuration, EXPRESS, Function, Kind, find_capability, register};

/// Registri di una funzione da riscrivere dopo la sospensione del computer, che li azzera.
///
/// Non comprende gli interrupt: li collega di nuovo chi usa la funzione.
#[derive(Clone, Copy, Debug)]
pub struct SuspendedConfiguration {
    address: Address,
    is_bridge: bool,
    command: u16,
    header: [u32; 16],
    /// Posizione della funzionalità PCI Express e registri di controllo di funzione, collegamento, alloggiamento e
    /// porta principale.
    express: Option<(u16, [u16; 4])>,
}

impl SuspendedConfiguration {
    /// Registri della prima parte, uguale per tutti, esclusi quelli in sola lettura.
    const DEVICE: &[u16] = &[
        0x0c, 0x10, 0x14, 0x18, 0x1c, 0x20, 0x24, 0x28, 0x2c, 0x30, 0x3c,
    ];
    const BRIDGE: &[u16] = &[
        0x0c, 0x10, 0x14, 0x18, 0x1c, 0x20, 0x24, 0x28, 0x2c, 0x30, 0x38, 0x3c,
    ];
    const CONTROLS: [u16; 4] = [0x08, 0x10, 0x18, 0x1c];

    /// `None` per la funzione che rappresenta il processore sul bus: la prepara il firmware anche al risveglio.
    pub fn read(configuration: &mut impl Configuration, function: &Function) -> Option<Self> {
        const HOST: (u8, u8) = (0x06, 0x00);
        if (function.class, function.subclass) == HOST {
            return None;
        }
        let address = function.address;
        let mut header = [0; 16];
        for (offset, value) in (0..).step_by(4).zip(&mut header) {
            *value = configuration.read(address, offset);
        }
        let express = find_capability(configuration, address, EXPRESS).map(|start| {
            let read = |offset| configuration.read(address, start + offset) as u16;
            (start, Self::CONTROLS.map(read))
        });
        Some(Self {
            address,
            is_bridge: function.kind != Kind::Device,
            command: header[usize::from(register::COMMAND / 4)] as u16,
            header,
            express,
        })
    }

    /// Rimette i valori. I collegamenti vanno ripristinati prima di ciò che c'è oltre. Falso se la funzione non risponde.
    pub fn restore(&self, configuration: &mut impl Configuration) -> bool {
        /// Contiene anche segnalazioni, che si azzerano scrivendo uno.
        const PORTS: u16 = 0x1c;
        let address = self.address;
        if configuration.read(address, register::IDENTITY) != self.header[0] {
            return false;
        }
        configuration.write(address, register::COMMAND, 0);
        let offsets = if self.is_bridge {
            Self::BRIDGE
        } else {
            Self::DEVICE
        };
        for offset in offsets {
            let mut value = self.header[usize::from(offset / 4)];
            if self.is_bridge && *offset == PORTS {
                value &= 0xffff;
            }
            configuration.write(address, *offset, value);
        }
        if let Some((start, controls)) = self.express {
            // Gli ultimi due esistono solo nei collegamenti.
            let count = if self.is_bridge { 4 } else { 2 };
            for (offset, value) in Self::CONTROLS.into_iter().zip(controls).take(count) {
                configuration.write(address, start + offset, value.into());
            }
        }
        configuration.write(address, register::COMMAND, self.command.into());
        configuration.read(address, register::COMMAND);
        true
    }
}
