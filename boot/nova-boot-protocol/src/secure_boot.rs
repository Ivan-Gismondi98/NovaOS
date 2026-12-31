//! Stato di Secure Boot, che solo il firmware conosce.
//!
//! Lo si legge dalle sue variabili finché i servizi di avvio funzionano: chi avvia Limine lo lascia in una tabella di
//! configurazione, che il kernel ritrova senza eseguire codice del firmware. Il caricatore di NOVA OS lo mette invece in
//! [`RawBootInfo`](crate::RawBootInfo).

/// Tabella di configurazione UEFI con [`encode`], nei byte usati in memoria: `4e4f5641-5342-4f54-8000-000000000001`.
pub const TABLE: [u8; 16] = [
    0x41, 0x56, 0x4f, 0x4e, 0x42, 0x53, 0x54, 0x4f, 0x80, 0, 0, 0, 0, 0, 0, 1,
];
/// Byte della tabella.
pub const LENGTH: usize = 16;

const SIGNATURE: &[u8; 8] = b"NOVASBOT";
const OFF: u32 = 1;
const ON: u32 = 2;

/// Una variabile del firmware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variable<'a> {
    /// Il firmware non la conosce.
    Missing,
    /// Il suo contenuto, e se resta scritta a computer spento. Quelle vere valgono solo fino allo spegnimento.
    Found { data: &'a [u8], is_stored: bool },
    /// Non si è potuta leggere.
    Unreadable,
}

/// Vero se il firmware impone le firme, falso se non lo fa, `None` se non si può dire. Durante la preparazione delle
/// chiavi (`SetupMode`) il firmware non controlla nulla.
#[must_use]
pub fn judge(secure_boot: Variable<'_>, setup_mode: Variable<'_>) -> Option<bool> {
    let flag = |variable| match variable {
        Variable::Found {
            data: [value @ (0 | 1)],
            is_stored: false,
        } => Some(*value == 1),
        _ => None,
    };
    match secure_boot {
        // Un firmware senza Secure Boot non ha la variabile.
        Variable::Missing => Some(false),
        _ if !flag(secure_boot)? => Some(false),
        _ => flag(setup_mode).map(|is_setup| !is_setup),
    }
}

/// Valore per [`RawBootInfo::secure_boot`](crate::RawBootInfo::secure_boot).
#[must_use]
pub fn number(is_active: Option<bool>) -> u32 {
    match is_active {
        None => 0,
        Some(false) => OFF,
        Some(true) => ON,
    }
}

/// Come [`number`], per un computer senza firmware UEFI: Secure Boot non può esserci.
pub const WITHOUT_UEFI: u32 = 3;

/// Il contrario di [`number`]. Un valore sconosciuto non dice nulla.
#[must_use]
pub(crate) fn from_number(number: u32) -> Option<bool> {
    match number {
        OFF | WITHOUT_UEFI => Some(false),
        ON => Some(true),
        _ => None,
    }
}

#[must_use]
pub fn encode(is_active: Option<bool>) -> [u8; LENGTH] {
    let number = number(is_active);
    let mut data = [0; LENGTH];
    data[..8].copy_from_slice(SIGNATURE);
    data[8..12].copy_from_slice(&number.to_le_bytes());
    data[12..].copy_from_slice(&(!number).to_le_bytes());
    data
}

/// Un contenuto diverso da quello di [`encode`] non dice nulla.
#[must_use]
pub fn decode(data: &[u8; LENGTH]) -> Option<bool> {
    let [_, _, a, b] = *data.as_chunks::<4>().0 else {
        return None;
    };
    let number = u32::from_le_bytes(a);
    let is_valid = data.starts_with(SIGNATURE) && u32::from_le_bytes(b) == !number;
    from_number(number).filter(|_| is_valid)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn found(data: &[u8]) -> Variable<'_> {
        Variable::Found {
            data,
            is_stored: false,
        }
    }

    #[test]
    fn only_the_firmware_can_say_that_it_is_active() {
        let (on, off) = (found(&[1]), found(&[0]));
        assert_eq!(judge(on, off), Some(true));
        assert_eq!(judge(on, on), Some(false));
        assert_eq!(judge(off, off), Some(false));
        assert_eq!(judge(off, on), Some(false));
        assert_eq!(judge(off, Variable::Missing), Some(false));
        assert_eq!(judge(Variable::Missing, Variable::Missing), Some(false));
    }

    #[test]
    fn a_doubtful_answer_stays_unknown() {
        let (on, off) = (found(&[1]), found(&[0]));
        let stored = Variable::Found {
            data: &[1],
            is_stored: true,
        };
        for wrong in [
            Variable::Unreadable,
            stored,
            found(&[]),
            found(&[2]),
            found(&[1, 0]),
        ] {
            assert_eq!(judge(wrong, off), None, "{wrong:?}");
            assert_eq!(judge(on, wrong), None, "{wrong:?}");
        }
        // Senza questa variabile non si sa se le chiavi sono pronte.
        assert_eq!(judge(on, Variable::Missing), None);
    }

    #[test]
    fn the_table_rejects_what_it_did_not_write() {
        for state in [None, Some(false), Some(true)] {
            let data = encode(state);
            assert_eq!(decode(&data), state);
            for index in 0..LENGTH {
                let mut wrong = data;
                wrong[index] ^= 1;
                assert_eq!(decode(&wrong), None);
            }
        }
        assert_eq!(decode(&[0; LENGTH]), None);
        assert_eq!(decode(&[0xff; LENGTH]), None);
    }
}
