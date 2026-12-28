//! Ricerca tra i nomi delle impostazioni.

use nova_ui::fold;

use crate::Page;

/// Nome, altre parole con cui la si può cercare, e pagina.
const SETTINGS: [(&str, &str, Page); 43] = [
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
    ("Animazioni", "accessibilità movimento", Page::Look),
    ("Trasparenza", "vetro sfocatura velocità", Page::Look),
    ("Posizione del dock", "scrivania lato basso", Page::Desktop),
    (
        "Dimensione del dock",
        "scrivania grande piccolo icone",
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

/// Impostazioni che contengono tutte le parole, prima quelle che le hanno nel nome.
pub(crate) fn find(text: &str) -> Vec<(&'static str, Page)> {
    let text = fold(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let has_all = |text: &str| words.iter().all(|word| text.contains(word));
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
