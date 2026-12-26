//! Canali di chi avvia i programmi: ne creano altri, da consegnare insieme al programma.
//!
//! Un canale non può aumentare i propri poteri: chi ne riceve uno per le finestre non può crearne.

/// I 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4443_0001;

/// Tipi delle risposte.
pub mod reply {
    /// Handle: il canale.
    pub const SHARED: u32 = 1;
    /// Troppi canali aperti.
    pub const FULL: u32 = 2;
}

/// Che cosa può fare un canale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Mostrare finestre, con [`crate::PROTOCOL`]. Per le applicazioni.
    Windows,
    /// Creare altri canali, con questo protocollo. Per la sessione di un utente.
    Control,
}

impl Access {
    /// Tipo della richiesta, che non ha dati.
    #[must_use]
    pub const fn kind(self) -> u32 {
        match self {
            Self::Windows => 1,
            Self::Control => 2,
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        [Self::Windows, Self::Control]
            .into_iter()
            .find(|access| access.kind() == kind && data.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_requests_are_accepted() {
        for access in [Access::Windows, Access::Control] {
            assert_eq!(Access::decode(access.kind(), &[]), Some(access));
            assert_eq!(Access::decode(access.kind(), &[0]), None);
        }
        assert_eq!(Access::decode(0, &[]), None);
        assert_eq!(Access::decode(3, &[]), None);
    }
}
