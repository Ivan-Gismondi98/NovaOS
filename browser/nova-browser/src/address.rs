//! Ciò che si scrive nella barra, e gli indirizzi che il browser accetta dal motore.

use crate::pages::SITE;

/// Come si vedono gli indirizzi delle pagine del browser, che per il motore stanno in [`SITE`].
const OWN: &str = "nova:prova/";
/// La pagina iniziale, che non passa dal motore.
pub(crate) const START: &str = "nova:inizio";

/// Che cosa aprire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Start,
    /// Una pagina del browser, con l'indirizzo per il motore.
    Own(String),
    /// Un sito, che questa versione non può raggiungere.
    Site(String),
    /// Non è un indirizzo.
    Words(String),
}

/// Legge ciò che l'utente ha scritto. Nulla esce dal computer: un testo qualsiasi non si cerca.
pub(crate) fn parse(text: &str) -> Target {
    let text = text.trim();
    if text.is_empty() || text == START {
        return Target::Start;
    }
    if let Some(name) = text.strip_prefix(OWN) {
        return Target::Own(format!("{SITE}{name}"));
    }
    let is_word = |text: &str| text.contains(char::is_whitespace);
    let site = ["https://", "http://"].iter().find_map(|scheme| {
        let start = text.get(..scheme.len())?;
        start
            .eq_ignore_ascii_case(scheme)
            .then(|| &text[scheme.len()..])
    });
    match site {
        Some(site) if !site.is_empty() && !is_word(site) => Target::Site(text.into()),
        // `file:`, `data:` e `javascript:` scritti a mano servono quasi solo a chi vuole ingannare.
        None if !is_word(text) && is_host(text) => Target::Site(format!("https://{text}")),
        _ => Target::Words(text.into()),
    }
}

/// `esempio.it`, `esempio.it/pagina`, `localhost:8080`.
fn is_host(text: &str) -> bool {
    let end = text.find(['/', '?', '#']).unwrap_or(text.len());
    let (host, port) = match text[..end].rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (&text[..end], None),
    };
    let has_port = port.is_some_and(|port| port.parse::<u16>().is_ok());
    let is_label = |label: &str| {
        !label.is_empty()
            && label
                .chars()
                .all(|letter| letter.is_alphanumeric() || letter == '-')
    };
    (port.is_none() || has_port)
        && host.split('.').all(is_label)
        && (host == "localhost" || host.contains('.'))
}

/// Indirizzo del motore, come lo vede l'utente.
pub(crate) fn shown(address: &str) -> String {
    match address.strip_prefix(SITE) {
        Some(name) => format!("{OWN}{name}"),
        None => address.into(),
    }
}

/// Il motore può mostrare questo indirizzo. Gli altri non glieli ha dati il browser: se dice di essere lì, mente.
pub(crate) fn is_possible(address: &str) -> bool {
    address.starts_with(SITE)
        || ["about:", "blob:", "data:"]
            .iter()
            .any(|s| address.starts_with(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_becomes_a_place() {
        let site = |address: &str| Target::Site(address.into());
        let words = |text: &str| Target::Words(text.into());
        for (text, expected) in [
            ("", Target::Start),
            (" nova:inizio ", Target::Start),
            (
                "nova:prova/moduli.html",
                Target::Own(format!("{SITE}moduli.html")),
            ),
            ("esempio.it", site("https://esempio.it")),
            ("esempio.it/a?b=c d", words("esempio.it/a?b=c d")),
            ("città.it:8080/x", site("https://città.it:8080/x")),
            ("localhost", site("https://localhost")),
            ("HTTP://Esempio.it", site("HTTP://Esempio.it")),
            ("https://", words("https://")),
            ("gatti", words("gatti")),
            ("come stai", words("come stai")),
            ("esempio.it:porta", words("esempio.it:porta")),
            ("a..b", words("a..b")),
            ("file:///etc/passwd", words("file:///etc/passwd")),
            ("javascript:alert(1)", words("javascript:alert(1)")),
            ("data:text/html,ciao", words("data:text/html,ciao")),
            ("è", words("è")),
        ] {
            assert_eq!(parse(text), expected, "{text}");
        }
    }

    #[test]
    fn the_engine_cannot_claim_to_be_elsewhere() {
        assert_eq!(shown(&format!("{SITE}a.html")), "nova:prova/a.html");
        assert!(is_possible(&format!("{SITE}a.html")) && is_possible("about:blank"));
        for address in ["https://banca.it/", "nova:inizio", "file:///x", ""] {
            assert!(!is_possible(address), "{address}");
        }
    }
}
