//! Pagine delle Impostazioni e ricerca tra i nomi delle impostazioni. Le usano le Impostazioni e il launcher.

#![forbid(unsafe_code)]

use nova_ui::fold;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Look,
    Desktop,
    Screens,
    Gestures,
    Keyboard,
    Sounds,
    Applications,
    Intelligence,
    Network,
    Wifi,
    Vpn,
    Account,
    Time,
    Backups,
    Updates,
    Cards,
    About,
}

impl Page {
    pub const ALL: [Self; 17] = [
        Self::Look,
        Self::Desktop,
        Self::Screens,
        Self::Gestures,
        Self::Keyboard,
        Self::Sounds,
        Self::Applications,
        Self::Intelligence,
        Self::Network,
        Self::Wifi,
        Self::Vpn,
        Self::Account,
        Self::Time,
        Self::Backups,
        Self::Updates,
        Self::Cards,
        Self::About,
    ];

    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Look => "Aspetto",
            Self::Desktop => "Scrivania",
            Self::Screens => "Schermi ed energia",
            Self::Gestures => "Interazione e gesti",
            Self::Keyboard => "Tastiera",
            Self::Sounds => "Suoni",
            Self::Applications => "Applicazioni e permessi",
            Self::Intelligence => "Intelligenza artificiale",
            Self::Network => "Rete",
            Self::Wifi => "Wi-Fi",
            Self::Vpn => "VPN",
            Self::Account => "Account",
            Self::Time => "Data e ora",
            Self::Backups => "Copie di sicurezza",
            Self::Updates => "Aggiornamenti",
            Self::Cards => "Schede collegate",
            Self::About => "Informazioni",
        }
    }

    #[must_use]
    pub fn icon(self) -> &'static str {
        match self {
            Self::Look => "palette",
            Self::Desktop => "home",
            Self::Screens => "display",
            Self::Gestures => "pointer",
            Self::Keyboard => "keyboard",
            Self::Sounds => "volume",
            Self::Applications => "shield",
            Self::Intelligence => "intelligence",
            Self::Network => "network",
            Self::Wifi => "wifi",
            Self::Vpn => "vpn",
            Self::Account => "user",
            Self::Time => "clock",
            Self::Backups => "drive",
            Self::Updates => "refresh",
            Self::Cards => "card",
            Self::About => "info",
        }
    }

    /// Nome con cui un programma indica la pagina a un altro.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Look => "aspetto",
            Self::Desktop => "scrivania",
            Self::Screens => "schermi",
            Self::Gestures => "gesti",
            Self::Keyboard => "tastiera",
            Self::Sounds => "suoni",
            Self::Applications => "applicazioni",
            Self::Intelligence => "intelligenza",
            Self::Network => "rete",
            Self::Wifi => "wifi",
            Self::Vpn => "vpn",
            Self::Account => "account",
            Self::Time => "ora",
            Self::Backups => "copie",
            Self::Updates => "aggiornamenti",
            Self::Cards => "schede",
            Self::About => "informazioni",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.name() == name)
    }
}

/// Nome, altre parole con cui la si può cercare, e pagina.
const SETTINGS: [(&str, &str, Page); 53] = [
    (
        "Modalità chiara o scura",
        "aspetto notte giorno automatica",
        Page::Look,
    ),
    (
        "Orari di chiaro e scuro",
        "aspetto automatico ora",
        Page::Look,
    ),
    ("Tema scuro", "cosmic deep blue", Page::Look),
    ("Colore", "accento tinta", Page::Look),
    ("Contrasto", "accessibilità leggere vista", Page::Look),
    (
        "Lettore dello schermo",
        "accessibilità voce ascoltare vista",
        Page::Look,
    ),
    (
        "Dimensione del testo",
        "accessibilità caratteri grande vista",
        Page::Look,
    ),
    (
        "Dimensione di tutto",
        "accessibilità ingrandimento schermo zoom grande vista",
        Page::Screens,
    ),
    (
        "Profilo di sistema",
        "energia efficienza prestazioni consumo batteria velocità giochi gaming creatività sviluppo",
        Page::Screens,
    ),
    ("Animazioni", "accessibilità movimento", Page::Look),
    ("Trasparenza", "vetro sfocatura velocità", Page::Look),
    ("Posizione del dock", "scrivania lato basso", Page::Desktop),
    (
        "Dimensione del dock",
        "scrivania grande piccolo icone",
        Page::Desktop,
    ),
    (
        "Pulsanti delle finestre",
        "chiudi riduci ingrandisci titolo sinistra destra",
        Page::Desktop,
    ),
    (
        "Blocco dello schermo",
        "sicurezza password automatico minuti",
        Page::Desktop,
    ),
    (
        "Spegnimento dello schermo",
        "energia automatico minuti monitor",
        Page::Screens,
    ),
    (
        "Risoluzione e frequenza dello schermo",
        "monitor hertz pixel",
        Page::Screens,
    ),
    (
        "Profilo di mouse e gesti",
        "interazione macos touch standard minimal salvati esporta importa",
        Page::Gestures,
    ),
    (
        "Scorrimento e doppio clic",
        "mouse rotellina naturale tempo",
        Page::Gestures,
    ),
    (
        "Tempi e movimenti",
        "accessibilità pressione durata tremore movimento",
        Page::Gestures,
    ),
    (
        "Scorciatoie da tastiera",
        "tasti combinazione sistema",
        Page::Keyboard,
    ),
    (
        "Gesti sullo schermo tattile",
        "accessibilità dita swipe tocco semplici",
        Page::Gestures,
    ),
    (
        "Gesti in una sola applicazione",
        "dita regole programma",
        Page::Gestures,
    ),
    (
        "Volume del computer",
        "audio silenzio muto altoparlanti cuffie",
        Page::Sounds,
    ),
    (
        "Altoparlanti, cuffie e microfono",
        "audio dispositivo usb casse uscita ingresso",
        Page::Sounds,
    ),
    (
        "Volume dei suoni di sistema",
        "audio silenzio muto",
        Page::Sounds,
    ),
    ("Profilo dei suoni", "audio silenzioso avvisi", Page::Sounds),
    (
        "Suoni degli eventi",
        "audio notifiche avvio batteria cestino aggiornamenti",
        Page::Sounds,
    ),
    (
        "Permessi delle applicazioni",
        "microfono rete documenti schermo appunti",
        Page::Applications,
    ),
    ("Applicazioni installate", "programmi", Page::Applications),
    (
        "Installazione e rimozione delle applicazioni",
        "programmi pacchetto file nova aggiungere togliere disinstallare",
        Page::Applications,
    ),
    (
        "Intelligenza artificiale locale",
        "ai assistente accendi spegni privacy domanda",
        Page::Intelligence,
    ),
    (
        "Modello dell'intelligenza artificiale",
        "ai linguistico scegli installa rimuovi",
        Page::Intelligence,
    ),
    (
        "Permessi dell'intelligenza artificiale",
        "ai privacy leggere documenti contesto memoria ricordi dimentica",
        Page::Intelligence,
    ),
    (
        "Indirizzi e stato della rete",
        "internet cavo router dns ip",
        Page::Network,
    ),
    (
        "Rete pubblica o privata",
        "sicurezza firewall fiducia",
        Page::Network,
    ),
    (
        "Bloccare la rete a un'applicazione",
        "sicurezza firewall internet",
        Page::Network,
    ),
    (
        "Versione del sistema",
        "aggiornamento aggiornamenti novità numero",
        Page::Updates,
    ),
    (
        "Installa una nuova versione",
        "aggiornamento aggiorna sistema file chiavetta",
        Page::Updates,
    ),
    (
        "Schede collegate",
        "thunderbolt pci express autorizza revoca periferica scheda disco sicurezza",
        Page::Cards,
    ),
    (
        "Wi-Fi",
        "wifi wireless rete senza fili collega scollega password segnale",
        Page::Wifi,
    ),
    (
        "Reti Wi-Fi conservate",
        "wifi password dimentica elimina automatico",
        Page::Wifi,
    ),
    (
        "Collega a una rete Wi-Fi nascosta",
        "wifi nome ssid altra rete",
        Page::Wifi,
    ),
    (
        "VPN",
        "wireguard rete privata cifrata collega scollega",
        Page::Vpn,
    ),
    (
        "Aggiungi una VPN",
        "wireguard configurazione file conf chiave",
        Page::Vpn,
    ),
    (
        "Cambia password",
        "account utente sicurezza accesso blocco",
        Page::Account,
    ),
    (
        "Installa senza password",
        "rustystore applicazioni amministratore chiedi scaricare account",
        Page::Account,
    ),
    (
        "Regola data e ora",
        "orologio computer giorno minuti sbagliata",
        Page::Time,
    ),
    (
        "Fuso orario",
        "ora orologio legale estiva città luogo data",
        Page::Time,
    ),
    (
        "Copie di sicurezza dei documenti",
        "backup salvataggio disco esterno chiave recupero automatica",
        Page::Backups,
    ),
    (
        "Ripristina i documenti da una copia",
        "backup recuperare file eliminati persi",
        Page::Backups,
    ),
    ("Versione di NOVA OS", "sistema", Page::About),
    ("Processore", "computer", Page::About),
];

/// Impostazioni con parole che cominciano come tutte quelle scritte, prima quelle che le hanno nel nome.
#[must_use]
pub fn find(text: &str) -> Vec<(&'static str, Page)> {
    let text = fold(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let has_all = |text: &str| has_words(text, &words);
    let mut found: Vec<_> = SETTINGS
        .iter()
        .filter_map(|(name, others, page)| {
            let title = fold(name);
            let is_named = has_all(&title);
            let is_found = is_named || has_all(&format!("{title} {}", fold(others)));
            is_found.then_some((!is_named, *name, *page))
        })
        .collect();
    found.sort_by_key(|(is_other, ..)| *is_other);
    found
        .into_iter()
        .map(|(_, name, page)| (name, page))
        .collect()
}

/// Parole troppo comuni in una domanda per dire di che cosa parla.
const COMMON: [&str; 25] = [
    "alla", "anche", "avere", "chi", "come", "computer", "cosa", "dalla", "della", "delle", "devo",
    "dove", "essere", "faccio", "fare", "nella", "nova", "perche", "posso", "puoi", "quale",
    "quando", "quanto", "questo", "sono",
];

/// Impostazioni di cui parla una domanda, la più vicina per prima, al massimo due. Nel nome ce n'è almeno una parola:
/// altrimenti non sarebbe che un'ipotesi. Le parole valgono anche con un'altra fine, come «collego» per «collega».
#[must_use]
pub fn about(question: &str) -> Vec<(&'static str, Page)> {
    let question = fold(question);
    let words = question.split(|letter: char| !letter.is_alphanumeric());
    let stems: Vec<(&str, &str)> = words
        .filter(|word| word.len() >= 3 && !COMMON.contains(word))
        .filter_map(|word| match word.len() {
            ..=4 => Some((word, word)),
            // Una fine diversa, ma non la metà della parola.
            length => Some((word.get(..length - 1 - usize::from(length > 6))?, word)),
        })
        .collect();
    // La stessa parola vale più di una con un'altra fine: «VPN» dice di che cosa si parla, «collego» no.
    let count = |text: &str| -> usize {
        let parts = text.split(|letter: char| !letter.is_alphanumeric());
        let points = stems.iter().map(|(stem, word)| {
            let is_same = parts.clone().any(|part| part == *word);
            usize::from(has_words(text, &[stem])) + usize::from(is_same)
        });
        points.sum()
    };
    let mut found: Vec<_> = SETTINGS
        .iter()
        .filter_map(|(name, others, page)| {
            let named = count(&fold(name));
            (named > 0).then(|| (2 * named + count(&fold(others)), *name, *page))
        })
        .collect();
    found.sort_by_key(|(score, ..)| std::cmp::Reverse(*score));
    let best = found.first().map_or(0, |(score, ..)| *score);
    let near = found.into_iter().take_while(|(score, ..)| *score == best);
    near.take(2).map(|(_, name, page)| (name, page)).collect()
}

/// Vero se ogni parola cercata inizia una parola del testo: due lettere in mezzo a una parola non dicono nulla. Testo e
/// parole sono già senza accenti e maiuscole, vedere [`fold`].
#[must_use]
pub fn has_words(text: &str, words: &[&str]) -> bool {
    let parts = text.split(|letter: char| !letter.is_alphanumeric());
    let starts = |word: &&str| parts.clone().any(|part| part.starts_with(*word));
    words.iter().all(starts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_found_by_its_name() {
        for page in Page::ALL {
            assert_eq!(Page::from_name(page.name()), Some(page));
            assert!(page.name().bytes().all(|byte| byte.is_ascii_lowercase()));
        }
        assert_eq!(Page::from_name("altro"), None);
    }

    #[test]
    fn a_question_leads_to_a_setting() {
        for (question, expected) in [
            ("Come cambio la password?", Page::Account),
            ("Come si alza il volume del computer", Page::Sounds),
            ("Come collego una VPN?", Page::Vpn),
            ("Il testo è troppo piccolo", Page::Look),
        ] {
            let found = about(question);
            let first = found.first().map(|(_, page)| *page);
            assert_eq!(first, Some(expected), "{question}: {found:?}");
        }
        for question in ["", "Chi sei?", "Chi ha scritto I promessi sposi?"] {
            assert_eq!(about(question), [], "{question}");
        }
    }

    #[test]
    fn settings_named_like_the_text_come_first() {
        let found = find("Fuso");
        assert_eq!(found, [("Fuso orario", Page::Time)]);
        assert_eq!(
            find("volume").first().map(|(_, page)| *page),
            Some(Page::Sounds)
        );
        // Dentro a «indirizzi» ci sono, ma non all'inizio.
        for text in ["  ", "zz"] {
            assert_eq!(find(text), []);
        }
    }
}
