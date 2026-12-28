//! Pagine contenute nel browser. Senza la rete sono le sole che si possono aprire.

/// Sito inventato: `.invalid` non appartiene a nessuno, per norma.
pub(crate) const SITE: &str = "https://prova.nova.invalid/";

/// Nome, titolo e descrizione delle pagine proposte all'inizio.
pub(crate) const LISTED: [(&str, &str, &str); 3] = [
    (
        "testo.html",
        "Testo e colori",
        "Caratteri, tabelle, sfumature e ombre",
    ),
    ("moduli.html", "Moduli", "Campi, menu, pulsanti e domande"),
    (
        "disegno.html",
        "Disegno",
        "Un programma JavaScript con cui disegnare",
    ),
];

const FILES: [(&str, &str, &[u8]); 5] = [
    ("testo.html", HTML, include_bytes!("../pagine/testo.html")),
    ("moduli.html", HTML, include_bytes!("../pagine/moduli.html")),
    (
        "disegno.html",
        HTML,
        include_bytes!("../pagine/disegno.html"),
    ),
    (
        "stile.css",
        "text/css; charset=utf-8",
        include_bytes!("../pagine/stile.css"),
    ),
    (
        "disegno.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../pagine/disegno.js"),
    ),
];
const HTML: &str = "text/html; charset=utf-8";

/// Tipo e contenuto di una pagina o di una sua parte. Ciò che segue `?` è per la pagina.
pub(crate) fn find(address: &str) -> Option<(&'static str, &'static [u8])> {
    let name = address.strip_prefix(SITE)?;
    let name = &name[..name.find(['?', '#']).unwrap_or(name.len())];
    let (_, kind, content) = FILES.iter().find(|(file, ..)| *file == name)?;
    Some((kind, content))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_pages_are_found() {
        for (name, ..) in LISTED {
            assert!(find(&format!("{SITE}{name}")).is_some(), "{name}");
        }
        let query = find(&format!("{SITE}moduli.html?nome=Anna&x=../y#fine"));
        assert_eq!(query, find(&format!("{SITE}moduli.html")));
        for other in ["", "altro.html", "../testo.html", "testo.html/"] {
            assert_eq!(find(&format!("{SITE}{other}")), None, "{other}");
        }
        assert_eq!(find("https://prova.nova.invalid.altro.it/testo.html"), None);
    }
}
