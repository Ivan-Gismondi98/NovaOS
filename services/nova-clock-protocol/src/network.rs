//! Data e ora dalla rete: i server scelti da un amministratore, e quanto possono spostare la data.

use alloc::format;
use alloc::string::String;

/// Nome del servizio che chiede l'ora ai server, l'unico che può proporre una modifica.
pub const FOLLOWER: &str = "ora-di-rete";
/// Server che si possono scegliere.
pub const MAX_SERVERS: usize = 3;
/// Un nome DNS, come lo si scrive.
const MAX_NAME: usize = 253;
/// Byte dell'elenco dei server.
pub const MAX_TEXT: usize = MAX_SERVERS * (MAX_NAME + 1);
/// Differenza tra due server che dicono la stessa ora, in millisecondi.
const TOLERANCE: u64 = 2000;
/// Di quanto i server possono spostare la data, in tutto, finché un amministratore non la conferma. Basta a un computer
/// che conserva l'ora locale invece di quella universale.
pub const MAX_SHIFT: u64 = 24 * 60 * 60;

/// Che cosa fa il servizio, e com'è andata l'ultima volta.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Separati da uno spazio. Vuoto se la data non viene dalla rete: nessuno viene contattato.
    pub servers: String,
    /// `None` finché non si è concluso il primo tentativo.
    pub outcome: Option<Result<(), Failure>>,
}

/// Perché la data non è stata regolata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Failure {
    /// Nessun server risponde.
    Network = 1,
    /// Il certificato non è quello del server scelto.
    Certificate,
    /// L'ora del computer è così lontana da quella vera che i certificati non risultano validi.
    Date,
    /// Qualcuno ha cambiato la risposta.
    Forged,
    /// Il server non segue il protocollo, o non conosce l'ora.
    Server,
    /// I server non dicono la stessa ora.
    Disagreement,
    /// L'ora proposta è troppo lontana da quella del computer.
    TooFar,
}

impl Failure {
    pub(crate) fn decode(byte: u8) -> Option<Self> {
        [
            Self::Network,
            Self::Certificate,
            Self::Date,
            Self::Forged,
            Self::Server,
            Self::Disagreement,
            Self::TooFar,
        ]
        .into_iter()
        .find(|known| *known as u8 == byte)
    }
}

/// I server scritti dall'utente, separati da uno spazio solo. `None` se uno non è un nome completo o se sono troppi.
/// Un indirizzo numerico non si accetta: i certificati riguardano di solito i nomi.
#[must_use]
pub fn read_servers(text: &str) -> Option<String> {
    let mut servers = String::new();
    let names = text.split(|letter: char| letter.is_whitespace() || letter == ',');
    for name in names.filter(|name| !name.is_empty()) {
        let name = name.to_ascii_lowercase();
        if !is_name(&name) || servers.split(' ').any(|other| other == name) {
            return None;
        }
        if !servers.is_empty() {
            servers.push(' ');
        }
        servers.push_str(&name);
    }
    (servers.split(' ').count() <= MAX_SERVERS).then_some(servers)
}

fn is_name(name: &str) -> bool {
    let is_label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    let last = name.rsplit('.').next().unwrap_or_default();
    name.len() <= MAX_NAME
        && name.contains('.')
        && name.split('.').all(is_label)
        && !last.bytes().all(|byte| byte.is_ascii_digit())
}

const KEY: &str = "server = ";

/// Contenuto del file con i server.
#[must_use]
pub fn write_servers(servers: &str) -> String {
    format!("{KEY}{servers}\n")
}

/// Server contenuti in un file. `None` se è alterato: in quel caso non si contatta nessuno.
#[must_use]
pub fn load_servers(text: &str) -> Option<String> {
    let servers = text.strip_prefix(KEY)?.strip_suffix('\n')?;
    read_servers(servers).filter(|read| read == servers)
}

/// Mette insieme ciò che hanno detto i server, in millisecondi da aggiungere alla data. Deve essere d'accordo più di metà di
/// quelli scelti, compresi quelli che non hanno risposto: con tre, uno può mentire. Senza accordo si dice perché.
pub fn choose(answers: &[Result<i64, Failure>]) -> Result<i64, Failure> {
    let offsets = || answers.iter().filter_map(|answer| answer.ok());
    let near = |offset: i64| offsets().filter(move |other| offset.abs_diff(*other) <= TOLERANCE);
    let best = offsets().max_by_key(|offset| near(*offset).count());
    if let Some(offset) = best
        && near(offset).count() * 2 > answers.len()
    {
        let count = near(offset).count() as i128;
        let sum: i128 = near(offset).map(i128::from).sum();
        return Ok((sum / count) as i64);
    }
    // Un attacco conta più di un server spento.
    let failures = || answers.iter().filter_map(|answer| answer.err());
    let worst = [Failure::Forged, Failure::Certificate]
        .into_iter()
        .find(|worst| failures().any(|failure| failure == *worst));
    Err(worst
        .or_else(|| failures().next())
        .unwrap_or(Failure::Disagreement))
}

/// Quanto la rete può ancora spostare la data. Un server disonesto, o chi lo controlla, non può portarla dove vuole un passo
/// alla volta.
#[derive(Clone, Copy, Debug)]
pub struct Allowance(u64);

impl Default for Allowance {
    fn default() -> Self {
        Self(MAX_SHIFT)
    }
}

impl Allowance {
    /// Secondi da aggiungere alla data per una proposta in millisecondi. Meno di un secondo non si corregge.
    pub fn take(&mut self, offset: i64) -> Result<i64, Failure> {
        let seconds = offset.saturating_add(offset.signum() * 500) / 1000;
        if offset.unsigned_abs() < 1000 {
            return Ok(0);
        }
        let left = self.0.checked_sub(seconds.unsigned_abs());
        self.0 = left.ok_or(Failure::TooFar)?;
        Ok(seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_names() {
        for (text, expected) in [
            ("", Some("")),
            (" Ora.Prova, altra.prova ", Some("ora.prova altra.prova")),
            ("a.b c.d e.f", Some("a.b c.d e.f")),
            ("a.b c.d e.f g.h", None),
            ("a.b a.b", None),
            ("locale", None),
            ("10.0.2.2", None),
            ("a..b", None),
            ("a.b.", None),
            ("-a.b", None),
            ("a_b.c", None),
            ("a.b:123", None),
        ] {
            assert_eq!(read_servers(text).as_deref(), expected, "{text}");
        }
        assert!(read_servers(&format!("{}.it", "a".repeat(64))).is_none());
        let longest = [
            ["a"; 31].join("."),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(63),
        ];
        let longest = longest.join(".");
        assert_eq!(longest.len(), MAX_NAME);
        assert!(read_servers(&longest).is_some());
    }

    #[test]
    fn an_altered_file_contacts_no_one() {
        for servers in ["", "ora.prova", "ora.prova altra.prova"] {
            assert_eq!(
                load_servers(&write_servers(servers)).as_deref(),
                Some(servers)
            );
        }
        for text in [
            "",
            "server = ora.prova",
            "server = Ora.prova\n",
            "server = ora.prova  altra.prova\n",
            "server = ora.prova\n\n",
            "server = 1.2.3.4\n",
        ] {
            assert_eq!(load_servers(text), None, "{text:?}");
        }
    }

    #[test]
    fn most_of_the_chosen_servers_must_agree() {
        let far = 3_600_000;
        let silent = Err(Failure::Network);
        assert_eq!(choose(&[Ok(5)]), Ok(5));
        assert_eq!(choose(&[silent]), silent);
        // Uno su due non basta, due su tre sì.
        assert_eq!(choose(&[Ok(5), silent]), silent);
        assert_eq!(choose(&[Ok(5), Ok(far)]), Err(Failure::Disagreement));
        assert_eq!(choose(&[Ok(far), Ok(10), Ok(20)]), Ok(15));
        assert_eq!(choose(&[Ok(10), silent, Ok(20)]), Ok(15));
        assert_eq!(
            choose(&[Ok(0), Ok(far), Ok(-far)]),
            Err(Failure::Disagreement)
        );
        assert_eq!(
            choose(&[silent, Err(Failure::Forged)]),
            Err(Failure::Forged)
        );
        assert_eq!(
            choose(&[Ok(i64::MAX), Ok(i64::MIN)]),
            Err(Failure::Disagreement)
        );
        assert_eq!(choose(&[]), Err(Failure::Disagreement));
    }

    #[test]
    fn small_steps_do_not_add_up_to_a_large_one() {
        let mut allowance = Allowance::default();
        assert_eq!(allowance.take(999), Ok(0));
        assert_eq!(allowance.take(1000), Ok(1));
        assert_eq!(allowance.take(-1600), Ok(-2));
        assert_eq!(allowance.take(7_200_000), Ok(7200));
        let left = (MAX_SHIFT - 7203) as i64 * 1000;
        assert_eq!(allowance.take(left + 1000), Err(Failure::TooFar));
        assert_eq!(allowance.take(-left), Ok(-left / 1000));
        assert_eq!(allowance.take(1000), Err(Failure::TooFar));
        assert_eq!(allowance.take(i64::MIN + 500), Err(Failure::TooFar));
        assert_eq!(allowance.take(500), Ok(0));
    }
}
