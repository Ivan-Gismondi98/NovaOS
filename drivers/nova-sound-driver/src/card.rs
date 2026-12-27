//! Ciò che ogni scheda ha in comune, e scelta di quella giusta.

use nova_driver::Error;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_sound_server::Card;

use crate::hda::HdaCard;
use crate::virtio::VirtioCard;

/// Oggetti segnalati da una scheda.
pub(crate) type Events<'a> = [Option<&'a Handle>; 2];

pub(crate) trait Device: Card {
    fn events(&self) -> Events<'_>;

    /// Lavoro indipendente dai client, dopo ogni segnale.
    fn update(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

#[expect(
    clippy::large_enum_variant,
    reason = "ne esiste uno solo, per tutta la vita del driver"
)]
pub(crate) enum AnyCard {
    Virtio(VirtioCard),
    Hda(HdaCard),
}

impl AnyCard {
    pub(crate) fn start(control: Control) -> Result<Self, Error> {
        // Classe, sottoclasse, interfaccia e revisione.
        let [_, _, subclass, class] = control.read_configuration(8)?.to_le_bytes();
        Ok(if [class, subclass] == nova_hda::CLASS {
            Self::Hda(HdaCard::start(control)?)
        } else {
            Self::Virtio(VirtioCard::start(control)?)
        })
    }

    pub(crate) fn get(&mut self) -> &mut dyn Device {
        match self {
            Self::Virtio(card) => card,
            Self::Hda(card) => card,
        }
    }

    pub(crate) fn events(&self) -> Events<'_> {
        match self {
            Self::Virtio(card) => card.events(),
            Self::Hda(card) => card.events(),
        }
    }
}
