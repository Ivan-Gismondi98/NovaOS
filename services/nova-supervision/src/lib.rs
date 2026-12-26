//! Protocollo del gestore dei servizi e regole di riavvio.
//!
//! Chi avvia il gestore gli passa un canale, su cui invia un messaggio [`DEFINE`] per ogni
//! servizio. Ogni servizio riceve a sua volta un canale verso il gestore, su cui può chiedere di
//! essere collegato a un altro con [`CONNECT`]. **Il protocollo è provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

pub mod system;

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5356_0001;

/// Definisce e avvia un servizio. Dati: [`Definition`]. Handle: il programma.
pub const DEFINE: u32 = 1;
/// Un servizio è finito e non verrà riavviato. Dati: esito, su 8 byte, e nome.
pub const ENDED: u32 = 2;
/// Chiede un canale verso un servizio. Dati: nome.
pub const CONNECT: u32 = 3;
/// Risposta a [`CONNECT`]. Handle: il canale.
pub const CONNECTED: u32 = 4;
/// Risposta a [`CONNECT`]: il servizio non esiste, non è attivo o ha troppe richieste in attesa.
pub const UNAVAILABLE: u32 = 5;
/// Avvisa un servizio di un nuovo client. Handle: il canale.
pub const CLIENT: u32 = 6;

pub const MAX_NAME: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restart {
    Never,
    /// Dopo ogni fine diversa dall'uscita con codice zero.
    OnFailure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Definition<'a> {
    /// Da 1 a [`MAX_NAME`] byte: lettere minuscole, cifre e trattini.
    pub name: &'a str,
    pub restart: Restart,
    /// Pagine che il servizio può occupare.
    pub pages: u64,
    pub arguments: [u64; 2],
}

/// Byte occupati al massimo da una [`Definition`].
pub const MAX_DEFINITION: usize = 25 + MAX_NAME;

impl<'a> Definition<'a> {
    /// Scrive la definizione e restituisce la parte usata.
    pub fn encode<'b>(&self, buffer: &'b mut [u8; MAX_DEFINITION]) -> Option<&'b [u8]> {
        if !is_valid_name(self.name) {
            return None;
        }
        buffer[0] = match self.restart {
            Restart::Never => 0,
            Restart::OnFailure => 1,
        };
        buffer[1..9].copy_from_slice(&self.pages.to_le_bytes());
        buffer[9..17].copy_from_slice(&self.arguments[0].to_le_bytes());
        buffer[17..25].copy_from_slice(&self.arguments[1].to_le_bytes());
        let end = 25 + self.name.len();
        buffer[25..end].copy_from_slice(self.name.as_bytes());
        Some(&buffer[..end])
    }

    #[must_use]
    pub fn decode(data: &'a [u8]) -> Option<Self> {
        let (restart, data) = data.split_first()?;
        let restart = match restart {
            0 => Restart::Never,
            1 => Restart::OnFailure,
            _ => return None,
        };
        let (pages, data) = data.split_first_chunk::<8>()?;
        let (first, data) = data.split_first_chunk::<8>()?;
        let (second, name) = data.split_first_chunk::<8>()?;
        let name = core::str::from_utf8(name).ok()?;
        is_valid_name(name).then(|| Self {
            name,
            restart,
            pages: u64::from_le_bytes(*pages),
            arguments: [u64::from_le_bytes(*first), u64::from_le_bytes(*second)],
        })
    }
}

#[must_use]
pub fn is_valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// Interruzioni in rapida successione dopo le quali si rinuncia.
pub const MAX_FAILURES: u32 = 5;
/// Durata oltre la quale un'interruzione non conta più come ravvicinata alle precedenti.
pub const STABLE_AFTER: Duration = Duration::from_secs(10);
const FIRST_DELAY: Duration = Duration::from_millis(10);

/// Decide se e quando riavviare un servizio che si interrompe.
///
/// L'attesa raddoppia a ogni interruzione ravvicinata. Un servizio rimasto attivo per
/// [`STABLE_AFTER`] ricomincia da capo.
#[derive(Clone, Copy, Debug, Default)]
pub struct Failures {
    count: u32,
}

impl Failures {
    /// Registra un'interruzione dopo `active` di attività. `None` indica di rinunciare.
    pub fn record(&mut self, active: Duration) -> Option<Duration> {
        if active >= STABLE_AFTER {
            self.count = 0;
        }
        self.count += 1;
        (self.count < MAX_FAILURES).then(|| FIRST_DELAY * (1 << (self.count - 1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_survive_the_round_trip() {
        let definition = Definition {
            name: "servizio-di-prova-1",
            restart: Restart::OnFailure,
            pages: 300,
            arguments: [7, u64::MAX],
        };
        let mut buffer = [0; MAX_DEFINITION];
        let data = definition.encode(&mut buffer).unwrap();
        assert_eq!(Definition::decode(data), Some(definition));
        for length in 0..=25 {
            assert_eq!(Definition::decode(&data[..length]), None);
        }
    }

    #[test]
    fn bad_definitions_are_refused() {
        let mut data = [b'a'; MAX_DEFINITION + 1];
        data[0] = 0;
        assert!(Definition::decode(&data[..MAX_DEFINITION]).is_some());
        assert_eq!(Definition::decode(&data), None);
        data[0] = 2;
        assert_eq!(Definition::decode(&data[..30]), None);
        for name in ["", "Maiuscole", "con spazio", "a\n", "è"] {
            let definition = Definition {
                name,
                restart: Restart::Never,
                pages: 1,
                arguments: [0; 2],
            };
            assert_eq!(definition.encode(&mut [0; MAX_DEFINITION]), None);
        }
    }

    #[test]
    fn delays_grow_until_giving_up() {
        let mut failures = Failures::default();
        let quick = Duration::from_millis(1);
        for delay in [10, 20, 40, 80] {
            assert_eq!(failures.record(quick), Some(Duration::from_millis(delay)));
        }
        assert_eq!(failures.record(quick), None);
    }

    #[test]
    fn a_stable_service_starts_over() {
        let mut failures = Failures::default();
        for _ in 0..100 {
            assert_eq!(failures.record(STABLE_AFTER), Some(FIRST_DELAY));
            assert_eq!(failures.record(Duration::ZERO), Some(FIRST_DELAY * 2));
        }
    }
}
