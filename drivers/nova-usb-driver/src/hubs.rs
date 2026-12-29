//! Concentratori collegati e stato delle loro porte.

use nova_driver::Error;
use nova_registers::Registers;
use nova_usb::{Configuration, Endpoint, HUB_CLASS, Transfer};
use nova_xhci::{Location, PAGE, Port, Ring, Work, address_of};

use crate::controller::Controller;
use crate::host::{PortState, Shared, allocate};

/// Concentratori usati insieme, al massimo.
pub(crate) const MAX_HUBS: usize = 4;
/// Porte di un concentratore, più il posto zero per il concentratore stesso.
const PLACES: usize = Location::MAX_PORTS as usize + 1;
/// Ogni concentratore ha una pagina: la coda, poi lo spazio per l'elenco delle porte cambiate.
const RING: usize = 1024;

/// Porta che nessuno sta usando.
const EMPTY: Port = Port {
    is_connected: false,
    has_changed: false,
    is_enabled: false,
    is_reset: false,
    speed: None,
};

pub(crate) struct Hub {
    /// Numero del dispositivo.
    pub(crate) slot: u8,
    pub(crate) location: Location,
    pub(crate) is_version_3: bool,
    /// Porte utilizzabili, zero finché non sono state accese.
    pub(crate) ports: u8,
    pub(crate) endpoint: Endpoint,
    ring: Ring,
    memory: Registers,
    /// Indirizzo di `memory` per il controller.
    address: u64,
    /// Lavoro in corso, zero se non si aspettano avvisi.
    work: u64,
    /// Porte da esaminare, una per bit. Il primo riguarda il concentratore.
    changed: u16,
    states: [PortState; PLACES],
    /// Ultimo stato letto di ogni porta.
    known: [Port; PLACES],
}

impl Hub {
    /// Prossima porta da esaminare, o zero per il concentratore.
    pub(crate) fn take_change(&mut self) -> Option<u8> {
        let port = self.changed.trailing_zeros();
        self.changed &= self.changed.wrapping_sub(1);
        (port < u16::BITS).then_some(port as u8)
    }

    /// Tutte le porte sono accese e vanno esaminate.
    pub(crate) fn begin(&mut self, ports: u8) {
        self.ports = ports.min(Location::MAX_PORTS);
        self.changed = self.places();
    }

    fn places(&self) -> u16 {
        u16::MAX >> (u32::from(Location::MAX_PORTS) - u32::from(self.ports))
    }

    /// Aspetta i prossimi cambiamenti.
    pub(crate) fn watch(&mut self, controller: &Controller) {
        if self.work != 0 {
            return;
        }
        let length = self.endpoint.packet.min((PAGE - RING) as u16);
        // SAFETY: nessun riferimento Rust indica lo spazio, che si legge solo a trasferimento concluso. C'è al massimo
        // un lavoro in corso.
        self.work = unsafe { self.ring.push(Work::transfer(self.address, length.into())) };
        controller.notify(self.slot, address_of(&self.endpoint));
    }
}

pub(crate) struct Hubs {
    shared: Shared,
    /// Posizione della prima pagina in `shared`.
    start: usize,
    list: &'static mut [Option<Hub>; MAX_HUBS],
}

impl Hubs {
    pub(crate) fn new(shared: Shared, start: usize) -> Result<Self, Error> {
        Ok(Self {
            shared,
            start,
            list: allocate()?,
        })
    }

    /// Riserva un posto a un concentratore. Falso se i posti sono finiti.
    pub(crate) fn add(
        &mut self,
        slot: u8,
        location: Location,
        endpoint: Endpoint,
        is_version_3: bool,
    ) -> Result<bool, Error> {
        let Some(index) = self.list.iter().position(Option::is_none) else {
            return Ok(false);
        };
        let start = self.start + index * PAGE;
        let (ring, ring_address) = self.shared.part(start, RING)?;
        let (memory, address) = self.shared.part(start + RING, PAGE - RING)?;
        self.list[index] = Some(Hub {
            slot,
            location,
            is_version_3,
            ports: 0,
            endpoint,
            ring: Ring::new(ring, ring_address),
            memory,
            address,
            work: 0,
            changed: 0,
            states: [PortState::default(); PLACES],
            known: [EMPTY; PLACES],
        });
        Ok(true)
    }

    pub(crate) fn remove(&mut self, slot: u8) {
        for place in self.list.iter_mut() {
            place.take_if(|hub| hub.slot == slot);
        }
    }

    pub(crate) fn of(&self, slot: u8) -> Option<&Hub> {
        self.iter().find(|hub| hub.slot == slot)
    }

    pub(crate) fn of_mut(&mut self, slot: u8) -> Option<&mut Hub> {
        let mut hubs = self.list.iter_mut().flatten();
        hubs.find(|hub| hub.slot == slot)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Hub> {
        self.list.iter().flatten()
    }

    /// Coda del concentratore di un dispositivo, da descrivere al controller.
    pub(crate) fn endpoints(&self, slot: u8) -> impl Iterator<Item = (Endpoint, &Ring)> {
        self.of(slot)
            .map(|hub| (hub.endpoint, &hub.ring))
            .into_iter()
    }

    /// Concentratore con porte da esaminare: numero e posto.
    pub(crate) fn changed(&self) -> impl Iterator<Item = (u8, Location)> {
        let hubs = self.iter().filter(|hub| hub.changed != 0);
        hubs.map(|hub| (hub.slot, hub.location))
    }

    /// Un concentratore ha inviato l'elenco delle porte cambiate. Falso se il lavoro non è suo.
    pub(crate) fn receive(&mut self, slot: u8, work: u64) -> bool {
        let Some(hub) = self.of_mut(slot).filter(|hub| hub.work == work) else {
            return false;
        };
        hub.work = 0;
        let mut data = [0; 2];
        let length = data.len().min(hub.endpoint.packet.into());
        hub.memory.read_bytes(0, &mut data[..length]);
        // Restano solo le porte esistenti. Senza nessuna si torna comunque ad aspettare.
        hub.changed |= u16::from_le_bytes(data) & hub.places() | 1;
        true
    }

    fn at(&mut self, location: Location) -> Option<(&mut Hub, usize)> {
        let (parent, port) = location.parent()?;
        let mut hubs = self.list.iter_mut().flatten();
        let hub = hubs.find(|hub| hub.location == parent)?;
        Some((hub, port.into()))
    }

    pub(crate) fn known_state(&self, location: Location) -> Option<PortState> {
        let (parent, port) = location.parent()?;
        let hub = self.iter().find(|hub| hub.location == parent)?;
        Some(hub.states[usize::from(port)])
    }

    pub(crate) fn state(&mut self, location: Location) -> Option<&mut PortState> {
        let (hub, port) = self.at(location)?;
        Some(&mut hub.states[port])
    }

    /// Ultimo stato letto di una porta. Una sconosciuta è vuota.
    pub(crate) fn port(&self, location: Location) -> Port {
        let known = location.parent().and_then(|(parent, port)| {
            let hub = self.iter().find(|hub| hub.location == parent)?;
            Some(hub.known[usize::from(port)])
        });
        known.unwrap_or(EMPTY)
    }

    pub(crate) fn set_port(&mut self, location: Location, port: Port) {
        if let Some((hub, index)) = self.at(location) {
            hub.known[index] = port;
        }
    }
}

/// Canale con cui un concentratore indica le porte cambiate. Assente per gli altri dispositivi.
pub(crate) fn find_hub(configuration: &Configuration<'_>) -> Option<Endpoint> {
    let mut interfaces = configuration.interfaces();
    let interface = interfaces.find(|interface| interface.class[0] == HUB_CLASS)?;
    let mut endpoints = interface.endpoints.into_iter().flatten();
    endpoints.find(|endpoint| endpoint.is_input && endpoint.transfer == Transfer::Interrupt)
}
