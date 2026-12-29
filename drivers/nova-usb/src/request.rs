use crate::{Endpoint, descriptor};

/// A chi è rivolta una richiesta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recipient {
    Interface = 1,
    Endpoint = 2,
}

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

    /// Byte del testo più lungo.
    pub const TEXT_LENGTH: u16 = 255;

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
            kind: Self::READ | Recipient::Interface as u8,
            index: interface.into(),
            ..Self::read_descriptor(descriptor::REPORT, length)
        }
    }

    /// Legge le lingue dei testi, da passare a [`crate::first_language`].
    #[must_use]
    pub fn read_languages() -> Self {
        Self::read_text(0, 0)
    }

    /// Legge un testo, da passare a [`crate::read_text`].
    #[must_use]
    pub fn read_text(number: u8, language: u16) -> Self {
        let request = Self::read_descriptor(descriptor::STRING, Self::TEXT_LENGTH);
        Self {
            value: request.value | u16::from(number),
            index: language,
            ..request
        }
    }

    /// Assegna un indirizzo, per i controller che non lo fanno da sé. Il dispositivo lo usa dopo la conferma.
    #[must_use]
    pub fn set_address(address: u8) -> Self {
        Self {
            kind: 0,
            code: 5,
            value: address.into(),
            index: 0,
            length: 0,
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
        Self {
            kind: Recipient::Endpoint as u8,
            code: 1,
            value: 0,
            index: endpoint.address().into(),
            length: 0,
        }
    }

    /// Sceglie una variante di un'interfaccia.
    #[must_use]
    pub fn set_interface(interface: u8, alternate: u8) -> Self {
        Self {
            kind: Recipient::Interface as u8,
            code: 11,
            value: alternate.into(),
            index: interface.into(),
            length: 0,
        }
    }

    /// Richiesta definita dalla classe del dispositivo. Il bit più alto di `code` indica che legge dati.
    #[must_use]
    pub fn class(recipient: Recipient, code: u8, value: u16, index: u16, length: u16) -> Self {
        Self {
            kind: (code & Self::READ) | Self::CLASS | recipient as u8,
            code,
            value,
            index,
            length,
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
