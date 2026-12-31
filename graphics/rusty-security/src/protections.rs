//! Che cosa protegge il computer, e che cosa manca ancora.

use nova_update_protocol::Versions;

/// Ciò che si può chiedere ai servizi. Assente se il servizio non risponde.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub firewall: Option<Firewall>,
    pub versions: Option<Versions>,
    /// Vero se il firmware impone Secure Boot, falso se non lo fa. Assente anche se non si sa.
    pub secure_boot: Option<bool>,
    /// Vero se i dati sono cifrati sul disco. Assente se non si sa.
    pub is_encrypted: Option<bool>,
}

impl Facts {
    /// Ciò che serve a chi dà i consigli.
    pub(crate) fn protections(&self) -> nova_advisor::Protections {
        nova_advisor::Protections {
            has_firewall: self.firewall.is_some(),
            ready: self.versions.and_then(|versions| versions.ready),
            failed: self.versions.and_then(|versions| versions.failed),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Firewall {
    /// Blocchi scelti da un amministratore, oltre a quelli che valgono sempre.
    pub rules: usize,
    /// La rete in uso è tra quelle di cui l'utente si fida. Assente senza una rete.
    pub is_private: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Protection {
    pub(crate) title: &'static str,
    pub(crate) state: &'static str,
    pub(crate) is_active: bool,
    pub(crate) text: String,
}

/// Che cosa controlla il firmware prima di avviare il computer.
fn disk(is_encrypted: Option<bool>) -> Protection {
    let (state, text) = match is_encrypted {
        Some(true) => (
            "Cifrato",
            "Chi ruba il disco non legge i documenti senza la frase dell'accensione. La funzione è ancora sperimentale. La frase si cambia nella schermata che la chiede.",
        ),
        Some(false) => (
            "Non cifrato",
            "Chi collega il disco a un altro computer può leggere i documenti di tutti. La cifratura si sceglie installando NOVA OS.",
        ),
        None => (
            "Sconosciuto",
            "Non risponde chi sa se il disco è cifrato. Se all'accensione NOVA OS non chiede una frase, non lo è.",
        ),
    };
    Protection {
        title: "Disco",
        state,
        is_active: is_encrypted == Some(true),
        text: text.into(),
    }
}

fn boot(secure_boot: Option<bool>) -> Protection {
    let (state, text) = match secure_boot {
        Some(true) => (
            "Protetto",
            "Secure Boot è attivo: il computer avvia solo programmi firmati. Anche i servizi e i programmi del sistema si controllano prima di usarli.",
        ),
        Some(false) => (
            "Non protetto",
            "Secure Boot è spento, o questo computer non lo ha: chi lo ha davanti può avviare un altro sistema da una chiavetta.",
        ),
        None => (
            "Sconosciuto",
            "Il programma che ha avviato il computer non dice se Secure Boot è attivo. Nel dubbio consideralo spento.",
        ),
    };
    Protection {
        title: "Avvio",
        state,
        is_active: secure_boot == Some(true),
        text: text.into(),
    }
}

/// In ordine: ciò che manca del tutto viene per ultimo.
pub(crate) fn list(facts: &Facts) -> Vec<Protection> {
    let unknown = |title, text: &str| Protection {
        title,
        state: "Non risponde",
        is_active: false,
        text: text.into(),
    };
    let firewall = facts.firewall.map_or_else(
        || unknown("Firewall", "Il servizio che lo gestisce non risponde."),
        |firewall| {
            let place = match firewall.is_private {
                Some(true) => {
                    "Ti fidi di questa rete: gli altri computer raggiungono solo le applicazioni a cui lo hai permesso."
                }
                Some(false) => {
                    "In questa rete gli altri computer non raggiungono le tue applicazioni."
                }
                None => "Ora il computer non è collegato a una rete.",
            };
            let rules = match firewall.rules {
                0 => String::new(),
                1 => " Un blocco in più è stato scelto da un amministratore.".into(),
                count => format!(" Altri {count} blocchi sono stati scelti da un amministratore."),
            };
            Protection {
                title: "Firewall",
                state: "Attivo",
                is_active: true,
                text: format!("{place}{rules}"),
            }
        },
    );
    let system = facts.versions.map_or_else(
        || {
            let text = "Su questo disco non si possono installare nuove versioni del sistema senza reinstallarlo.";
            Protection {
                state: "Senza aggiornamenti",
                ..unknown("Sistema", text)
            }
        },
        |versions| {
            let [major, minor, patch] = versions.active;
            let mut text = format!(
                "È in uso la versione {major}.{minor}.{patch}. I suoi file non si possono cambiare mentre il computer è acceso, e una versione nuova si installa solo se la firma è giusta."
            );
            if versions.ready.is_some() {
                text += " Una versione nuova si userà dal prossimo avvio.";
            }
            Protection {
                title: "Sistema",
                state: "In sola lettura",
                is_active: true,
                text,
            }
        },
    );
    let always = |title, state, is_active, text: &str| Protection {
        title,
        state,
        is_active,
        text: text.into(),
    };
    vec![
        firewall,
        system,
        always(
            "Applicazioni",
            "Separate",
            true,
            "Ognuna vede solo i propri dati e ciò che le hai permesso. I permessi si cambiano nelle Impostazioni.",
        ),
        disk(facts.is_encrypted),
        boot(facts.secure_boot),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_missing_is_never_active() {
        let facts = Facts {
            firewall: Some(Firewall {
                rules: 2,
                is_private: Some(false),
            }),
            versions: Some(Versions {
                active: [1, 0, 0],
                ready: None,
                failed: None,
            }),
            secure_boot: Some(false),
            is_encrypted: Some(false),
        };
        let active = |facts: &Facts| {
            let list = list(facts).into_iter();
            list.filter(|protection| protection.is_active)
                .map(|protection| protection.title)
                .collect::<Vec<_>>()
        };
        assert_eq!(active(&facts), ["Firewall", "Sistema", "Applicazioni"]);
        assert_eq!(active(&Facts::default()), ["Applicazioni"]);
        // Solo una risposta certa del firmware conta come protezione.
        let boot = |secure_boot| {
            let facts = Facts {
                secure_boot,
                ..Facts::default()
            };
            let boot = list(&facts).pop().unwrap();
            assert_eq!(boot.title, "Avvio");
            (boot.state, boot.is_active)
        };
        assert_eq!(boot(Some(true)), ("Protetto", true));
        assert_eq!(boot(Some(false)), ("Non protetto", false));
        assert_eq!(boot(None), ("Sconosciuto", false));
        let disk = |is_encrypted| {
            let facts = Facts {
                is_encrypted,
                ..Facts::default()
            };
            let list = list(&facts).into_iter();
            let mut disk = list.filter(|protection| protection.title == "Disco");
            let disk = disk.next().unwrap();
            (disk.state, disk.is_active)
        };
        assert_eq!(disk(Some(true)), ("Cifrato", true));
        assert_eq!(disk(Some(false)), ("Non cifrato", false));
        assert_eq!(disk(None), ("Sconosciuto", false));
        assert!(list(&facts)[0].text.contains("Altri 2 blocchi"));
    }
}
