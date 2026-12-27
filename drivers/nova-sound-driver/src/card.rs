//! Ciò che una scheda deve saper fare, e scelta di quella giusta.

use nova_driver::Error;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_sound::{Broken, Direction};
use nova_sound_port::{Receiver, Sender};

use crate::hda::HdaCard;
use crate::virtio::VirtioCard;

/// Oggetti segnalati da una scheda.
pub(crate) type Events<'a> = [Option<&'a Handle>; 2];

/// L'errore interno è del client, che perde la porta. Quello esterno è della scheda, e termina il driver.
pub(crate) type Moved = Result<Result<(), Broken>, Error>;

pub(crate) trait Card {
    /// Vero se la scheda ha un'uscita o un ingresso adatto.
    fn has(&self, direction: Direction) -> bool;

    fn events(&self) -> Events<'_>;

    /// Prepara una direzione. Falso se la scheda rifiuta.
    fn open(&mut self, direction: Direction) -> Result<bool, Error>;

    /// Interrompe il suono di una direzione preparata.
    fn close(&mut self, direction: Direction) -> Result<(), Error>;

    /// Affida alla scheda i periodi del client e conclude quelli suonati.
    fn play(&mut self, port: &mut Receiver) -> Moved;

    /// Consegna al client i periodi registrati.
    fn record(&mut self, port: &mut Sender) -> Moved;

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

    pub(crate) fn get(&mut self) -> &mut dyn Card {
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
