//! Schede che restano ferme finché un amministratore non le autorizza.
//!
//! Vale per ogni scheda in un alloggiamento da cui si può togliere a computer acceso, anche se c'era già all'avvio. Non
//! ha un driver e non raggiunge la memoria: se ne legge soltanto l'identità.

use alloc::vec::Vec;
use core::time::Duration;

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
    /// Contiene il disco del sistema.
    pub(crate) is_system: bool,
    pub(crate) serial: Option<u64>,
    /// L'autorizzazione è permanente.
    pub(crate) is_known: bool,
    /// I suoi dischi non si usano più: il gestore dei dispositivi la sta restituendo.
    pub(crate) is_released: bool,
    /// Quando smettere di attendere i suoi dischi, in [`State::Closing`].
    pub(crate) deadline: Duration,
    /// Numeri e identità, vedere [`Owned::number`].
    pub(crate) functions: Vec<(u32, Identity)>,
}

impl Card {
    fn describe(&self) -> access::Card {
        let functions = self.identities();
        access::Card {
            id: self.id,
            state: self.state,
            has_serial: self.serial.is_some(),
            is_known: self.is_known,
            is_system: self.is_system,
            functions: core::array::from_fn(|index| functions.get(index).copied()),
        }
    }

    pub(crate) fn identities(&self) -> Vec<Function> {
        let functions = self.functions.iter();
        let functions = functions.map(|(_, identity)| Function {
            vendor: identity.vendor,
            model: identity.device,
            class: identity.class,
            subclass: identity.subclass,
        });
        functions.collect()
    }

    /// Vero se nessun driver la usa.
    fn is_idle(&self) -> bool {
        matches!(
            self.state,
            State::Waiting | State::Refused | State::NotIsolated
        )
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
            is_system: false,
            serial: serial(owned),
            is_known: false,
            is_released: false,
            deadline: Duration::ZERO,
            functions: [function].into(),
        });
    }

    pub(crate) fn get(&self, index: u32) -> Option<access::Card> {
        self.list.get(index as usize).map(Card::describe)
    }

    pub(crate) fn find(&mut self, id: u32) -> Option<&mut Card> {
        self.list.iter_mut().find(|card| card.id == id)
    }

    /// Numero dell'ultima scheda arrivata, anche se non c'è più.
    pub(crate) fn last(&self) -> u32 {
        self.last
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Card> {
        self.list.iter()
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Card> {
        self.list.iter_mut()
    }

    /// Scheda di cui fa parte un dispositivo, zero se non si può togliere.
    pub(crate) fn of(&self, number: u32) -> u32 {
        let card = self.list.iter().find(|card| {
            let mut functions = card.functions.iter();
            functions.any(|function| function.0 == number)
        });
        card.map_or(0, |card| card.id)
    }

    /// Vero se i dischi di questa scheda si possono usare. Zero indica un dispositivo che non si può togliere.
    pub(crate) fn is_usable(&self, id: u32) -> bool {
        let mut cards = self.list.iter();
        id == 0 || cards.any(|card| card.id == id && card.state == State::Allowed)
    }

    /// Vero se nessun'altra scheda collegata ha lo stesso numero di serie: altrimenti non serve a riconoscerla.
    pub(crate) fn is_unique(&self, serial: u64) -> bool {
        let cards = self.list.iter();
        cards.filter(|card| card.serial == Some(serial)).count() == 1
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Dispositivi fermi.
    pub(crate) fn idle(&self) -> impl Iterator<Item = &(u32, Identity)> {
        let cards = self.list.iter();
        let cards = cards.filter(|card| card.is_idle());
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
        let cards = cards.filter(|card| card.is_idle());
        let numbers = cards.filter_map(|card| Some(card.functions.first()?.0));
        let owned = numbers
            .take(MAX_WAITED)
            .filter_map(|number| devices.iter().find(|owned| owned.number == number));
        owned.map(|owned| &owned.device.0)
    }
}

/// Tutti i dispositivi di una scheda hanno lo stesso numero di serie: basta leggere il primo.
fn serial(owned: &Owned) -> Option<u64> {
    nova_device_access::serial(|offset| owned.device.read_configuration(offset).ok())
}
