//! Schede che restano ferme finché un amministratore non le autorizza.
//!
//! Vale per ogni scheda in un alloggiamento da cui si può togliere a computer acceso, anche se c'era già all'avvio. Non
//! ha un driver e non raggiunge la memoria: se ne legge soltanto l'identità.

use alloc::vec::Vec;

use nova_device_access_client::{self as access, Function, MAX_FUNCTIONS, State};
use nova_driver_manifest::{Identity, Manifest};
use nova_rt::ipc::Handle;
use nova_startup::{Owned, Resources};

/// Schede in attesa di cui si attende l'uscita: un'attesa accetta un numero limitato di handle. Delle altre ci si accorge
/// al controllo successivo.
const MAX_WAITED: usize = 8;

/// Tutti i dispositivi di un alloggiamento, che si autorizzano insieme.
pub(crate) struct Card {
    pub(crate) id: u32,
    bay: u8,
    pub(crate) state: State,
    /// C'era già all'avvio: può contenere il disco del sistema.
    is_initial: bool,
    /// Il disco del sistema è già stato cercato qui.
    is_searched: bool,
    /// Numeri e identità, vedere [`Owned::number`].
    pub(crate) functions: Vec<(u32, Identity)>,
}

impl Card {
    fn describe(&self) -> access::Card {
        let functions = &self.functions;
        access::Card {
            id: self.id,
            state: self.state,
            functions: core::array::from_fn(|index| {
                let (_, identity) = functions.get(index)?;
                Some(Function {
                    vendor: identity.vendor,
                    model: identity.device,
                    class: identity.class,
                    subclass: identity.subclass,
                })
            }),
        }
    }

    pub(crate) fn suits(&self, drivers: &[&Manifest<'_>]) -> bool {
        let mut functions = self.functions.iter();
        functions.any(|(_, identity)| {
            let mut drivers = drivers.iter();
            drivers.any(|driver| driver.suitability(*identity).is_some())
        })
    }
}

#[derive(Default)]
pub(crate) struct Cards {
    list: Vec<Card>,
    last: u32,
}

impl Cards {
    /// Aggiunge un dispositivo alla scheda di cui fa parte.
    pub(crate) fn add(&mut self, owned: &Owned, identity: Identity) {
        let state = if owned.is_isolated {
            State::Waiting
        } else {
            State::NotIsolated
        };
        // Una scheda già decisa non può ricevere altri dispositivi: chi l'ha autorizzata non li ha visti.
        let card = self.list.iter_mut().find(|card| {
            card.bay == owned.bay && card.state == state && card.functions.len() < MAX_FUNCTIONS
        });
        let function = (owned.number, identity);
        if let Some(card) = card {
            card.functions.push(function);
            return;
        }
        self.last += 1;
        self.list.push(Card {
            id: self.last,
            bay: owned.bay,
            state,
            is_initial: !owned.is_late,
            is_searched: false,
            functions: [function].into(),
        });
    }

    pub(crate) fn get(&self, index: u32) -> Option<access::Card> {
        self.list.get(index as usize).map(Card::describe)
    }

    pub(crate) fn find(&mut self, id: u32) -> Option<&mut Card> {
        self.list.iter_mut().find(|card| card.id == id)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Dispositivi fermi.
    pub(crate) fn idle(&self) -> impl Iterator<Item = &(u32, Identity)> {
        let cards = self.list.iter();
        let cards = cards.filter(|card| card.state != State::Allowed);
        cards.flat_map(|card| &card.functions)
    }

    /// Prossima scheda in cui cercare il disco del sistema, tra quelle adatte a uno di questi driver. Senza isolamento vale
    /// lo stesso: altrimenti il computer da cui è partito non potrebbe usarlo.
    pub(crate) fn next_searched(&mut self, drivers: &[&Manifest<'_>]) -> Option<u32> {
        let card = self.list.iter_mut().find(|card| {
            card.is_initial
                && !card.is_searched
                && card.state != State::Allowed
                && card.suits(drivers)
        })?;
        card.is_searched = true;
        Some(card.id)
    }

    /// Toglie dall'elenco le schede che non ci sono più, e dice se ce n'erano.
    pub(crate) fn forget_removed(&mut self, resources: &Resources) -> bool {
        let count = self.list.len();
        self.list.retain(|card| {
            let mut functions = card.functions.iter();
            functions.all(|(number, _)| resources.is_present(*number))
        });
        self.list.len() < count
    }

    /// Da attendere per sapere quando una scheda ferma viene tolta: delle altre avvisa il gestore dei dispositivi.
    pub(crate) fn handles<'a>(
        &'a self,
        devices: &'a [Owned],
    ) -> impl Iterator<Item = &'a Handle> + 'a {
        let cards = self.list.iter();
        let cards = cards.filter(|card| card.state != State::Allowed);
        let numbers = cards.filter_map(|card| Some(card.functions.first()?.0));
        let owned = numbers
            .take(MAX_WAITED)
            .filter_map(|number| devices.iter().find(|owned| owned.number == number));
        owned.map(|owned| &owned.device.0)
    }
}
