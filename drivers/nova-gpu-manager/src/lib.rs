//! NOVA GPU Manager: riconosce le schede grafiche e sceglie con quale mostrare lo schermo.
//!
//! È una libreria di `nova-system`, che possiede i dispositivi e avvia i driver: un programma separato avrebbe
//! bisogno degli stessi privilegi. Il disegno avviene sul processore, quindi non assegna ancora memoria o lavoro
//! alle schede.

#![no_std]
#![forbid(unsafe_code)]

use nova_driver_manifest::{Identity, Manifest};

/// Classe PCI dei dispositivi che mostrano immagini.
const DISPLAY: u8 = 0x03;

/// Che cosa si può fare con una scheda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    /// Un driver del suo modello: più schermi, risoluzione modificabile, puntatore proprio.
    Native,
    /// Solo lo schermo preparato dal firmware, a risoluzione fissa.
    Firmware,
}

/// Driver che può mostrare lo schermo.
#[derive(Clone, Copy, Debug)]
pub struct Driver {
    pub manifest: &'static Manifest<'static>,
    /// Nome del suo programma.
    pub program: &'static str,
    pub support: Support,
}

/// Vero se il dispositivo è una scheda grafica, anche senza un driver.
#[must_use]
pub fn is_card(identity: Identity) -> bool {
    identity.class == DISPLAY
}

/// Schede trovate, divise per driver.
pub struct GpuManager<const N: usize> {
    /// Dal preferito all'ultima riserva, con le schede che lo usano e non sono state abbandonate.
    drivers: [(Driver, u8); N],
}

impl<const N: usize> GpuManager<N> {
    /// `drivers` va dal preferito all'ultima riserva.
    #[must_use]
    pub fn new(drivers: [Driver; N]) -> Self {
        Self {
            drivers: drivers.map(|driver| (driver, 0)),
        }
    }

    /// Aggiunge un dispositivo. Restituisce ciò che si può farne, `None` se nessun driver lo riconosce.
    pub fn add(&mut self, identity: Identity) -> Option<Support> {
        let (driver, cards) = self
            .drivers
            .iter_mut()
            .find(|(driver, _)| driver.manifest.suitability(identity).is_some())?;
        *cards = cards.saturating_add(1);
        Some(driver.support)
    }

    /// Driver da avviare: anche quelli di riserva, che devono essere pronti se il preferito si interrompe.
    pub fn needed(&self) -> impl Iterator<Item = &Driver> {
        self.drivers
            .iter()
            .filter(|(_, cards)| *cards > 0)
            .map(|(driver, _)| driver)
    }

    /// Driver che mostra lo schermo.
    #[must_use]
    pub fn current(&self) -> Option<&Driver> {
        self.needed().next()
    }

    /// Una scheda non è più utilizzabile, perché il suo driver continua a interrompersi. Restituisce vero se il
    /// driver era di una scheda grafica.
    pub fn abandon(&mut self, name: &str) -> bool {
        let driver = self
            .drivers
            .iter_mut()
            .find(|(driver, cards)| driver.manifest.name == name && *cards > 0);
        if let Some((_, cards)) = driver {
            *cards -= 1;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use nova_driver_manifest::{FRAMEWORK, Match, architecture};

    use super::*;

    const VIRTIO: Identity = Identity {
        vendor: 0x1af4,
        device: 0x1050,
        class: DISPLAY,
        subclass: 0x80,
    };
    const VGA: Identity = Identity {
        vendor: 0x1234,
        device: 0x1111,
        class: DISPLAY,
        subclass: 0,
    };
    const NETWORK: Identity = Identity { class: 2, ..VIRTIO };

    const fn manifest(name: &'static str, device: Match) -> Manifest<'static> {
        Manifest {
            name,
            version: [0, 1, 0],
            framework: FRAMEWORK,
            architectures: architecture::CURRENT,
            devices: [Some(device), None, None, None],
            memory_access: false,
            is_realtime: false,
            pages: 1,
            response_limit: 1000,
        }
    }

    static NATIVE: Manifest<'_> = manifest(
        "schermo",
        Match::Model {
            vendor: VIRTIO.vendor,
            device: VIRTIO.device,
        },
    );
    static FIRMWARE: Manifest<'_> = manifest(
        "schermo-avvio",
        Match::Class {
            class: DISPLAY,
            subclass: 0,
        },
    );

    fn manager(cards: &[Identity]) -> GpuManager<2> {
        let mut manager = GpuManager::new([
            Driver {
                manifest: &NATIVE,
                program: "driver-schermo",
                support: Support::Native,
            },
            Driver {
                manifest: &FIRMWARE,
                program: "driver-schermo-avvio",
                support: Support::Firmware,
            },
        ]);
        for card in cards {
            manager.add(*card);
        }
        manager
    }

    fn current(manager: &GpuManager<2>) -> Option<&str> {
        manager.current().map(|driver| driver.manifest.name)
    }

    #[test]
    fn native_driver_is_preferred() {
        for cards in [[VGA, VIRTIO], [VIRTIO, VGA]] {
            let manager = manager(&cards);
            assert_eq!(current(&manager), Some("schermo"));
            assert_eq!(manager.needed().count(), 2);
        }
        assert_eq!(current(&manager(&[VGA])), Some("schermo-avvio"));
        assert_eq!(current(&manager(&[])), None);
    }

    #[test]
    fn unknown_cards_have_no_support() {
        let other = Identity {
            subclass: 0x80,
            ..VGA
        };
        let mut manager = manager(&[]);
        assert_eq!(manager.add(other), None);
        assert_eq!(manager.add(VGA), Some(Support::Firmware));
        assert!(is_card(other));
        assert!(!is_card(NETWORK));
    }

    #[test]
    fn reserve_replaces_an_abandoned_card() {
        let mut manager = manager(&[VIRTIO, VIRTIO, VGA]);
        assert!(!manager.abandon("disco"));
        assert!(manager.abandon("schermo"));
        assert_eq!(current(&manager), Some("schermo"));
        assert!(manager.abandon("schermo"));
        assert_eq!(current(&manager), Some("schermo-avvio"));
        assert!(!manager.abandon("schermo"));
        assert!(manager.abandon("schermo-avvio"));
        assert_eq!(current(&manager), None);
    }
}
