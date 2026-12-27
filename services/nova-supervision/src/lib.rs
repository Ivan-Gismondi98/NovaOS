//! Protocollo del gestore dei servizi e regole di riavvio.
//!
//! Chi avvia il gestore gli passa un canale, su cui invia un messaggio [`DEFINE`] per ogni
//! servizio. Ogni servizio riceve a sua volta un canale verso il gestore, su cui può chiedere di
//! essere collegato con [`CONNECT`] ai servizi da cui dichiara di dipendere, e a nessun altro.
//! **Il protocollo è provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

pub use nova_abi::{Limits, Priority};

pub mod rescue;
pub mod session;
pub mod system;

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5356_0005;

/// Definisce un servizio. Dati: [`Definition`]. Handle: il programma. Le dipendenze vanno definite
/// prima, quindi non possono formare cicli; quelle facoltative non definite si ignorano.
pub const DEFINE: u32 = 1;
/// Risposta a [`DEFINE`], solo se la definizione non va bene. Dati: [`Refusal`] su un byte e nome.
pub const REFUSED: u32 = 2;
/// Un servizio è finito e non verrà riavviato. Dati: esito, su 8 byte, e nome.
pub const ENDED: u32 = 3;
/// Un servizio sta per partire e ha bisogno delle sue risorse. Dati: nome. Risposta: [`GIVE`].
pub const NEED: u32 = 4;
/// Consegna le risorse di un servizio. Dati: nome. Handle: le risorse; nessuno se non ci sono.
pub const GIVE: u32 = 5;
/// Un servizio in corso ha bisogno di nuove risorse, per esempio perché un dispositivo si è interrotto. Il
/// servizio lo invia senza dati, il gestore lo inoltra con il nome. Risposta: [`GIVE`], con le risorse
/// disponibili in quel momento, e per il servizio [`RESOURCES`].
pub const RENEW: u32 = 6;

/// Chiede un canale verso un servizio. Dati: nome.
pub const CONNECT: u32 = 10;
/// Risposta a [`CONNECT`]. Handle: il canale. Si può usare subito: se il servizio deve ancora partire
/// le richieste lo attendono. Se non riesce a partire il canale si chiude.
pub const CONNECTED: u32 = 11;
/// Risposta a [`CONNECT`]: il servizio non esiste, non è tra le dipendenze dichiarate, è finito, o ci
/// sono troppe richieste in attesa.
pub const UNAVAILABLE: u32 = 12;

/// Primo messaggio per un servizio che ha chiesto risorse, e risposta a [`RENEW`]. Handle: le risorse.
pub const RESOURCES: u32 = 20;
/// Canali verso i driver di più dispositivi, già in coda su un canale che è una sola risorsa e che chi li
/// consegna ha chiuso. Dati: quanti dispositivi esistono, su un byte: i driver di alcuni possono non essere
/// ancora pronti. Handle: i canali. Può arrivare più volte; arriva almeno una volta.
pub const GROUP: u32 = 26;
/// Avvisa un servizio di un nuovo client. Dati: nome del servizio che ha chiesto il canale, nessuno se è
/// chi ha avviato il gestore. Handle: il canale.
pub const CLIENT: u32 = 21;
/// Il servizio è pronto ad accettare client.
pub const READY: u32 = 22;
/// Il gestore controlla che il servizio risponda.
pub const PING: u32 = 23;
/// Risposta a [`PING`].
pub const PONG: u32 = 24;
/// Un servizio su richiesta non ha più nulla da fare. Il gestore smette di inviargli client e chiude
/// il canale: prima di terminare il servizio deve accettare quelli già in coda.
pub const REST: u32 = 25;

pub const MAX_NAME: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restart {
    Never,
    /// Dopo ogni fine diversa dall'uscita con codice zero.
    OnFailure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activation {
    /// Appena le dipendenze sono pronte.
    AtStart,
    /// Quando un altro servizio lo cerca. Può fermarsi con [`REST`] e riparte alla prossima richiesta.
    OnDemand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Definition<'a> {
    /// Da 1 a [`MAX_NAME`] byte: lettere minuscole, cifre e trattini.
    pub name: &'a str,
    pub activation: Activation,
    pub restart: Restart,
    /// Il servizio riceve risorse da chi lo ha definito, vedere [`NEED`].
    pub has_resources: bool,
    /// Pagine che il servizio può occupare, compreso lo stack.
    pub pages: u64,
    /// Zero per la dimensione predefinita.
    pub stack_pages: u32,
    /// Riguardano anche i programmi che il servizio avvierà.
    pub limits: Limits,
    /// Tempo massimo, in millisecondi, per inviare [`READY`] e per rispondere a [`PING`]. Zero indica
    /// che il servizio non invia messaggi al gestore: conta come pronto appena parte.
    pub response_limit: u16,
    pub arguments: [u64; 2],
    /// Nomi dei servizi che devono essere pronti prima di questo e che può usare, separati da uno
    /// spazio. Con [`OPTIONAL`] dopo il nome il servizio parte anche se l'altro manca o è stato
    /// abbandonato; se c'è, lo attende.
    pub dependencies: &'a str,
}

/// Segue il nome di una dipendenza facoltativa.
pub const OPTIONAL: char = '?';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dependency<'a> {
    pub name: &'a str,
    pub is_optional: bool,
}

pub const MAX_DEPENDENCIES: usize = 8;
/// Sotto questo limite, in millisecondi, un ritardo sembrerebbe un errore.
pub const MIN_RESPONSE_LIMIT: u16 = 100;
const FIXED_SIZE: usize = 48;
/// Byte occupati al massimo da una [`Definition`].
pub const MAX_DEFINITION: usize = FIXED_SIZE + (1 + MAX_DEPENDENCIES) * (MAX_NAME + 2);

impl<'a> Definition<'a> {
    /// Servizio che parte subito e non invia messaggi al gestore.
    #[must_use]
    pub const fn new(name: &'a str, pages: u64) -> Self {
        Self {
            name,
            activation: Activation::AtStart,
            restart: Restart::OnFailure,
            has_resources: false,
            pages,
            stack_pages: 0,
            limits: Limits::NONE,
            response_limit: 0,
            arguments: [0; 2],
            dependencies: "",
        }
    }

    pub fn dependencies(&self) -> impl Iterator<Item = Dependency<'a>> + use<'a> {
        let names = self.dependencies;
        // Un testo vuoto non contiene nomi, ma `split` ne restituirebbe uno vuoto.
        let names = names.split(' ').filter(move |_| !names.is_empty());
        names.map(|name| {
            let optional = name.strip_suffix(OPTIONAL);
            Dependency {
                name: optional.unwrap_or(name),
                is_optional: optional.is_some(),
            }
        })
    }

    #[must_use]
    pub fn is_valid(&self) -> bool {
        is_valid_name(self.name)
            && (self.response_limit == 0 || self.response_limit >= MIN_RESPONSE_LIMIT)
            && self.dependencies().count() <= MAX_DEPENDENCIES
            && self.dependencies().all(|other| is_valid_name(other.name))
    }

    /// Scrive la definizione e restituisce la parte usata, o `None` se non è valida.
    pub fn encode<'b>(&self, buffer: &'b mut [u8; MAX_DEFINITION]) -> Option<&'b [u8]> {
        if !self.is_valid() {
            return None;
        }
        buffer[0] = u8::from(self.activation == Activation::OnDemand)
            | u8::from(self.restart == Restart::OnFailure) << 1
            | u8::from(self.has_resources) << 2;
        buffer[1] = self.name.len() as u8;
        buffer[2..4].copy_from_slice(&self.response_limit.to_le_bytes());
        buffer[4..8].copy_from_slice(&self.stack_pages.to_le_bytes());
        buffer[8..16].copy_from_slice(&self.pages.to_le_bytes());
        buffer[16..24].copy_from_slice(&self.arguments[0].to_le_bytes());
        buffer[24..32].copy_from_slice(&self.arguments[1].to_le_bytes());
        buffer[32..36].copy_from_slice(&self.limits.threads.to_le_bytes());
        buffer[36..40].copy_from_slice(&self.limits.processor.to_le_bytes());
        buffer[40..48].copy_from_slice(&u64::from(self.limits.priority as u32).to_le_bytes());
        let names = FIXED_SIZE + self.name.len();
        let end = names + self.dependencies.len();
        buffer[FIXED_SIZE..names].copy_from_slice(self.name.as_bytes());
        buffer[names..end].copy_from_slice(self.dependencies.as_bytes());
        Some(&buffer[..end])
    }

    /// Legge una definizione. Rifiuta ogni valore che non conosce.
    #[must_use]
    pub fn decode(data: &'a [u8]) -> Option<Self> {
        let (fixed, text) = data.split_first_chunk::<FIXED_SIZE>()?;
        let flags = fixed[0];
        if flags >= 1 << 3 {
            return None;
        }
        let (words, _) = fixed.as_chunks::<8>();
        let word = |index: usize| u64::from_le_bytes(words[index]);
        let text = core::str::from_utf8(text).ok()?;
        let (name, dependencies) = text.split_at_checked(fixed[1].into())?;
        let definition = Self {
            name,
            activation: match flags & 1 {
                0 => Activation::AtStart,
                _ => Activation::OnDemand,
            },
            restart: match flags & 2 {
                0 => Restart::Never,
                _ => Restart::OnFailure,
            },
            has_resources: flags & 4 != 0,
            pages: word(1),
            stack_pages: (word(0) >> 32) as u32,
            limits: Limits {
                threads: word(4) as u32,
                processor: (word(4) >> 32) as u32,
                priority: Priority::from_number(word(5).try_into().ok()?)?,
            },
            response_limit: (word(0) >> 16) as u16,
            arguments: [word(2), word(3)],
            dependencies,
        };
        definition.is_valid().then_some(definition)
    }
}

/// Motivo per cui una definizione viene rifiutata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    Invalid,
    /// Esiste già un servizio con questo nome.
    Duplicate,
    /// Una dipendenza non è ancora stata definita.
    Dependency,
    /// Troppi servizi.
    Limit,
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
            activation: Activation::OnDemand,
            restart: Restart::Never,
            has_resources: true,
            pages: 300,
            stack_pages: 0x0102_0304,
            limits: Limits {
                threads: 0x0a0b_0c0d,
                processor: 0x0e0f_1011,
                priority: Priority::Idle,
            },
            response_limit: 0x0506,
            arguments: [7, u64::MAX],
            dependencies: "registro utenti?",
        };
        let mut buffer = [0; MAX_DEFINITION];
        let data = definition.encode(&mut buffer).unwrap();
        assert_eq!(Definition::decode(data), Some(definition));
        let expected = [("registro", false), ("utenti", true)];
        let expected = expected.map(|(name, is_optional)| Dependency { name, is_optional });
        assert!(definition.dependencies().eq(expected));
        for length in 0..FIXED_SIZE + definition.name.len() {
            assert_eq!(Definition::decode(&data[..length]), None);
        }

        let plain = Definition::new("a", 1);
        let data = plain.encode(&mut buffer).unwrap();
        assert_eq!(Definition::decode(data), Some(plain));
        assert_eq!(plain.dependencies().count(), 0);
    }

    #[test]
    fn bad_definitions_are_refused() {
        let longest = [b'a'; MAX_NAME + 1];
        let longest = core::str::from_utf8(&longest).unwrap();
        for name in ["", "Maiuscole", "con spazio", "a\n", "è", longest] {
            assert!(!Definition::new(name, 1).is_valid(), "{name}");
        }
        for dependencies in [
            " ",
            "a ",
            " a",
            "a  b",
            "a\tb",
            "?",
            "a??",
            "?a",
            "a ?",
            longest,
            "a b c d e f g h i",
        ] {
            let definition = Definition {
                dependencies,
                ..Definition::new("a", 1)
            };
            assert!(!definition.is_valid(), "{dependencies}");
        }
        let hasty = Definition {
            response_limit: MIN_RESPONSE_LIMIT - 1,
            ..Definition::new("a", 1)
        };
        assert_eq!(hasty.encode(&mut [0; MAX_DEFINITION]), None);

        let mut buffer = [0; MAX_DEFINITION];
        Definition::new("a", 1).encode(&mut buffer).unwrap();
        buffer[0] = 1 << 3;
        assert_eq!(Definition::decode(&buffer[..FIXED_SIZE + 1]), None);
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
