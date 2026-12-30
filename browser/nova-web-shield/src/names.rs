//! Nomi di siti che possono ingannare. Sono indizi: un sito onesto può somigliare a un altro, quindi l'utente può
//! continuare; e uno disonesto può avere un nome qualsiasi.

use std::net::IpAddr;

use crate::is_within;
use crate::punycode::decode;

/// Perché il nome di un sito merita un avviso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Suspicion {
    /// Somiglia a questo sito, e non lo è.
    Resembles(String),
    /// Mescola lettere di alfabeti diversi che sembrano uguali. Contiene il nome come lo legge una persona.
    MixedLetters(String),
    /// Contiene il nome di questa azienda e parole come «accesso», e non è il suo sito.
    Pretends(String),
    /// Un numero di Internet al posto del nome.
    Number,
}

/// I siti di cui più spesso qualcuno finge di essere, scelti tra quelli usati in Italia: nome, e ogni altro sito
/// dell'azienda che lo contiene o gli somiglia.
const FAMOUS: &[(&str, &[&str])] = &[
    ("paypal.com", &["paypal.me", "paypalobjects.com"]),
    (
        "amazon.it",
        &["amazon.com", "amazonaws.com", "media-amazon.com"],
    ),
    (
        "google.com",
        &["google.it", "withgoogle.com", "googleapis.com"],
    ),
    (
        "microsoft.com",
        &["microsoftonline.com", "microsoft365.com"],
    ),
    ("apple.com", &["cdn-apple.com"]),
    ("icloud.com", &[]),
    ("facebook.com", &["facebook.net"]),
    ("instagram.com", &["cdninstagram.com"]),
    ("whatsapp.com", &["whatsapp.net"]),
    ("telegram.org", &[]),
    ("linkedin.com", &[]),
    ("netflix.com", &[]),
    ("spotify.com", &[]),
    (
        "github.com",
        &["github.io", "githubusercontent.com", "githubassets.com"],
    ),
    ("dropbox.com", &["dropboxusercontent.com"]),
    ("ebay.it", &["ebay.com", "ebaystatic.com"]),
    ("subito.it", &[]),
    ("satispay.com", &[]),
    ("postepay.it", &["poste.it"]),
    ("poste.it", &["posteitaliane.it"]),
    ("intesasanpaolo.com", &[]),
    ("unicredit.it", &["unicreditgroup.eu"]),
    ("bancobpm.it", &[]),
    ("finecobank.com", &[]),
    ("mediolanum.it", &["bancamediolanum.it"]),
    ("nexi.it", &[]),
    ("inps.it", &[]),
    (
        "agenziaentrate.gov.it",
        &["agenziaentrateriscossione.gov.it"],
    ),
    ("aruba.it", &["arubapec.it"]),
    ("enel.it", &["enel.com"]),
];

/// Parole che chi inganna aggiunge al nome di un altro.
const BAIT: [&str; 24] = [
    "accedi",
    "accesso",
    "account",
    "aggiorna",
    "aggiornamento",
    "assistenza",
    "blocco",
    "cliente",
    "clienti",
    "conferma",
    "conto",
    "login",
    "pagamento",
    "pagamenti",
    "premio",
    "rimborso",
    "secure",
    "security",
    "sicurezza",
    "signin",
    "support",
    "supporto",
    "verifica",
    "verify",
];

/// Lettera latina a cui una lettera somiglia.
fn latin(letter: char) -> char {
    match letter {
        'а' | 'α' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ą' => 'a',
        'в' | 'β' => 'b',
        'с' | 'ϲ' | 'ç' | 'ć' | 'č' => 'c',
        'ԁ' | 'ď' | 'đ' => 'd',
        'е' | 'ё' | 'ε' | 'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ɡ' | 'ğ' | 'ġ' => 'g',
        'һ' | 'ħ' => 'h',
        'і' | 'ї' | 'ι' | 'ì' | 'í' | 'î' | 'ï' | 'ı' | 'į' | 'ī' => 'i',
        'ј' => 'j',
        'к' | 'κ' | 'ķ' => 'k',
        'ӏ' | 'ł' | 'ļ' | 'ľ' => 'l',
        'м' => 'm',
        'п' | 'η' | 'ñ' | 'ń' | 'ň' | 'ņ' => 'n',
        'о' | 'ο' | 'σ' | 'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ő' | 'ō' => 'o',
        'р' | 'ρ' => 'p',
        'ԛ' => 'q',
        'г' | 'ř' => 'r',
        'ѕ' | 'ś' | 'š' | 'ş' | 'ș' => 's',
        'т' | 'τ' | 'ť' | 'ț' => 't',
        'υ' | 'ц' | 'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ν' | 'ѵ' => 'v',
        'ԝ' | 'ω' => 'w',
        'х' | 'χ' => 'x',
        'у' | 'γ' | 'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// Due nomi che a prima vista sembrano uguali hanno la stessa impronta.
fn shape(label: &str) -> String {
    let text: String = label.chars().map(latin).collect();
    let text = text
        .replace("rn", "m")
        .replace("vv", "w")
        .replace("cl", "d");
    text.chars()
        .map(|letter| match letter {
            '0' => 'o',
            '1' | 'i' | 'j' => 'l',
            '3' => 'e',
            '5' => 's',
            other => other,
        })
        .collect()
}

fn is_latin(letter: char) -> bool {
    letter.is_ascii_alphabetic() || matches!(letter, '\u{c0}'..='\u{24f}')
}

fn is_lookalike(letter: char) -> bool {
    !letter.is_ascii() && !is_latin(letter) && latin(letter).is_ascii()
}

/// Le parti di un nome da cui si riconosce chi lo possiede: quella scelta da lui, e se ne contiene altre sue. Senza un
/// elenco dei registri conta come tale anche `co.uk`, ma non `github.io`.
fn owner(host: &str) -> &str {
    const SECOND: [&str; 7] = ["co", "com", "net", "org", "gov", "edu", "ac"];
    let labels: Vec<&str> = host.split('.').collect();
    let count = labels.len();
    if count < 2 {
        return host;
    }
    let is_double =
        count > 2 && labels[count - 1].len() == 2 && SECOND.contains(&labels[count - 2]);
    labels[count - if is_double { 3 } else { 2 }]
}

/// Una lettera tolta, aggiunta o cambiata, o due scambiate.
fn is_near(one: &str, other: &str) -> bool {
    let (one, other): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    let same = one.iter().zip(&other).take_while(|(a, b)| a == b).count();
    let (one, other) = (&one[same..], &other[same..]);
    match one.len() as isize - other.len() as isize {
        0 => {
            one.get(1..) == other.get(1..)
                || (one.len() > 1
                    && one[0] == other[1]
                    && one[1] == other[0]
                    && one[2..] == other[2..])
        }
        1 => one[1..] == *other,
        -1 => *one == other[1..],
        _ => false,
    }
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            !(address.is_private() || address.is_loopback() || address.is_link_local())
        }
        IpAddr::V6(address) => {
            !(address.is_loopback()
                || (address.segments()[0] & 0xfe00) == 0xfc00
                || (address.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

/// Lettere di un nome famoso per cui un errore di battitura è un indizio: con meno, molti nomi onesti si somigliano.
const LEAST_NEAR: usize = 7;
/// Lettere di un nome conosciuto per cui conta la somiglianza.
const LEAST_KNOWN: usize = 4;

/// Che cosa c'è di strano nel nome `host`, scritto come in un indirizzo, sapendo che l'utente conosce `known`.
#[must_use]
pub fn suspect<'a>(
    host: &str,
    known: impl IntoIterator<Item = &'a str> + Clone,
) -> Option<Suspicion> {
    let host = host.trim_end_matches('.').to_lowercase();
    if let Ok(address) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        return is_public(address).then_some(Suspicion::Number);
    }
    let is_famous = FAMOUS.iter().any(|(name, others)| {
        is_within(&host, name) || others.iter().any(|other| is_within(&host, other))
    });
    if is_famous
        || known
            .clone()
            .into_iter()
            .any(|site| is_within(&host, crate::site(site)))
    {
        return None;
    }
    let labels: Option<Vec<String>> = host.split('.').map(decode).collect();
    let read = labels?.join(".");
    let own = owner(&read);
    let own_shape = shape(own);

    let famous = FAMOUS.iter().map(|(name, _)| *name);
    for site in famous.clone().chain(known.into_iter().map(crate::site)) {
        let label = owner(site);
        if label.len() >= LEAST_KNOWN && label != own && own_shape == shape(label) {
            return Some(Suspicion::Resembles(site.into()));
        }
    }
    let is_mixed = |label: &str| label.chars().any(is_lookalike) && label.chars().any(is_latin);
    if read.split('.').any(is_mixed) {
        return Some(Suspicion::MixedLetters(read));
    }
    for site in famous {
        let label = owner(site);
        if label.len() >= LEAST_NEAR && label != own && is_near(own, label) {
            return Some(Suspicion::Resembles(site.into()));
        }
        let words = || read.split(['.', '-']);
        if label != own
            && words().any(|word| shape(word) == shape(label))
            && words().any(|word| BAIT.contains(&word))
        {
            return Some(Suspicion::Pretends(site.into()));
        }
    }
    None
}
