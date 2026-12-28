//! Testi per l'utente.

use nova_package::PublicKey;
use nova_package_protocol::Refusal;
use nova_repository::PlanError;

use crate::archive::Archive;
use crate::store::{Failure, Job};

/// Nome di un archivio, o l'indirizzo se l'elenco non è mai arrivato.
pub(crate) fn name(archive: &Archive) -> &str {
    if archive.name.is_empty() {
        &archive.address
    } else {
        &archive.name
    }
}

pub(crate) fn applications(count: usize) -> String {
    match count {
        1 => "un'applicazione".into(),
        _ => format!("{count} applicazioni"),
    }
}

/// L'inizio della chiave, che basta a confrontarla con quella pubblicata dall'autore.
pub(crate) fn signature(key: &PublicKey) -> String {
    let text = key.to_string();
    let groups = text.as_bytes().chunks(4).take(4);
    let groups: Vec<_> = groups.map(String::from_utf8_lossy).collect();
    groups.join(" ")
}

/// Che cosa è stato installato, o niente.
pub(crate) fn done(jobs: &[Job]) -> Option<String> {
    Some(match jobs {
        [] => return None,
        [job] => format!(
            "«{}» {} è installata.",
            job.entry.manifest.title, job.entry.manifest.version
        ),
        jobs => format!("Installate {}.", applications(jobs.len())),
    })
}

pub(crate) fn explain_plan(error: &PlanError) -> String {
    match error {
        PlanError::NotFound(name) => {
            format!("Le serve anche «{name}», che questo archivio non ha in una versione adatta.")
        }
        PlanError::Cycle(name) => {
            format!(
                "Non si può installare: «{name}» richiede sé stessa. È un errore dell'archivio."
            )
        }
    }
}

/// `title` è il nome dell'applicazione che non si è installata.
pub(crate) fn explain(failure: &Failure, title: &str) -> String {
    let refusal = match failure {
        Failure::Password => return "La password non è giusta".into(),
        Failure::Blocked(seconds) => {
            return format!("Troppi tentativi: riprova tra {seconds} secondi");
        }
        Failure::NotAdministrator => {
            return "Solo un amministratore può installare applicazioni.".into();
        }
        Failure::Download(reason) => return format!("«{title}» non è arrivata. {reason}"),
        Failure::Stopped => return "Installazione annullata.".into(),
        Failure::Unavailable => {
            return format!("«{title}» non si è installata. Riprova tra poco.");
        }
        Failure::Refused(refusal) => refusal,
    };
    let reason = match refusal {
        Refusal::Package => "Il pacchetto è rovinato o alterato.".into(),
        Refusal::System(version) => format!("Richiede NOVA OS {version} o successivo."),
        Refusal::Publisher => {
            "Porta il nome di un'applicazione già usata su questo computer, ma l'ha firmata qualcun altro. Oppure contiene \
             caratteri, che pubblica solo il progetto NOVA OS."
                .into()
        }
        Refusal::Older(version) => format!("È già installata la {version}, più recente."),
        Refusal::Missing(name) => format!("Le serve «{name}», in una versione adatta."),
        Refusal::Needed(name) => format!("«{name}» ha bisogno della versione installata."),
        Refusal::Limit => "Ci sono troppe applicazioni: rimuovine una dalle Impostazioni.".into(),
        Refusal::Full => "Lo spazio sul disco non basta.".into(),
        Refusal::Busy => "Un altro amministratore sta installando qualcosa. Riprova tra poco.".into(),
        Refusal::Denied => "Il permesso è scaduto: riscrivi la password.".into(),
        Refusal::NotFound | Refusal::Request | Refusal::Unavailable => "Riprova tra poco.".into(),
    };
    format!("«{title}» non si è installata. {reason}")
}
