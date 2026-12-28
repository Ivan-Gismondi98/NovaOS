//! Le operazioni del registro con parole comuni.

use nova_audit_log::Result as Outcome;

use crate::security::Entry;

/// Che cosa riguarda un'operazione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Subject {
    People,
    Computer,
}

use Subject::{Computer, People};

/// Le operazioni documentate in `docs/services/registro-delle-operazioni.md`.
const ACTIONS: [(&str, &str, Subject); 47] = [
    ("accesso", "Accesso", People),
    ("sblocco", "Sblocco dello schermo", People),
    ("schermo-bloccato", "Schermo bloccato", People),
    ("schermo-sbloccato", "Schermo sbloccato", People),
    ("sessione-avviata", "Sessione iniziata", People),
    ("sessione-terminata", "Sessione finita", People),
    ("amministrazione", "Password di amministratore", People),
    ("registro-letto", "Registro letto", People),
    ("password-modificata", "Password cambiata", People),
    ("password-sostituita", "Password sostituita", People),
    ("account-creato", "Utente creato", People),
    ("account-eliminato", "Utente eliminato", People),
    ("ruolo-modificato", "Ruolo cambiato", People),
    ("gruppo-creato", "Gruppo creato", People),
    ("gruppo-eliminato", "Gruppo eliminato", People),
    ("membro-aggiunto", "Utente aggiunto a un gruppo", People),
    ("membro-tolto", "Utente tolto da un gruppo", People),
    ("sistema-avviato", "Computer acceso", Computer),
    ("sistema-ripartito", "Sistema ripartito", Computer),
    ("servizio-escluso", "Servizio escluso", Computer),
    ("servizio-finito", "Servizio interrotto", Computer),
    ("limite-superato", "Troppe operazioni segnalate", Computer),
    (
        "disco-esterno-collegato",
        "Disco esterno collegato",
        Computer,
    ),
    ("disco-esterno-tolto", "Disco esterno tolto", Computer),
    ("dispositivo-collegato", "Scheda collegata", Computer),
    ("dispositivo-tolto", "Scheda tolta", Computer),
    (
        "applicazione-installata",
        "Applicazione installata",
        Computer,
    ),
    ("applicazione-rimossa", "Applicazione rimossa", Computer),
    (
        "editore-cambiato",
        "Editore dell'archivio cambiato",
        Computer,
    ),
    (
        "editore-diverso",
        "Applicazione di un altro editore",
        Computer,
    ),
    ("firma-diversa", "Applicazione con un'altra firma", Computer),
    (
        "versione-installata",
        "Versione del sistema installata",
        Computer,
    ),
    (
        "versione-confermata",
        "Versione del sistema confermata",
        Computer,
    ),
    (
        "versione-annullata",
        "Versione del sistema annullata",
        Computer,
    ),
    ("data-modificata", "Data e ora cambiate", Computer),
    ("orologio-alterato", "File dell'orologio rovinato", Computer),
    ("permessi-alterati", "File dei permessi rovinato", Computer),
    (
        "preferenze-alterate",
        "File delle preferenze rovinato",
        Computer,
    ),
    ("segreti-illeggibili", "Segreti illeggibili", Computer),
    ("segreti-eliminati", "Segreti eliminati", Computer),
    (
        "amministrazione-firewall",
        "Modifica del firewall permessa",
        Computer,
    ),
    ("vpn-aggiunta", "VPN aggiunta", Computer),
    ("vpn-rimossa", "VPN rimossa", Computer),
    ("vpn-collegata", "VPN collegata", Computer),
    ("vpn-scollegata", "VPN scollegata", Computer),
    ("scheda-autorizzata", "Scheda autorizzata", Computer),
    (
        "scheda-revocata",
        "Autorizzazione di una scheda tolta",
        Computer,
    ),
];

/// Operazioni con un nome che finisce con ciò che riguardano, per esempio `consenti-rete`.
const CHOICES: [(&str, &str); 3] = [
    ("consenti-", "Permesso concesso"),
    ("nega-", "Permesso negato"),
    ("dimentica-", "Scelta su un permesso tolta"),
];

/// Il nome dice già che qualcosa non va.
const FAILURES: [&str; 9] = [
    "servizio-escluso",
    "servizio-finito",
    "limite-superato",
    "firma-diversa",
    "editore-diverso",
    "orologio-alterato",
    "permessi-alterati",
    "preferenze-alterate",
    "segreti-illeggibili",
];

fn known(action: &str) -> Option<(&'static str, Subject)> {
    let mut actions = ACTIONS.iter();
    let action = actions.find(|(name, ..)| *name == action)?;
    Some((action.1, action.2))
}

pub(crate) fn subject(action: &str) -> Subject {
    known(action).map_or(Computer, |(_, subject)| subject)
}

/// Quella che non si conosce si mostra com'è: una riga non va mai nascosta.
pub(crate) fn title(entry: &Entry) -> String {
    let title = known(&entry.action).map(|(title, _)| title.to_owned());
    let title = title.or_else(|| {
        let mut choices = CHOICES.iter();
        choices.find_map(|(start, title)| {
            let what = entry.action.strip_prefix(start)?;
            Some(format!("{title}: {what}"))
        })
    });
    let title = title.unwrap_or_else(|| entry.action.replace('-', " "));
    match entry.result {
        Outcome::Success => title,
        _ if FAILURES.contains(&entry.action.as_str()) => title,
        Outcome::Failure => format!("{title}: non riuscita"),
        Outcome::Denied => format!("{title}: vietata"),
    }
}

/// Giorno e ora per l'utente.
pub(crate) fn date(entry: &Entry, utc_quarters: i8) -> String {
    let Some(seconds) = entry.date else {
        return "data sconosciuta".into();
    };
    let seconds = seconds.saturating_add_signed(i64::from(utc_quarters) * 15 * 60);
    let (year, month, day) = nova_ui::calendar(seconds);
    let (hours, minutes) = (seconds / 3600 % 24, seconds / 60 % 60);
    format!("{day:02}/{month:02}/{year}, {hours:02}:{minutes:02}")
}

pub(crate) fn detail(entry: &Entry, utc_quarters: i8) -> String {
    format!("{}, {}", entry.subject, date(entry, utc_quarters))
}

/// Vero se le parole, già senza accenti e maiuscole, compaiono tutte in ciò che si legge di un'operazione.
pub(crate) fn contains(entry: &Entry, words: &[String], utc_quarters: i8) -> bool {
    if words.is_empty() {
        return true;
    }
    let (title, detail) = (title(entry), detail(entry, utc_quarters));
    let text = nova_ui::fold(&format!(
        "{title} {detail} {} {}",
        entry.action, entry.origin
    ));
    words.iter().all(|word| text.contains(word.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(action: &str, result: Outcome) -> Entry {
        Entry {
            number: 7,
            date: Some(1_798_243_200),
            origin: "identita".into(),
            action: action.into(),
            subject: "mario".into(),
            result,
        }
    }

    #[test]
    fn every_operation_has_a_title() {
        for (action, expected) in [
            ("accesso", "Accesso"),
            ("consenti-rete", "Permesso concesso: rete"),
            ("mai-vista", "mai vista"),
        ] {
            assert_eq!(title(&entry(action, Outcome::Success)), expected);
        }
        assert_eq!(
            title(&entry("accesso", Outcome::Failure)),
            "Accesso: non riuscita"
        );
        assert_eq!(
            title(&entry("servizio-finito", Outcome::Failure)),
            "Servizio interrotto"
        );
    }

    #[test]
    fn dates_follow_the_user() {
        let known = entry("accesso", Outcome::Success);
        assert_eq!(detail(&known, 4), "mario, 26/12/2026, 01:00");
        assert_eq!(date(&known, -4), "25/12/2026, 23:00");
        let unknown = Entry {
            date: None,
            ..known
        };
        assert_eq!(date(&unknown, 4), "data sconosciuta");
    }

    #[test]
    fn words_are_found_in_what_is_shown() {
        let entry = entry("accesso", Outcome::Failure);
        let has = |words: &[&str]| {
            let words: Vec<_> = words.iter().map(|word| (*word).to_owned()).collect();
            contains(&entry, &words, 4)
        };
        assert!(has(&[]) && has(&["mario", "riuscita"]) && has(&["26/12", "identita"]));
        assert!(!has(&["mario", "anna"]));
    }

    #[test]
    fn known_operations_are_listed_once() {
        for (index, (name, ..)) in ACTIONS.iter().enumerate() {
            assert!(ACTIONS[..index].iter().all(|(other, ..)| other != name));
        }
        assert!(FAILURES.iter().all(|name| known(name).is_some()));
    }
}
