//! Descrizioni dei dispositivi per il controller.

use nova_registers::Registers;
use nova_usb::{Endpoint, Hub, Transfer};

use crate::{Controller, Location, Ring};

/// Posto del canale di controllo.
const CONTROL: u8 = 1;
/// Tentativi per ogni pacchetto (`CErr`).
const ATTEMPTS: u32 = 3 << 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Speed {
    Full = 1,
    Low = 2,
    High = 3,
    Super = 4,
    SuperPlus = 5,
}

impl Speed {
    pub(crate) fn decode(value: u32) -> Option<Self> {
        Some(match value {
            1 => Self::Full,
            2 => Self::Low,
            3 => Self::High,
            4 => Self::Super,
            5 => Self::SuperPlus,
            _ => return None,
        })
    }

    /// Byte di un pacchetto di controllo, prima di leggere quelli dichiarati. Solo a velocità
    /// [`Self::Full`] possono essere diversi.
    #[must_use]
    pub fn control_size(self) -> u16 {
        match self {
            Self::Low | Self::Full => 8,
            Self::High => 64,
            Self::Super | Self::SuperPlus => 512,
        }
    }

    /// Intervallo tra due trasferimenti, come esponente di 2 in unità di 125 microsecondi.
    fn interval(self, endpoint: &Endpoint) -> u32 {
        let value = endpoint.interval.max(1);
        match (endpoint.transfer, self) {
            (Transfer::Bulk | Transfer::Control, _) => 0,
            // Il dispositivo indica i millisecondi: conta la potenza di 2 non superiore.
            (Transfer::Interrupt, Self::Low | Self::Full) => (u32::from(value) * 8).ilog2(),
            (Transfer::Isochronous, Self::Low | Self::Full) => u32::from(value.min(16)) + 2,
            _ => u32::from(value.min(16)) - 1,
        }
    }
}

/// Posto di un canale tra quelli del dispositivo (`DCI`).
#[must_use]
pub fn address_of(endpoint: &Endpoint) -> u8 {
    2 * endpoint.number + u8::from(endpoint.is_input)
}

/// Come il controller raggiunge un dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub location: Location,
    pub speed: Speed,
    /// Numero del concentratore veloce che traduce per un dispositivo lento, e sua porta (`TT`).
    pub translator: Option<(u8, u8)>,
}

impl Place {
    /// Posto di un dispositivo collegato a un concentratore, che si trova in `hub` e ha il numero `slot`.
    #[must_use]
    pub fn behind(hub: &Self, slot: u8, port: u8, speed: Speed) -> Option<Self> {
        let is_slow = matches!(speed, Speed::Low | Speed::Full);
        Some(Self {
            location: hub.location.behind(port)?,
            speed,
            translator: match hub.speed {
                _ if !is_slow => None,
                Speed::High => Some((slot, port)),
                _ => hub.translator,
            },
        })
    }
}

/// Canale descritto al controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    pub transfer: Transfer,
    pub packet: u16,
    pub burst: u8,
    /// Intervallo tra due trasferimenti, come esponente di 2 in unità di 125 microsecondi.
    pub interval: u32,
    /// Indirizzo della coda. Manca se la descrizione corregge solo la dimensione dei pacchetti.
    pub ring: u64,
}

/// Memoria con cui si descrive un dispositivo al controller, per un comando alla volta.
#[derive(Clone, Copy, Debug)]
pub struct Contexts {
    memory: Registers,
    /// Byte di ogni descrizione.
    size: usize,
}

impl Contexts {
    /// Una pagina, che il controller legge durante i comandi.
    ///
    /// # Panics
    ///
    /// Se la memoria è più corta di una pagina.
    #[must_use]
    pub fn new(controller: &Controller, memory: Registers) -> Self {
        assert!(memory.length() >= crate::PAGE);
        Self {
            memory,
            size: controller.context_size(),
        }
    }

    /// Come [`Self::new`], per un controller realizzato con un programma, che la legge con [`Self::device`] e
    /// [`Self::channel`].
    ///
    /// # Panics
    ///
    /// Se la memoria è più corta di una pagina.
    #[must_use]
    pub fn for_program(memory: Registers) -> Self {
        assert!(memory.length() >= crate::PAGE);
        Self { memory, size: 32 }
    }

    /// Posto del dispositivo descritto.
    #[must_use]
    pub fn device(&self) -> Option<Place> {
        let start = self.start(0);
        let read = |offset| self.memory.read::<u32>(start + offset);
        let (first, translator) = (read(0), read(8));
        let [hub, port, ..] = translator.to_le_bytes();
        Some(Place {
            location: Location {
                root: (read(4) >> 16) as u8,
                route: first & 0xf_ffff,
            },
            speed: Speed::decode(first >> 20 & 0xf)?,
            translator: (hub != 0).then_some((hub, port)),
        })
    }

    /// Canale descritto in questo posto, vedere [`address_of`], se c'è.
    #[must_use]
    pub fn channel(&self, place: u8) -> Option<Channel> {
        let is_included = self.memory.read::<u32>(4) & 1 << place != 0;
        if place == 0 || !is_included {
            return None;
        }
        let start = self.start(place);
        let value: u32 = self.memory.read(start + 4);
        let kind = value >> 3 & 7;
        Some(Channel {
            transfer: match kind & 3 {
                0 => Transfer::Control,
                1 => Transfer::Isochronous,
                2 => Transfer::Bulk,
                _ => Transfer::Interrupt,
            },
            packet: (value >> 16) as u16,
            burst: (value >> 8) as u8,
            interval: self.memory.read::<u32>(start) >> 16 & 0xff,
            ring: self.memory.read_u64(start + 8) & !0xf,
        })
    }

    /// Descrive un dispositivo a cui assegnare un indirizzo.
    pub fn describe(&self, place: &Place, control: &Ring) {
        self.clear();
        self.include(0);
        self.include(CONTROL);
        self.write_device(place, CONTROL);
        self.write_control(place.speed.control_size());
        self.write_ring(CONTROL, control);
    }

    /// Descrive la nuova dimensione dei pacchetti di controllo.
    pub fn describe_control(&self, size: u16) {
        self.clear();
        self.include(CONTROL);
        self.write_control(size);
    }

    /// Descrive i canali da aggiungere, ciascuno con la propria coda.
    pub fn describe_endpoints<'a>(
        &self,
        device: &Place,
        endpoints: impl Iterator<Item = (Endpoint, &'a Ring)>,
    ) {
        self.clear();
        self.include(0);
        let mut last = CONTROL;
        for (endpoint, ring) in endpoints {
            let place = address_of(&endpoint);
            last = last.max(place);
            self.include(place);
            let start = self.start(place);
            let kind = match endpoint.transfer {
                Transfer::Control => 0,
                Transfer::Isochronous => 1,
                Transfer::Bulk => 2,
                Transfer::Interrupt => 3,
            } + if endpoint.is_input { 4 } else { 0 };
            let (packet, burst) = (u32::from(endpoint.packet), u32::from(endpoint.burst));
            // Byte trasferiti in ogni intervallo; il controller riserva altrettanto tempo.
            let payload = match endpoint.transfer {
                Transfer::Interrupt | Transfer::Isochronous => packet * (burst + 1),
                _ => 0,
            };
            self.memory
                .write(start, device.speed.interval(&endpoint) << 16);
            // Un pacchetto di suono in ritardo non serve più.
            let attempts = match endpoint.transfer {
                Transfer::Isochronous => 0,
                _ => ATTEMPTS,
            };
            self.memory
                .write(start + 4, attempts | kind << 3 | burst << 8 | packet << 16);
            let average = if payload == 0 { packet } else { payload };
            self.memory
                .write(start + 16, average | (payload & 0xffff) << 16);
            self.write_ring(place, ring);
        }
        self.write_device(device, last);
    }

    /// Descrive un concentratore, perché il controller raggiunga i dispositivi collegati. `endpoint` è il suo unico
    /// canale, già aggiunto.
    pub fn describe_hub(&self, place: &Place, hub: &Hub, endpoint: &Endpoint) {
        const HUB: u32 = 1 << 26;
        self.clear();
        self.include(0);
        self.write_device(place, address_of(endpoint));
        let start = self.start(0);
        let known: u32 = self.memory.read(start);
        self.memory.write(start, known | HUB);
        let known: u32 = self.memory.read(start + 4);
        self.memory
            .write(start + 4, known | u32::from(hub.ports) << 24);
        if place.speed == Speed::High {
            let known: u32 = self.memory.read(start + 8);
            self.memory
                .write(start + 8, known | u32::from(hub.think_time) << 16);
        }
    }

    fn clear(&self) {
        for word in 0..self.memory.length() / 4 {
            self.memory.write(4 * word, 0_u32);
        }
    }

    /// Posizione della descrizione di un canale; quella zero riguarda il dispositivo. La prima parte della
    /// memoria indica quali sono presenti.
    fn start(&self, place: u8) -> usize {
        (1 + usize::from(place)) * self.size
    }

    fn include(&self, place: u8) {
        let known: u32 = self.memory.read(4);
        self.memory.write(4, known | 1 << place);
    }

    fn write_device(&self, place: &Place, last: u8) {
        let start = self.start(0);
        let Location { root, route } = place.location;
        let speed = (place.speed as u32) << 20;
        self.memory
            .write(start, route | speed | u32::from(last) << 27);
        self.memory.write(start + 4, u32::from(root) << 16);
        let (hub, port) = place.translator.unwrap_or_default();
        self.memory
            .write(start + 8, u32::from(hub) | u32::from(port) << 8);
    }

    fn write_control(&self, size: u16) {
        const KIND: u32 = 4 << 3;
        let start = self.start(CONTROL);
        self.memory
            .write(start + 4, ATTEMPTS | KIND | u32::from(size) << 16);
        self.memory.write(start + 16, 8_u32);
    }

    fn write_ring(&self, place: u8, ring: &Ring) {
        // Il bit più basso è il valore degli elementi nuovi.
        self.memory
            .write_u64(self.start(place) + 8, ring.address() | 1);
    }
}
