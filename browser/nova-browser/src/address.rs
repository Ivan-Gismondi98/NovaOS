//! Ciò che si scrive nella barra, e gli indirizzi che il browser accetta dal motore.

use std::net::IpAddr;

use nova_browser_network::Server;
use nova_passwords::Origin;

use crate::pages::SITE;

/// Come si vedono gli indirizzi delle pagine del browser, che per il motore stanno in [`SITE`].
const OWN: &str = "nova:prova/";
/// La pagina iniziale, che non passa dal motore.
pub(crate) const START: &str = "nova:inizio";
/// Le impostazioni, nemmeno.
pub(crate) const SETTINGS: &str = "nova:impostazioni";

pub(crate) const HISTORY: &str = "nova:cronologia";

/// Che cosa aprire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Start,
    Settings,
    History,
    /// Una pagina del browser, un sito o una ricerca, con l'indirizzo per il motore.
    Page(String),
}

/// Legge ciò che l'utente ha confermato con Invio. Un sito scritto senza `http://` si apre cifrato, e ciò che non è un
/// indirizzo si cerca, aggiungendo le parole a `search`.
pub(crate) fn parse(text: &str, search: &str) -> Target {
    let text = text.trim();
    if text.is_empty() || text == START {
        return Target::Start;
    }
    if text == SETTINGS {
        return Target::Settings;
    }
    if text == HISTORY {
        return Target::History;
    }
    if let Some(name) = text.strip_prefix(OWN) {
        return Target::Page(format!("{SITE}{name}"));
    }
    let is_word = |text: &str| text.contains(char::is_whitespace);
    let site = ["https://", "http://"].iter().find_map(|scheme| {
        let start = text.get(..scheme.len())?;
        start
            .eq_ignore_ascii_case(scheme)
            .then(|| &text[scheme.len()..])
    });
    match site {
        Some(site) if !site.is_empty() && !is_word(site) => Target::Page(text.into()),
        // `file:`, `data:` e `javascript:` scritti a mano servono quasi solo a chi vuole ingannare.
        None if !is_word(text) && is_host(text) => Target::Page(format!("https://{text}")),
        _ => Target::Page(format!("{search}{}", encode(text))),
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

/// Byte di un indirizzo conservato.
const MAX_LASTING: usize = 2048;

/// Il testo come parte di un indirizzo.
fn encode(text: &str) -> String {
    let mut result = String::new();
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                result.push(byte.into());
            }
            b' ' => result.push('+'),
            _ => result.push_str(&format!("%{byte:02X}")),
        }
    }
    result
}

/// Schema e resto dell'indirizzo di un sito, che il motore scrive sempre nello stesso modo.
fn split(address: &str) -> Option<(&'static str, &str)> {
    ["https://", "http://"]
        .into_iter()
        .find_map(|scheme| Some((scheme, address.strip_prefix(scheme)?)))
}

/// Dove comincia il nome del server, dopo un eventuale nome dell'utente.
fn host_start(rest: &str) -> usize {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    rest[..end].rfind('@').map_or(0, |at| at + 1)
}

/// Il server di un sito, e se la connessione con lui è cifrata.
pub(crate) fn server(address: &str) -> Option<(Server, bool)> {
    let (scheme, rest) = split(address)?;
    let is_encrypted = scheme == "https://";
    let rest = &rest[host_start(rest)..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let place = &rest[..end];
    // I due punti stanno anche dentro agli indirizzi IPv6, tra parentesi.
    let (host, port) = match place.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, port.parse().ok()?),
        _ => (place, if is_encrypted { 443 } else { 80 }),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() {
        return None;
    }
    let host = host.to_lowercase();
    Some((Server { host, port }, is_encrypted))
}

/// Il sito di un indirizzo: il nome registrato, che comprende tutti i suoi server. Vuoto per ciò che non viene da un sito.
///
/// Sotto alcuni nomi chiunque ne registra altri, come `co.uk` e `github.io`: li elenca la Public Suffix List.
pub(crate) fn site(address: &str) -> String {
    server(address).map_or_else(String::new, |(server, _)| site_of(&server.host).into())
}

/// Lo stesso, per il nome di un server.
pub(crate) fn site_of(host: &str) -> &str {
    if host.parse::<IpAddr>().is_ok() {
        return host;
    }
    let host = host.trim_end_matches('.');
    psl::domain_str(host).unwrap_or(host)
}

/// Il sito a cui appartiene una password scritta in questa pagina.
pub(crate) fn origin(address: &str) -> Option<Origin> {
    if address.starts_with(SITE) {
        return None;
    }
    let (scheme, rest) = split(address)?;
    let rest = &rest[host_start(rest)..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Origin::parse(&format!("{scheme}{}", &rest[..end]))
}

/// Indirizzo del motore, come lo vede l'utente. Il nome dell'utente non si mostra: `https://banca.it@altro.it/` sembrerebbe
/// un altro sito.
pub(crate) fn shown(address: &str) -> String {
    if let Some(name) = address.strip_prefix(SITE) {
        return format!("{OWN}{name}");
    }
    match split(address) {
        Some((scheme, rest)) => format!("{scheme}{}", &rest[host_start(rest)..]),
        None => address.into(),
    }
}

/// Indirizzo da conservare tra i preferiti, senza il nome dell'utente, che può contenere una password. Assente per ciò che
/// non è una pagina di un sito o del browser, e per gli indirizzi troppo lunghi.
pub(crate) fn lasting(address: &str) -> Option<String> {
    if address.len() > MAX_LASTING
        || address.contains(|letter: char| letter.is_whitespace() || letter.is_control())
    {
        return None;
    }
    let (_, rest) = split(address)?;
    server(address)?;
    let scheme = &address[..address.len() - rest.len()];
    Some(format!("{scheme}{}", &rest[host_start(rest)..]))
}

/// Il motore può mostrare questo indirizzo. Gli altri non glieli ha dati il browser: se dice di essere lì, mente.
pub(crate) fn is_possible(address: &str) -> bool {
    server(address).is_some()
        || ["about:", "blob:", "data:"]
            .iter()
            .any(|s| address.starts_with(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_a_registered_name() {
        for (address, expected) in [
            ("https://www.esempio.it/a", "esempio.it"),
            ("http://ESEMPIO.it:8080", "esempio.it"),
            ("https://a.b.esempio.co.uk/", "esempio.co.uk"),
            ("https://uno.github.io/", "uno.github.io"),
            ("https://negozio.prova/", "negozio.prova"),
            ("https://negozio.prova./", "negozio.prova"),
            ("http://192.168.1.1/", "192.168.1.1"),
            ("http://[::1]:80/", "::1"),
            ("http://router/", "router"),
            ("https://banca.it@altro.it/", "altro.it"),
            ("about:blank", ""),
        ] {
            assert_eq!(site(address), expected);
        }
    }

    const WORDS: &str = "https://cerca.test/?q=";

    #[test]
    fn typed_text_becomes_a_place() {
        let site = |address: &str| Target::Page(address.into());
        let words = |text: &str| Target::Page(format!("{WORDS}{text}"));
        for (text, expected) in [
            ("", Target::Start),
            (" nova:inizio ", Target::Start),
            ("nova:cronologia", Target::History),
            (
                "nova:prova/moduli.html",
                Target::Page(format!("{SITE}moduli.html")),
            ),
            ("esempio.it", site("https://esempio.it")),
            ("esempio.it/a?b=c d", words("esempio.it%2Fa%3Fb%3Dc+d")),
            ("città.it:8080/x", site("https://città.it:8080/x")),
            ("localhost", site("https://localhost")),
            ("HTTP://Esempio.it", site("HTTP://Esempio.it")),
            ("https://", words("https%3A%2F%2F")),
            ("gatti", words("gatti")),
            ("come stai", words("come+stai")),
            ("esempio.it:porta", words("esempio.it%3Aporta")),
            ("a..b", words("a..b")),
            ("file:///etc/passwd", words("file%3A%2F%2F%2Fetc%2Fpasswd")),
            ("javascript:alert(1)", words("javascript%3Aalert%281%29")),
            ("data:text/html,ciao", words("data%3Atext%2Fhtml%2Cciao")),
            ("è & é", words("%C3%A8+%26+%C3%A9")),
        ] {
            assert_eq!(parse(text, WORDS), expected, "{text}");
        }
    }

    #[test]
    fn the_engine_cannot_claim_to_be_elsewhere() {
        assert_eq!(shown(&format!("{SITE}a.html")), "nova:prova/a.html");
        assert!(is_possible(&format!("{SITE}a.html")) && is_possible("about:blank"));
        assert!(is_possible("https://banca.it/") && is_possible("http://[2001:db8::1]:8080/a"));
        for address in ["nova:inizio", "file:///x", "", "https://", "https://:80/"] {
            assert!(!is_possible(address), "{address}");
        }
    }

    #[test]
    fn the_real_server_is_the_one_shown() {
        for (address, host, port, is_encrypted, seen) in [
            ("https://a.it/b", "a.it", 443, true, "https://a.it/b"),
            (
                "http://A.it:81?x@y",
                "a.it",
                81,
                false,
                "http://A.it:81?x@y",
            ),
            ("https://banca.it@b.it/", "b.it", 443, true, "https://b.it/"),
            ("https://a:b@c@d.it", "d.it", 443, true, "https://d.it"),
            ("http://[::1]/", "::1", 80, false, "http://[::1]/"),
            ("http://[::1]:9/", "::1", 9, false, "http://[::1]:9/"),
        ] {
            let host = host.into();
            assert_eq!(server(address), Some((Server { host, port }, is_encrypted)));
            assert_eq!(shown(address), seen);
        }
    }
}
