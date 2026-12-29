//! Spiegazioni per l'utente.

use nova_password_archive::{Entry, Error, MIN_PASSWORD};
use nova_passwords::{Origin, Warning, check, reused};

pub(crate) const DAMAGED_COPY: &str = "Questa copia è alterata o incompleta e non si può aprire. Torna indietro per \
                                       sceglierne un'altra.";

pub(crate) fn explain(error: Error) -> &'static str {
    match error {
        Error::Key => "Non è quella giusta.",
        Error::Short => "È troppo breve.",
        Error::Damaged => {
            "L'archivio è alterato o incompleto e non si può aprire. RustyVault non lo cancella: se ne hai una copia \
             puoi usarla al suo posto."
        }
        Error::Limit => "Le voci sono troppe, o un testo è troppo lungo.",
        Error::Random => {
            "Il computer non fornisce numeri casuali: per sicurezza non è cambiato nulla."
        }
        Error::Memory => {
            "Non c'è abbastanza memoria libera. Chiudi qualche applicazione e riprova."
        }
    }
}

pub(crate) fn too_short() -> String {
    format!(
        "Servono almeno {MIN_PASSWORD} caratteri. Una frase di più parole è facile da ricordare."
    )
}

/// Avvisi sulla password di una voce.
pub(crate) fn warnings(entry: &Entry) -> Vec<&'static str> {
    if entry.password.is_empty() {
        return Vec::new();
    }
    let origin = Origin::parse(&entry.site);
    let site = origin.as_ref().map_or(&**entry.title, Origin::host);
    check(&entry.password, &[&entry.user, site])
        .into_iter()
        .map(|warning| match warning {
            Warning::Short => "Ha meno di 12 caratteri.",
            Warning::Common => "È tra le più usate al mondo.",
            Warning::Personal => "Contiene il tuo nome o quello del sito.",
            Warning::Predictable => "È fatta soprattutto di ripetizioni o sequenze.",
        })
        .collect()
}

/// Per ogni voce, vero se un'altra ha la stessa password.
pub(crate) fn repeated(entries: &[Entry]) -> Vec<bool> {
    let mut repeated = vec![false; entries.len()];
    for group in reused(entries.iter().map(|entry| entry.password.as_str())) {
        for position in group {
            repeated[position] = !entries[position].password.is_empty();
        }
    }
    repeated
}
