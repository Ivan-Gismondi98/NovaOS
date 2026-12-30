//! Web Shield di NOVA Browser: decide quali richieste di una pagina non partono, e quali siti meritano un avviso.
//!
//! Non usa la rete e non conserva nulla: le regole sono in questo programma, e gli indirizzi non escono dal computer.
//! Il motore usa [`Rules`], il browser anche [`suspect`] e [`is_program`].

#![forbid(unsafe_code)]

mod lists;
mod names;
mod punycode;

use std::collections::BTreeSet;

pub use names::{Suspicion, suspect};

/// Che cosa fa chi riceve una richiesta partita dalla pagina di un altro.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Sceglie e mostra pubblicità.
    Ads,
    /// Conta e osserva chi visita i siti.
    Statistics,
    /// Pulsanti e riquadri dei social network.
    Social,
    /// Carica i programmi di altri, scelti dal sito. Alcuni siti lo usano anche per funzionare.
    Loaders,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Ads, Self::Statistics, Self::Social, Self::Loaders];

    /// Il suo posto in [`Rules::kinds`].
    #[must_use]
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Tutti i [`Kind`].
pub const ALL_KINDS: u8 = 0b1111;
/// Quelli che si possono togliere senza che un sito smetta di funzionare, salvo casi rari.
pub const BALANCED: u8 = Kind::Ads.bit() | Kind::Statistics.bit();

/// Che cosa si ferma, e dove no.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// Unione di [`Kind::bit`].
    pub kinds: u8,
    /// Siti le cui pagine possono chiedere tutto, come li dà [`site`].
    pub allowed: BTreeSet<String>,
}

impl Rules {
    /// Le pagine di questo server possono chiedere tutto.
    #[must_use]
    pub fn allows(&self, page: &str) -> bool {
        self.allowed.iter().any(|site| is_within(page, site))
    }

    /// Perché una richiesta a `target`, partita da una pagina di `page`, non deve partire. Assente se può.
    #[must_use]
    pub fn judge(&self, page: &str, target: &str) -> Option<Kind> {
        let entry = lists::find(target)?;
        let is_own =
            is_within(page, entry.name) || entry.owners.iter().any(|owner| is_within(page, owner));
        (self.kinds & entry.kind.bit() != 0 && !is_own && !self.allows(page)).then_some(entry.kind)
    }
}

/// `host` è `site`, o una sua parte.
fn is_within(host: &str, site: &str) -> bool {
    host.strip_suffix(site)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Il nome con cui l'utente indica un sito: le sue parti lo seguono.
#[must_use]
pub fn site(host: &str) -> &str {
    host.strip_prefix("www.").unwrap_or(host)
}

/// Estensioni dei file che altri sistemi, o NOVA OS con il suo traduttore, eseguono.
const PROGRAMS: [&str; 30] = [
    "exe", "msi", "msix", "scr", "com", "bat", "cmd", "pif", "cpl", "ps1", "vbs", "vbe", "wsf",
    "hta", "lnk", "reg", "jar", "apk", "app", "dmg", "pkg", "deb", "rpm", "run", "appimage", "sh",
    "py", "pl", "desktop", "nova",
];
/// Estensioni che si aprono e basta. Prima di una delle precedenti servono solo a nasconderla.
const DOCUMENTS: [&str; 16] = [
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "txt", "rtf", "jpg", "jpeg",
    "png", "mp3", "mp4",
];

/// Che cosa dice un file dal suo nome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    /// È un programma.
    Plain,
    /// È un programma, e il nome finge che sia un documento: `fattura.pdf.exe`.
    Disguised,
}

/// Il file è un programma, a giudicare dal nome. Il contenuto non si guarda.
#[must_use]
pub fn is_program(name: &str) -> Option<Program> {
    let name = name.to_lowercase();
    let mut parts = name.rsplit('.').map(str::trim);
    let last = parts.next()?;
    let before = parts.next()?;
    PROGRAMS.contains(&last).then(|| {
        if DOCUMENTS.contains(&before) {
            Program::Disguised
        } else {
            Program::Plain
        }
    })
}

#[cfg(test)]
mod tests;
