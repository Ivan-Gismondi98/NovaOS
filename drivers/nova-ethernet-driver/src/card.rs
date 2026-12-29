//! Ciò che una scheda deve saper fare, e scelta di quella giusta.

use core::time::Duration;

use nova_driver::Error;
use nova_ethernet::MAX_PACKET;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;

use crate::intel::IntelCard;
use crate::realtek::RealtekCard;
use crate::virtio::VirtioCard;

/// Pacchetti in ogni coda della scheda, al massimo.
pub(crate) const COUNT: usize = 64;

/// Oggetti segnalati da una scheda.
pub(crate) type Events<'a> = [Option<&'a Handle>; 3];

pub(crate) trait Card {
    fn address(&self) -> [u8; 6];

    fn is_connected(&self) -> bool;

    /// Al massimo tre oggetti, senza posti vuoti in mezzo.
    fn events(&self) -> Events<'_>;

    /// È stato segnalato l'oggetto di [`Self::events`] in quella posizione. Vero se il cavo può essere cambiato.
    fn signaled(&mut self, event: usize) -> bool;

    /// Copia il prossimo pacchetto ricevuto e ne restituisce la lunghezza, che la scheda può aver scelto a caso.
    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Result<Option<usize>, Error>;

    /// Restituisce alla scheda i posti dei pacchetti letti.
    fn finish_receiving(&mut self) -> Result<(), Error>;

    fn has_room(&mut self) -> Result<bool, Error>;

    /// Prepara un pacchetto, che parte con [`Self::finish_sending`]. Deve esserci posto.
    fn send(&mut self, packet: &[u8]) -> Result<(), Error>;

    fn finish_sending(&mut self);
}

#[expect(
    clippy::large_enum_variant,
    reason = "ne esiste uno solo, per tutta la vita del driver"
)]
pub(crate) enum AnyCard {
    Virtio(VirtioCard),
    Intel(IntelCard),
    Realtek(RealtekCard),
}

impl AnyCard {
    pub(crate) fn start(control: Control) -> Result<Self, Error> {
        let [vendor, device] = {
            let identity = control.read_configuration(0)?;
            [identity as u16, (identity >> 16) as u16]
        };
        let model = nova_intel_ethernet::Model::of(device);
        Ok(match model {
            Some(model) if vendor == nova_intel_ethernet::VENDOR => {
                Self::Intel(IntelCard::start(control, model)?)
            }
            _ if vendor == nova_realtek_ethernet::VENDOR => {
                Self::Realtek(RealtekCard::start(control, device)?)
            }
            _ => Self::Virtio(VirtioCard::start(control)?),
        })
    }

    pub(crate) fn get(&mut self) -> &mut dyn Card {
        match self {
            Self::Virtio(card) => card,
            Self::Intel(card) => card,
            Self::Realtek(card) => card,
        }
    }

    pub(crate) fn events(&self) -> Events<'_> {
        match self {
            Self::Virtio(card) => card.events(),
            Self::Intel(card) => card.events(),
            Self::Realtek(card) => card.events(),
        }
    }

    /// Quando controllare di nuovo una scheda che non può avvisare.
    pub(crate) fn deadline(&self) -> Option<Duration> {
        match self {
            Self::Virtio(_) | Self::Intel(_) => None,
            Self::Realtek(card) => card.deadline(),
        }
    }
}
