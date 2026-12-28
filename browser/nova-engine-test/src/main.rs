//! Usa il motore di NOVA Browser come farà il browser, al posto della sessione. Lo stesso programma fa da accesso.
//!
//! Con il motore finto prova i limiti e gli errori. Con Servo prova le pagine. Su Linux,
//! `nova-engine-test <motore> <immagine>` ripete le stesse pagine e conserva l'immagine con cui confrontare quella di NOVA
//! OS.

#![forbid(unsafe_code)]
#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

#[cfg(target_os = "nova")]
mod isolation;
#[cfg(target_os = "nova")]
mod login;
mod pages;
#[cfg(not(target_os = "nova"))]
mod reference;

/// Cartella del motore.
#[cfg(target_os = "nova")]
const TEMPORARY: &str = "/dati/motore";

#[cfg(target_os = "nova")]
fn main() {
    use std::path::Path;

    if std::env::args().next().as_deref() == Some("accesso") {
        return login::log_in();
    }

    for (root, check) in [
        ("/programmi/motore-finto", isolation::run as fn(&Path)),
        ("/programmi/motore", pages::run_isolated),
    ] {
        let root = Path::new(root);
        if root.exists() {
            check(root);
        }
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    reference::run();
}
