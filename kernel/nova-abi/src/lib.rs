//! Chiamate al kernel: numeri ed errori condivisi tra kernel e programmi.
//!
//! **Interfaccia provvisoria:** può cambiare in ogni versione. I programmi usano la libreria
//! `nova-rt`, mai direttamente questi numeri.
//!
//! Una chiamata passa il numero in `rax` e fino a tre argomenti in `rdi`, `rsi`, `rdx`, poi usa
//! l'interrupt [`VECTOR`]. Il risultato torna in `rax`; gli altri registri non cambiano.

#![no_std]
#![forbid(unsafe_code)]

pub const VECTOR: u8 = 0x80;

/// Lunghezza massima di un messaggio di [`Call::Log`].
pub const MAX_LOG: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Call {
    /// Termina il processo. Argomento: codice di uscita, di cui contano 32 bit.
    Exit = 0,
    /// Scrive un messaggio UTF-8 nel registro del kernel. Argomenti: indirizzo e lunghezza.
    Log = 1,
    /// Cede il processore.
    Yield = 2,
    /// Sospende il processo. Argomento: nanosecondi.
    Sleep = 3,
    /// Restituisce i nanosecondi dall'avvio.
    Now = 4,
    /// Aggiunge memoria azzerata, leggibile e scrivibile. Argomento: byte, multiplo di una pagina.
    /// Restituisce l'indirizzo.
    Map = 5,
    /// Restituisce memoria ottenuta con [`Call::Map`]. Argomenti: indirizzo e byte.
    Unmap = 6,
}

impl Call {
    #[must_use]
    pub fn from_number(number: u64) -> Option<Self> {
        [
            Self::Exit,
            Self::Log,
            Self::Yield,
            Self::Sleep,
            Self::Now,
            Self::Map,
            Self::Unmap,
        ]
        .into_iter()
        .find(|call| *call as u64 == number)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum CallError {
    UnknownCall = 1,
    /// Un argomento non è valido.
    Argument = 2,
    /// L'indirizzo non appartiene al processo o non consente l'accesso.
    Address = 3,
    /// Limite del processo raggiunto o memoria esaurita.
    Memory = 4,
    /// Risorsa temporaneamente esaurita.
    Busy = 5,
}

impl CallError {
    const ALL: [Self; 5] = [
        Self::UnknownCall,
        Self::Argument,
        Self::Address,
        Self::Memory,
        Self::Busy,
    ];
}

/// Gli errori occupano gli ultimi valori rappresentabili, che non sono mai risultati validi.
const FIRST_ERROR: u64 = u64::MAX - 0xffff;

#[must_use]
pub fn encode(result: Result<u64, CallError>) -> u64 {
    match result {
        Ok(value) => value,
        Err(error) => FIRST_ERROR + u64::from(error as u16),
    }
}

pub fn decode(value: u64) -> Result<u64, CallError> {
    match value.checked_sub(FIRST_ERROR) {
        None => Ok(value),
        // Un errore più recente del programma viene trattato come generico.
        Some(code) => Err(CallError::ALL
            .into_iter()
            .find(|error| u64::from(*error as u16) == code)
            .unwrap_or(CallError::Argument)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_errors_survive_the_round_trip() {
        for number in 0..7 {
            assert_eq!(Call::from_number(number).unwrap() as u64, number);
        }
        assert_eq!(Call::from_number(7), None);
        for error in CallError::ALL {
            assert_eq!(decode(encode(Err(error))), Err(error));
        }
        for value in [0, 1, FIRST_ERROR - 1] {
            assert_eq!(decode(encode(Ok(value))), Ok(value));
        }
        assert_eq!(decode(u64::MAX), Err(CallError::Argument));
    }
}
