use core::ops::BitOr;

/// Diritti associati a un handle, un bit ciascuno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rights(pub u32);

impl Rights {
    pub const NONE: Self = Self(0);
    /// Creare handle derivati e revocarli.
    pub const DUPLICATE: Self = Self(1 << 0);
    /// Inviare l'handle a un altro processo.
    pub const TRANSFER: Self = Self(1 << 1);
    /// Attendere che l'oggetto sia pronto.
    pub const WAIT: Self = Self(1 << 2);
    /// Segnalare un evento.
    pub const SIGNAL: Self = Self(1 << 3);
    /// Inviare messaggi in un canale.
    pub const SEND: Self = Self(1 << 4);
    /// Ricevere messaggi da un canale.
    pub const RECEIVE: Self = Self(1 << 5);
    /// Avviare un programma.
    pub const START: Self = Self(1 << 6);
    /// Fermare un processo.
    pub const STOP: Self = Self(1 << 7);
    /// Usare un dispositivo.
    pub const OPEN: Self = Self(1 << 8);
    /// Far leggere e scrivere la memoria a un dispositivo, che senza un controllo hardware può
    /// raggiungerla tutta. Serve anche agli interrupt.
    pub const USE_MEMORY: Self = Self(1 << 9);
    /// Leggere memoria condivisa, o le risorse usate da un processo o dal computer.
    pub const READ: Self = Self(1 << 10);
    /// Scrivere memoria condivisa. Vale solo insieme a [`Self::READ`].
    pub const WRITE: Self = Self(1 << 11);
    /// Indicare al computer quale applicazione l'utente sta usando.
    pub const FOCUS: Self = Self(1 << 12);

    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for Rights {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}
