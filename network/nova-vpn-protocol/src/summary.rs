//! Ciò che si mostra di una configurazione, prima di accettarla e dopo.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

/// Una configurazione senza le chiavi.
///
/// Passa da un programma all'altro come testo, con una voce per riga: `server`, `indirizzo`, `rete`, `nomi`, `tutto`,
/// `messaggi` e `ignorata`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Indirizzo o nome, con la porta.
    pub server: String,
    /// Indirizzi di questo computer nella VPN.
    pub addresses: Vec<String>,
    /// Reti che passano dalla VPN.
    pub networks: Vec<String>,
    /// Chi traduce i nomi con la VPN attiva.
    pub name_servers: Vec<String>,
    /// Tutto il traffico passa dalla VPN.
    pub is_exclusive: bool,
    /// Ogni quanti secondi il computer invia un messaggio al server, anche senza traffico.
    pub keepalive: Option<u16>,
    /// Voci del file che NOVA OS non applica, come i comandi da eseguire.
    pub ignored: Vec<String>,
}

const EVERYTHING: &str = "tutto";
const KEEPALIVE: &str = "messaggi";
const SERVER: &str = "server";

impl Summary {
    #[must_use]
    pub fn write(&self) -> String {
        let mut text = String::new();
        let mut line = |name: &str, value: &dyn core::fmt::Display| {
            // Scrivere in una stringa non può fallire.
            let _ = writeln!(text, "{name} {value}");
        };
        line(SERVER, &self.server);
        for (name, values) in [
            ("indirizzo", &self.addresses),
            ("rete", &self.networks),
            ("nomi", &self.name_servers),
            ("ignorata", &self.ignored),
        ] {
            for value in values {
                line(name, value);
            }
        }
        if self.is_exclusive {
            line(EVERYTHING, &"si");
        }
        if let Some(seconds) = self.keepalive {
            line(KEEPALIVE, &seconds);
        }
        text
    }

    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut summary = Self::default();
        for line in text.lines() {
            let (name, value) = line.split_once(' ')?;
            let list = match name {
                SERVER => {
                    summary.server = value.into();
                    continue;
                }
                EVERYTHING => {
                    summary.is_exclusive = value == "si";
                    continue;
                }
                KEEPALIVE => {
                    summary.keepalive = Some(value.parse().ok()?);
                    continue;
                }
                "indirizzo" => &mut summary.addresses,
                "rete" => &mut summary.networks,
                "nomi" => &mut summary.name_servers,
                "ignorata" => &mut summary.ignored,
                _ => return None,
            };
            list.push(value.into());
        }
        (!summary.server.is_empty()).then_some(summary)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    #[test]
    fn summaries_survive_the_round_trip() {
        let mut summary = Summary {
            server: "vpn.example.com:51820".into(),
            addresses: vec!["10.0.0.2/32".into(), "fd00::2/128".into()],
            networks: vec!["0.0.0.0/0".into()],
            name_servers: vec!["10.0.0.1".into()],
            is_exclusive: true,
            keepalive: Some(25),
            ignored: vec!["PostUp".into()],
        };
        assert_eq!(Summary::read(&summary.write()), Some(summary.clone()));
        summary.is_exclusive = false;
        summary.keepalive = None;
        summary.ignored.clear();
        assert_eq!(Summary::read(&summary.write()), Some(summary));
    }

    #[test]
    fn wrong_summaries_are_refused() {
        for text in [
            "",
            "server",
            "rete 10.0.0.0/8",
            "server a\nmessaggi x",
            "server a\naltro b",
        ] {
            assert_eq!(Summary::read(text), None, "{text:?}");
        }
    }
}
