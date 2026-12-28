//! Parole per l'utente.

use nova_disk_repair::protocol::{Effect, Entry, Failure, Kept, Kind};
use nova_ui::size;

use crate::split::Contents;

/// Caratteri di un percorso da mostrare. Di uno più lungo si vede la fine, che contiene il nome.
const LONGEST: usize = 160;

/// Un percorso letto dal disco, con ciò che confonderebbe chi legge reso visibile.
pub(crate) fn path(bytes: &[u8], is_whole: bool) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut characters: Vec<char> = text.chars().map(visible).collect();
    let is_cut = characters.len() > LONGEST;
    if is_cut {
        characters.drain(..characters.len() - LONGEST);
    }
    let start = if is_cut || !is_whole { "…" } else { "" };
    let text: String = characters.into_iter().collect();
    format!("{start}{text}")
}

/// Un nome può contenere caratteri di controllo, o che invertono il verso della scrittura per sembrare un altro.
fn visible(character: char) -> char {
    match character {
        '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}'
        | '\u{feff}' => char::REPLACEMENT_CHARACTER,
        other if other.is_control() => char::REPLACEMENT_CHARACTER,
        other => other,
    }
}

/// Ultima parte di un percorso già adattato.
pub(crate) fn name(path: &str) -> &str {
    path.rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

pub(crate) fn count(number: u64, one: &str, many: &str) -> String {
    match number {
        1 => format!("1 {one}"),
        number => format!("{number} {many}"),
    }
}

pub(crate) fn failure(failure: Failure) -> &'static str {
    match failure {
        Failure::Busy => {
            "Un altro programma sta usando il disco. Chiudi ciò che lo usa, per esempio la sua cartella in RustyFiles, e riprova."
        }
        Failure::Request => "La richiesta non è riuscita. Controlla di nuovo il disco.",
        Failure::Missing => "Il disco è stato tolto. Ricollegalo e controllalo di nuovo.",
        Failure::Disk => {
            "Il disco non risponde o ha parti illeggibili. Conviene fermarsi e copiare altrove i file prima di ogni altra cosa."
        }
        Failure::Damaged => {
            "Il disco è troppo danneggiato: non si riconosce più come è organizzato. Nulla è stato modificato."
        }
        Failure::Unsupported => "Questo disco usa funzioni che RustyDisks non conosce ancora.",
        Failure::ReadOnly => "Il disco è protetto dalla scrittura: si può solo leggere.",
        Failure::Changed => {
            "Il disco è cambiato dopo il controllo. Nulla è stato eliminato: guarda di nuovo che cosa è danneggiato."
        }
        Failure::Full => {
            "Sul disco non c'è posto per conservare ciò che resta. Nulla è stato eliminato."
        }
        Failure::Destination => {
            "Non si può copiare dove hai scelto. Il posto può essere finito, il disco può essere stato tolto o essere di sola lettura."
        }
        Failure::SameDisk => {
            "Per copiare i file serve un altro disco: questo è lo stesso da riparare."
        }
        Failure::Report => {
            "Il rapporto non si può scrivere nei Documenti, e senza rapporto non si elimina nulla."
        }
        Failure::Stopped => "Interrotto.",
    }
}

/// Perché un volume non è stato allungato.
pub(crate) fn extension(reason: Failure) -> &'static str {
    match reason {
        Failure::Busy => {
            "Un altro volume dello stesso disco è in uso. Chiudi ciò che lo usa, per esempio la sua cartella in RustyFiles, e riprova."
        }
        Failure::Request => {
            "Il volume non si può allungare fin lì. Nulla è cambiato: controlla di nuovo il disco e scegli un'altra lunghezza."
        }
        Failure::Full => {
            "Il volume non si può allungare: nel posto che serve per descrivere lo spazio nuovo ci sono dei file. Nulla è cambiato."
        }
        Failure::Changed => "Il disco è cambiato dopo il controllo. Controllalo di nuovo.",
        Failure::Damaged => {
            "Il volume non si riconosce più. Conviene copiare altrove i file prima di ogni altra cosa."
        }
        other => failure(other),
    }
}

/// Che cosa contiene un volume da eliminare.
pub(crate) fn contents(contents: &Contents) -> String {
    let (names, total) = match contents {
        Contents::Files { count: 0, .. } => return "È vuoto.".into(),
        Contents::Files { names, count, .. } => (names, *count),
        Contents::Unreadable | Contents::Busy => {
            return "Il suo contenuto non si può leggere: può contenere dei file.".into();
        }
    };
    let shown: Vec<_> = names
        .iter()
        .map(|name| path(name.as_bytes(), true))
        .collect();
    let mut text = format!("Contiene: {}", shown.join(", "));
    let others = total.saturating_sub(shown.len() as u64);
    if others > 0 {
        text.push_str(&format!(" e altri {others}"));
    }
    text.push('.');
    text
}

/// Perché un volume non è stato creato o eliminato.
pub(crate) fn division(reason: Failure) -> &'static str {
    match reason {
        Failure::Busy => {
            "Un volume di questo disco è in uso. Chiudi ciò che lo usa, per esempio la sua cartella in RustyFiles, e riprova."
        }
        Failure::Missing => {
            "Il disco è stato tolto o è cambiato. Nulla è stato modificato: scegli di nuovo."
        }
        Failure::Unsupported => {
            "Questo disco non si può modificare: è protetto dalla scrittura, oppure lo spazio è troppo piccolo."
        }
        _ => "Il disco non risponde. Ricollegalo e riprova.",
    }
}

/// Che cosa manca.
pub(crate) fn damage(entry: &Entry) -> String {
    let is_folder = entry.kind == Some(Kind::Directory);
    let what = if is_folder {
        "della cartella"
    } else {
        "del file"
    };
    match entry.damage {
        Kept::Content {
            size: Some(total),
            readable,
        } => format!(
            "Una parte {what} è persa: si leggono {} su {}.",
            size(readable),
            size(total)
        ),
        Kept::Content {
            size: None,
            readable,
        } => format!(
            "La descrizione {what} è danneggiata: si leggono {}.",
            size(readable)
        ),
        Kept::Shared { .. } => {
            "Alcune parti risultano anche di altri file: solo uno di loro può avere il contenuto giusto.".into()
        }
        Kept::Folder { names: 0 } => {
            "La cartella è danneggiata e non se ne legge più alcun nome.".into()
        }
        Kept::Folder { names } => format!(
            "La cartella è danneggiata: {} ancora.",
            match names {
                1 => "si legge 1 nome".into(),
                names => format!("si leggono {names} nomi"),
            }
        ),
        Kept::Name => "Il file non esiste più: ne resta soltanto il nome.".into(),
        Kept::Attributes => {
            "Le informazioni aggiuntive non sono valide. Il contenuto non è coinvolto.".into()
        }
        Kept::Journal => {
            "L'elenco delle ultime modifiche non si legge: quelle non completate non si possono recuperare.".into()
        }
    }
}

/// Che cosa succede confermando.
pub(crate) fn effect(effect: Effect) -> String {
    match effect {
        Effect::Kept { size: total, .. } => format!(
            "Se confermi: il file resta, lungo {}, con zeri nelle parti perse.",
            size(total)
        ),
        Effect::Separated => {
            "Se confermi: il file avrà una copia propria delle parti in comune. Nulla è eliminato, ma il contenuto può essere sbagliato.".into()
        }
        Effect::Folder { .. } => {
            "Se confermi: la cartella resta, con i nomi che si leggono. Gli altri file torneranno in «lost+found» con la correzione, senza il loro nome.".into()
        }
        Effect::Moved => {
            "Se confermi: la cartella resta in un posto solo e perde i nomi di troppo.".into()
        }
        Effect::Removed => {
            "Se confermi: viene eliminato del tutto, perché non se ne legge nulla di utile.".into()
        }
        Effect::Name => "Se confermi: viene eliminato soltanto il nome.".into(),
        Effect::Attributes { is_part_kept: true } => {
            "Se confermi: restano le informazioni aggiuntive valide, le altre vengono eliminate.".into()
        }
        Effect::Attributes {
            is_part_kept: false,
        } => "Se confermi: le informazioni aggiuntive vengono eliminate.".into(),
        Effect::Journal => {
            "Se confermi: le ultime modifiche non completate vengono dimenticate.".into()
        }
    }
}

/// Nome della scelta che conferma.
pub(crate) fn confirm(effect: Effect) -> &'static str {
    match effect {
        Effect::Kept { .. } => "Elimina la parte persa",
        Effect::Separated => "Separa il file",
        Effect::Folder { .. } => "Elimina la parte persa della cartella",
        Effect::Moved => "Elimina i nomi di troppo",
        Effect::Removed => "Elimina definitivamente",
        Effect::Name => "Elimina il nome",
        Effect::Attributes { .. } => "Elimina le informazioni non valide",
        Effect::Journal => "Elimina le modifiche non completate",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cannot_deceive() {
        assert_eq!(path(b"/foto/mare.jpg", true), "/foto/mare.jpg");
        assert_eq!(path(b"mare.jpg", false), "…mare.jpg");
        assert_eq!(path(b"/a\n\xff\x1b", true), "/a\u{fffd}\u{fffd}\u{fffd}");
        assert_eq!(
            path("/a\u{202e}gpj.exe".as_bytes(), true),
            "/a\u{fffd}gpj.exe"
        );
        let long = path(&[b'a'; 1000], true);
        assert_eq!(long.chars().count(), LONGEST + 1);
        assert_eq!(name("/foto/mare.jpg"), "mare.jpg");
        assert_eq!(name("/"), "/");
    }
}
