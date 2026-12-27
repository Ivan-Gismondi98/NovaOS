/// Byte della risposta a un comando (`CSW`).
pub const STATUS_LENGTH: usize = 13;

/// Esito di un comando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Riuscito, con questi byte di dati non trasferiti.
    Done { left: u32 },
    /// Non riuscito: il motivo si chiede con [`crate::Command::explain`].
    Failed,
}

impl Status {
    /// `None` se la risposta non è valida o riguarda un altro comando: il disco va ripristinato. `length` sono i
    /// byte chiesti.
    #[must_use]
    pub fn read(data: &[u8], tag: u32, length: u32) -> Option<Self> {
        let data: &[u8; STATUS_LENGTH] = data.try_into().ok()?;
        let word = |start: usize| {
            u32::from_le_bytes([
                data[start],
                data[start + 1],
                data[start + 2],
                data[start + 3],
            ])
        };
        if data[..4] != *b"USBS" || word(4) != tag {
            return None;
        }
        match data[12] {
            0 if word(8) <= length => Some(Self::Done { left: word(8) }),
            1 => Some(Self::Failed),
            _ => None,
        }
    }
}

/// Vero se la risposta a [`crate::Command::identify`] è di un disco ad accesso diretto.
#[must_use]
pub fn is_disk(data: &[u8]) -> bool {
    // I tre bit più alti indicano se il supporto esiste.
    data.first() == Some(&0)
}

/// Vero se dalla risposta a [`crate::Command::settings`] il disco risulta in sola lettura.
#[must_use]
pub fn is_protected(data: &[u8]) -> bool {
    data.get(2).is_some_and(|flags| flags & 0x80 != 0)
}

/// Motivo di un errore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sense {
    /// Nessun supporto inserito.
    Empty,
    /// Il supporto si sta preparando.
    NotReady,
    /// Il supporto può essere stato sostituito.
    Changed,
    /// Una novità che non riguarda il comando: si può ripetere.
    Attention,
    /// Il disco non conosce il comando.
    Unknown,
    /// Il comando non si può eseguire.
    Failed,
}

impl Sense {
    #[must_use]
    pub fn read(data: &[u8]) -> Self {
        let key = data.get(2).map(|key| key & 0xf);
        match (key, data.get(12)) {
            (Some(2), Some(0x3a)) => Self::Empty,
            (Some(2), _) => Self::NotReady,
            (Some(6), Some(0x28 | 0x3a)) => Self::Changed,
            (Some(6), _) => Self::Attention,
            (Some(5), Some(0x20 | 0x24)) => Self::Unknown,
            _ => Self::Failed,
        }
    }
}

/// Dimensione di un disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capacity {
    /// Quanti sono i settori, e i byte di ognuno: 512 oppure 4096.
    Sectors(u64, u32),
    /// Va chiesta con [`crate::Command::measure_large`].
    Large,
    /// I settori hanno un'altra dimensione, oppure la risposta è incompleta.
    Unsupported,
}

impl Capacity {
    #[must_use]
    pub fn read(data: &[u8]) -> Self {
        let Some([a, b, c, d, size @ ..]) = data.first_chunk::<8>() else {
            return Self::Unsupported;
        };
        match u32::from_be_bytes([*a, *b, *c, *d]) {
            u32::MAX => Self::Large,
            last => Self::new(last.into(), *size),
        }
    }

    #[must_use]
    pub fn read_large(data: &[u8]) -> Self {
        let last = data.first_chunk::<8>();
        let size = data.get(8..12).and_then(|size| size.first_chunk::<4>());
        match (last, size) {
            (Some(last), Some(size)) => Self::new(u64::from_be_bytes(*last), *size),
            _ => Self::Unsupported,
        }
    }

    /// Il disco indica l'ultimo settore, non quanti sono.
    fn new(last: u64, size: [u8; 4]) -> Self {
        // Oltre questo limite la posizione in byte non sta in 64 bit.
        let bytes = u32::from_be_bytes(size);
        if matches!(bytes, 512 | 4096) && last < u64::MAX / u64::from(bytes) {
            Self::Sectors(last + 1, bytes)
        } else {
            Self::Unsupported
        }
    }
}
