use crate::{Endpoint, descriptor};

/// Richiesta di controllo: ogni dispositivo le accetta sul suo primo canale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub(crate) kind: u8,
    pub(crate) code: u8,
    pub(crate) value: u16,
    pub(crate) index: u16,
    pub(crate) length: u16,
}

impl Request {
    /// Direzione dal dispositivo al computer.
    pub(crate) const READ: u8 = 0x80;
    /// La richiesta vale solo per una classe di dispositivi.
    pub(crate) const CLASS: u8 = 0x20;
    /// La richiesta riguarda una porta di un concentratore.
    pub(crate) const OTHER: u8 = 3;
    /// La richiesta riguarda un'interfaccia.
    const INTERFACE: u8 = 1;

    /// Legge i primi `length` byte di una descrizione. Il dispositivo può inviarne meno.
    #[must_use]
    pub fn read_descriptor(descriptor: u8, length: u16) -> Self {
        Self {
            kind: Self::READ,
            code: 6,
            value: u16::from(descriptor) << 8,
            index: 0,
            length,
        }
    }

    /// Legge la descrizione dei rapporti di un'interfaccia.
    #[must_use]
    pub fn read_report_descriptor(interface: u8, length: u16) -> Self {
        Self {
            kind: Self::READ | Self::INTERFACE,
            index: interface.into(),
            ..Self::read_descriptor(descriptor::REPORT, length)
        }
    }

    /// Attiva una configurazione, con il numero di [`crate::Configuration::number`].
    #[must_use]
    pub fn set_configuration(number: u8) -> Self {
        Self {
            kind: 0,
            code: 9,
            value: number.into(),
            index: 0,
            length: 0,
        }
    }

    /// Permette di usare di nuovo un canale su cui il dispositivo ha rifiutato una richiesta.
    #[must_use]
    pub fn clear_stall(endpoint: &Endpoint) -> Self {
        const ENDPOINT: u8 = 2;
        let direction = if endpoint.is_input { 0x80 } else { 0 };
        Self {
            kind: ENDPOINT,
            code: 1,
            value: 0,
            index: (direction | endpoint.number).into(),
            length: 0,
        }
    }

    /// Byte dei dati che seguono.
    #[must_use]
    pub fn length(&self) -> u16 {
        self.length
    }

    /// I dati vanno dal dispositivo al computer.
    #[must_use]
    pub fn is_read(&self) -> bool {
        self.kind & Self::READ != 0
    }

    /// Gli 8 byte della richiesta, dal meno significativo.
    #[must_use]
    pub fn encode(&self) -> u64 {
        u64::from(self.kind)
            | u64::from(self.code) << 8
            | u64::from(self.value) << 16
            | u64::from(self.index) << 32
            | u64::from(self.length) << 48
    }
}
