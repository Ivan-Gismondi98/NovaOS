//! Registro locale delle operazioni importanti per la sicurezza: formato, protocollo e limiti.
//!
//! Ogni operazione è una riga di testo:
//!
//! ```text
//! 42 2026-12-26T01:02:03Z NOVA sessione-avviata sessione riuscita
//! ```
//!
//! cioè numero, data, chi la segnala, operazione, oggetto ed esito. I testi sono solo nomi brevi, senza
//! spazi né maiuscole: nessuno può inserire righe false, e contenuti e password non trovano posto.
//! **Protocollo e formato sono provvisori.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod date;
mod journal;
mod record;

use nova_supervision::{MAX_NAME, is_valid_name};

pub use journal::{Cursor, File, Journal, MAX_EVENTS, MAX_FILE, Store, WINDOW};
pub use record::Record;

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4155_0001;
/// Nome del servizio.
pub const SERVICE: &str = "registro";

/// Registra un'operazione. Dati: [`Event`].
pub const RECORD: u32 = 1;
/// Risposta: l'operazione è sul disco. Dati: il suo numero, su 8 byte.
pub const RECORDED: u32 = 2;
/// Risposta: l'operazione non è stata registrata. Dati: [`Refusal`] su un byte.
pub const REFUSED: u32 = 3;
/// Chiede un canale da cui si può soltanto leggere. Lo ottiene solo il servizio di [`READERS`], che sa chi è un
/// amministratore.
pub const OPEN: u32 = 4;
/// Risposta a [`OPEN`], con il canale.
pub const OPENED: u32 = 5;
/// Da un canale di sola lettura: righe intere, dalle più recenti verso le più vecchie. Dati: un byte, 1 per ricominciare
/// dall'ultima.
pub const READ: u32 = 6;
/// Risposta a [`READ`]. Dati: le righe, in ordine di data, oppure nulla se sono finite.
pub const LINES: u32 = 7;

/// Servizio che può dare a qualcuno il diritto di leggere.
pub const READERS: &str = "identita";
/// Byte di una risposta. Contiene almeno una riga.
pub const MAX_LINES: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    Invalid = 1,
    /// Lo stesso servizio ha registrato troppe operazioni in poco tempo.
    TooMany,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Result {
    Success,
    Failure,
    /// L'operazione non era consentita.
    Denied,
}

impl Result {
    const ALL: [Self; 3] = [Self::Success, Self::Failure, Self::Denied];

    /// Com'è scritto nel registro.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::Success => "riuscita",
            Self::Failure => "fallita",
            Self::Denied => "vietata",
        }
    }
}

/// Operazione da registrare. Operazione e oggetto seguono le regole dei nomi dei servizi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event<'a> {
    pub action: &'a str,
    pub subject: &'a str,
    pub result: Result,
}

/// Byte occupati al massimo da un [`Event`].
pub const MAX_EVENT: usize = 2 + 2 * MAX_NAME;

impl<'a> Event<'a> {
    /// Scrive l'operazione e restituisce la parte usata, o `None` se un nome non è valido.
    pub fn encode<'b>(&self, buffer: &'b mut [u8; MAX_EVENT]) -> Option<&'b [u8]> {
        if !is_valid_name(self.action) || !is_valid_name(self.subject) {
            return None;
        }
        let middle = 2 + self.action.len();
        let end = middle + self.subject.len();
        buffer[0] = self.result as u8;
        buffer[1] = self.action.len() as u8;
        buffer[2..middle].copy_from_slice(self.action.as_bytes());
        buffer[middle..end].copy_from_slice(self.subject.as_bytes());
        Some(&buffer[..end])
    }

    #[must_use]
    pub fn decode(data: &'a [u8]) -> Option<Self> {
        let (&[result, length], text) = data.split_first_chunk()?;
        let text = str::from_utf8(text).ok()?;
        let (action, subject) = text.split_at_checked(length.into())?;
        let result = match result {
            0 => Result::Success,
            1 => Result::Failure,
            2 => Result::Denied,
            _ => return None,
        };
        (is_valid_name(action) && is_valid_name(subject)).then_some(Self {
            action,
            subject,
            result,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_survive_the_round_trip() {
        let mut buffer = [0; MAX_EVENT];
        for result in [Result::Success, Result::Failure, Result::Denied] {
            let event = Event {
                action: "sessione-avviata",
                subject: "utente-1",
                result,
            };
            let data = event.encode(&mut buffer).unwrap();
            assert_eq!(Event::decode(data), Some(event));
        }
    }

    #[test]
    fn bad_events_are_refused() {
        let event = |action, subject| Event {
            action,
            subject,
            result: Result::Success,
        };
        for bad in ["", "due parole", "riga\nfalsa", "Password"] {
            assert_eq!(event(bad, "a").encode(&mut [0; MAX_EVENT]), None);
            assert_eq!(event("a", bad).encode(&mut [0; MAX_EVENT]), None);
        }
        let bad: [&[u8]; 7] = [
            b"",
            b"\0",
            b"\0\x01a",
            b"\0\x05ab",
            b"\x03\x01ab",
            b"\0\x01a\n",
            b"\0\x01a\xff",
        ];
        for data in bad {
            assert_eq!(Event::decode(data), None, "{data:?}");
        }
    }
}
