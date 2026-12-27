use crate::descriptor;

const MAX_ENDPOINTS: usize = 4;
const START: usize = 9;

/// Configurazione: interfacce che il dispositivo offre insieme.
#[derive(Clone, Copy, Debug)]
pub struct Configuration<'a> {
    pub number: u8,
    /// Descrizioni che seguono, già controllate.
    rest: &'a [u8],
}

impl<'a> Configuration<'a> {
    /// Byte sufficienti per [`Self::total_length`].
    pub const START: usize = START;

    /// Byte di tutta la configurazione, dal suo inizio.
    #[must_use]
    pub fn total_length(data: &[u8]) -> Option<u16> {
        let data: &[u8; START] = data.first_chunk()?;
        let length = u16::from_le_bytes([data[2], data[3]]);
        let is_valid = usize::from(data[0]) >= START
            && data[1] == descriptor::CONFIGURATION
            && length >= data[0].into();
        is_valid.then_some(length)
    }

    /// Legge una configurazione completa.
    #[must_use]
    pub fn read(data: &'a [u8]) -> Option<Self> {
        let length = Self::total_length(data)?;
        let data = data.get(..length.into())?;
        let rest = data.get(usize::from(data[0])..)?;
        // Ogni descrizione comincia con la propria lunghezza: basta un valore errato per perdere le altre.
        let mut left = rest;
        while !left.is_empty() {
            (_, left) = split(left)?;
        }
        Some(Self {
            number: data[5],
            rest,
        })
    }

    /// Interfacce, senza le varianti alternative.
    #[must_use]
    pub fn interfaces(&self) -> Interfaces<'a> {
        Interfaces { rest: self.rest }
    }

    /// Tutte le descrizioni, comprese quelle delle varianti, ciascuna con la propria lunghezza e il proprio tipo.
    pub fn descriptors(&self) -> impl Iterator<Item = &'a [u8]> + use<'a> {
        let mut rest = self.rest;
        core::iter::from_fn(move || {
            let (data, left) = split(rest)?;
            rest = left;
            Some(data)
        })
    }
}

/// Divide la prima descrizione dal resto.
fn split(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let length = usize::from(*data.first()?);
    if length < 2 {
        return None;
    }
    data.split_at_checked(length)
}

/// Funzione di un dispositivo, come una tastiera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interface {
    pub number: u8,
    /// Classe, sottoclasse e protocollo.
    pub class: [u8; 3],
    /// Byte della descrizione dei rapporti, se è di classe [`crate::HID_CLASS`].
    pub report_length: Option<u16>,
    /// I primi canali, escluso quello di controllo.
    pub endpoints: [Option<Endpoint>; MAX_ENDPOINTS],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    Control,
    Isochronous,
    Bulk,
    Interrupt,
}

/// Canale di un'interfaccia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// Da 1 a 15.
    pub number: u8,
    /// I dati vanno dal dispositivo al computer.
    pub is_input: bool,
    pub transfer: Transfer,
    /// Byte di un pacchetto.
    pub packet: u16,
    /// Pacchetti in più che si possono inviare di seguito.
    pub burst: u8,
    /// Intervallo tra due trasferimenti; l'unità dipende dalla velocità.
    pub interval: u8,
}

impl Endpoint {
    /// Indirizzo del canale nelle richieste.
    #[must_use]
    pub fn address(&self) -> u8 {
        let direction = if self.is_input { 0x80 } else { 0 };
        direction | self.number
    }

    /// Legge la descrizione di un canale.
    #[must_use]
    pub fn read(data: &[u8]) -> Option<Self> {
        let data: &[u8; 7] = data.first_chunk()?;
        let number = data[2] & 0x0f;
        let size = u16::from_le_bytes([data[4], data[5]]);
        let packet = size & 0x7ff;
        if number == 0 || packet == 0 || packet > 1024 {
            return None;
        }
        Some(Self {
            number,
            is_input: data[2] & 0x80 != 0,
            transfer: match data[3] & 3 {
                0 => Transfer::Control,
                1 => Transfer::Isochronous,
                2 => Transfer::Bulk,
                _ => Transfer::Interrupt,
            },
            packet,
            burst: (size >> 11 & 3).min(2) as u8,
            interval: data[6],
        })
    }
}

/// Vedere [`Configuration::interfaces`].
#[derive(Clone, Debug)]
pub struct Interfaces<'a> {
    rest: &'a [u8],
}

impl Iterator for Interfaces<'_> {
    type Item = Interface;

    fn next(&mut self) -> Option<Interface> {
        let mut interface: Option<Interface> = None;
        let mut endpoints = 0;
        while let Some((data, rest)) = split(self.rest) {
            match (data[1], &mut interface) {
                (descriptor::INTERFACE, Some(_)) => break,
                (descriptor::INTERFACE, None) => {
                    // Una variante diversa dalla prima va scelta con una richiesta apposita.
                    if let [_, _, number, 0, _, class, subclass, protocol, ..] = *data {
                        interface = Some(Interface {
                            number,
                            class: [class, subclass, protocol],
                            report_length: None,
                            endpoints: [None; MAX_ENDPOINTS],
                        });
                    }
                }
                (descriptor::HID, Some(interface)) => {
                    // La prima delle descrizioni elencate è sempre quella dei rapporti.
                    if let [_, _, _, _, _, _, descriptor::REPORT, low, high, ..] = *data {
                        interface.report_length = Some(u16::from_le_bytes([low, high]));
                    }
                }
                (descriptor::ENDPOINT, Some(interface)) => {
                    if let Some(endpoint) = Endpoint::read(data)
                        && let Some(slot) = interface.endpoints.get_mut(endpoints)
                    {
                        *slot = Some(endpoint);
                        endpoints += 1;
                    }
                }
                (descriptor::COMPANION, Some(interface)) => {
                    // Dalla versione 3 completa il canale appena descritto.
                    let last = endpoints.checked_sub(1);
                    if let Some(Some(endpoint)) = last.map(|last| &mut interface.endpoints[last])
                        && let Some(burst) = data.get(2)
                    {
                        endpoint.burst = (*burst).min(15);
                    }
                }
                _ => {}
            }
            self.rest = rest;
        }
        interface
    }
}
