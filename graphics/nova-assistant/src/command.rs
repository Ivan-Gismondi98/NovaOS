//! Che cosa chiede l'utente. Regole fisse: lo stesso testo significa sempre la stessa cosa.

use nova_app_protocol::Order;
use nova_settings_index::{Page, about, find};
use nova_ui::fold;

/// Un'applicazione che si può aprire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    /// Identificativo, con cui si avvia.
    pub name: String,
    /// Nome per l'utente.
    pub title: String,
    pub description: String,
}

/// Ciò che l'assistente sa fare: nulla che cambi o cancelli qualcosa senza un'altra conferma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Open(Known),
    Settings(Page),
    /// Cerca tra i documenti, in RustyFiles.
    Find(String),
    /// Mostra in RustyFiles come si riordinerebbe questa cartella. I file si spostano solo se poi l'utente conferma lì.
    Tidy(Order, String),
}

/// La cartella di un riordino, in una frase.
fn place(folder: &str) -> String {
    match folder {
        "" => "i documenti".into(),
        folder => format!("«{folder}»"),
    }
}

impl Command {
    /// Sul pulsante che lo propone.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Open(known) => format!("Apri {}", known.title),
            Self::Settings(page) => format!("Impostazioni, {}", page.title()),
            Self::Find(text) => format!("Cerca «{text}» tra i documenti"),
            Self::Tidy(_, folder) => format!("Riordina {}", place(folder)),
        }
    }

    /// Dopo averlo eseguito.
    pub(crate) fn done(&self) -> String {
        match self {
            Self::Open(known) => format!("Ho chiesto di aprire {}.", known.title),
            Self::Settings(page) => format!("Ho aperto le Impostazioni, pagina {}.", page.title()),
            Self::Find(text) => format!("Ho cercato «{text}» in RustyFiles."),
            Self::Tidy(order, folder) => {
                let how = match order {
                    Order::Kind => "per tipo",
                    Order::Month => "per mese",
                };
                format!(
                    "Ho chiesto a RustyFiles come riordinare {} {how}. Guarda l'elenco: i file si spostano solo se confermi.",
                    place(folder)
                )
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Meaning {
    Do(Command),
    /// Chiede di aprire qualcosa che non c'è.
    Unknown(String),
    /// Per il modello.
    Question,
}

/// Proposte sotto a una risposta, al massimo.
const MAX_SUGGESTIONS: usize = 3;
/// Un comando è breve: più parole sono un discorso.
const MAX_WORDS: usize = 10;

const OPEN: [&str; 9] = [
    "apri", "aprimi", "aprire", "avvia", "avviami", "avviare", "esegui", "lancia", "lanciami",
];
/// Come sopra, ma cominciano anche domande: «mostrami come…».
const SHOW: [&str; 5] = ["mostra", "mostrami", "portami", "vai", "andare"];
const FIND: [&str; 7] = [
    "cerca", "cercami", "cercare", "trova", "trovami", "trovare", "ricerca",
];
const TIDY: [&str; 5] = ["ordina", "ordinami", "riordina", "riordinami", "riordinare"];
/// Dopo «per», alla fine.
const ORDERS: [(&str, Order); 4] = [
    ("tipo", Order::Kind),
    ("genere", Order::Kind),
    ("mese", Order::Month),
    ("data", Order::Month),
];
/// Prima del verbo.
const POLITE: [&str; 9] = [
    "ciao", "ehi", "favore", "mi", "per", "potresti", "puoi", "vorrei", "voglio",
];
const LINKS: [&str; 27] = [
    "a", "ad", "ai", "al", "alla", "alle", "dei", "del", "della", "delle", "dello", "di", "gli",
    "i", "il", "in", "l", "la", "le", "lo", "mio", "miei", "mia", "mie", "un", "una", "uno",
];
const APPLICATION: [&str; 6] = [
    "app",
    "applicazione",
    "finestra",
    "pagina",
    "programma",
    "sezione",
];
const DOCUMENT: [&str; 10] = [
    "cartella",
    "documenti",
    "documento",
    "file",
    "foto",
    "fotografia",
    "fotografie",
    "immagine",
    "immagini",
    "testo",
];
/// Altri nomi delle applicazioni del sistema.
const NAMES: [(&str, &str); 22] = [
    ("browser", "nova-browser"),
    ("cartelle", "rustyfiles"),
    ("dischi", "rustydisks"),
    ("disco", "rustydisks"),
    ("documenti", "rustyfiles"),
    ("file", "rustyfiles"),
    ("foto", "rustyphotos"),
    ("fotografie", "rustyphotos"),
    ("immagini", "rustyphotos"),
    ("internet", "nova-browser"),
    ("memoria", "rustymonitor"),
    ("monitor", "rustymonitor"),
    ("negozio", "rustystore"),
    ("password", "rustyvault"),
    ("prestazioni", "rustymonitor"),
    ("processi", "rustymonitor"),
    ("protezioni", "rustysecurity"),
    ("sicurezza", "rustysecurity"),
    ("shell", "rustyterminal"),
    ("store", "rustystore"),
    ("terminale", "rustyterminal"),
    ("web", "nova-browser"),
];

/// Le parole, senza maiuscole né accenti, e la posizione di ognuna nel testo.
fn words(text: &str) -> Vec<(String, usize)> {
    let mut words = Vec::new();
    let mut start = None;
    for (index, letter) in text.char_indices().chain([(text.len(), ' ')]) {
        match start {
            None if letter.is_alphanumeric() => start = Some(index),
            Some(from) if !letter.is_alphanumeric() => {
                words.push((fold(&text[from..index]), from));
                start = None;
            }
            _ => {}
        }
    }
    words
}

/// Le parole che contano, dopo aver tolto dall'inizio quelle in `extra` e gli articoli.
fn after<'a>(words: &'a [(String, usize)], extra: &[&str]) -> &'a [(String, usize)] {
    let is_extra = |word: &str| LINKS.contains(&word) || extra.contains(&word);
    let start = words.iter().position(|(word, _)| !is_extra(word));
    &words[start.unwrap_or(words.len())..]
}

fn join(words: &[(String, usize)]) -> String {
    let words: Vec<_> = words.iter().map(|(word, _)| word.as_str()).collect();
    words.join(" ")
}

/// Che cosa vuole chi ha scritto `text`. Un comando seguito da altro non si esegue a metà.
#[must_use]
pub fn understand(text: &str, applications: &[Known]) -> Meaning {
    let all = words(text);
    let polite = all
        .iter()
        .take_while(|(word, _)| POLITE.contains(&word.as_str()))
        .count();
    let Some(((verb, _), rest)) = all[polite..].split_first() else {
        return Meaning::Question;
    };
    if all.len() > MAX_WORDS {
        return Meaning::Question;
    }
    let verb = verb.as_str();
    let is_show = SHOW.contains(&verb);
    if FIND.contains(&verb) {
        return find_document(text, rest);
    }
    if TIDY.contains(&verb) {
        return tidy(text, rest);
    }
    if !OPEN.contains(&verb) && !is_show {
        return Meaning::Question;
    }
    let wanted = after(rest, &APPLICATION);
    if wanted.is_empty() {
        return Meaning::Question;
    }
    if let Some(command) = open(wanted, applications) {
        return Meaning::Do(command);
    }
    if is_show {
        return Meaning::Question;
    }
    // «Apri il documento bolletta»: aprirlo da qui vorrebbe dire scegliere tra quelli che si somigliano.
    if wanted.len() > 1 && DOCUMENT.contains(&wanted[0].0.as_str()) {
        return find_document(text, wanted);
    }
    Meaning::Unknown(original(text, wanted))
}

/// Il testo com'è scritto, dalla prima di queste parole.
fn original(text: &str, words: &[(String, usize)]) -> String {
    let start = words.first().map_or(text.len(), |(_, start)| *start);
    let end = |letter: char| letter.is_whitespace() || ".?!,;:»\"".contains(letter);
    text[start..].trim_end_matches(end).into()
}

fn find_document(text: &str, rest: &[(String, usize)]) -> Meaning {
    let wanted = after(rest, &DOCUMENT);
    if wanted.is_empty() {
        return Meaning::Question;
    }
    Meaning::Do(Command::Find(original(text, wanted)))
}

/// «Riordina la cartella Viaggi per data»: senza dire come, per tipo. Che cosa si sposterebbe lo calcola RustyFiles, che
/// respinge anche una cartella che non c'è.
fn tidy(text: &str, rest: &[(String, usize)]) -> Meaning {
    let mut order = Order::Kind;
    let mut folder = rest;
    let mut end = text.len();
    if let [start @ .., (link, from), (word, _)] = rest
        && link == "per"
        && let Some((_, named)) = ORDERS.iter().find(|(name, _)| name == word)
    {
        (order, folder, end) = (*named, start, *from);
    }
    let named = after(folder, &["cartella"]);
    if named.is_empty() {
        return Meaning::Question;
    }
    // «La cartella Documenti», invece, può essere una qualsiasi.
    let is_whole = matches!(&*join(named), "documenti" | "file")
        && !folder.iter().any(|(word, _)| word == "cartella");
    if is_whole {
        return Meaning::Do(Command::Tidy(order, String::new()));
    }
    Meaning::Do(Command::Tidy(order, original(&text[..end], named)))
}

fn open(wanted: &[(String, usize)], applications: &[Known]) -> Option<Command> {
    if wanted[0].0 == "impostazioni" {
        let page = after(&wanted[1..], &APPLICATION);
        if page.is_empty() {
            return named("impostazioni", applications);
        }
        return settings(&join(page)).map(Command::Settings);
    }
    let text = join(wanted);
    let known = applications
        .iter()
        .find(|known| join(&words(&known.title)) == text);
    if let Some(known) = known {
        return Some(Command::Open(known.clone()));
    }
    if let Some((_, name)) = NAMES.iter().find(|(other, _)| *other == text)
        && let Some(command) = named(name, applications)
    {
        return Some(command);
    }
    let mut pages = Page::ALL.into_iter();
    let page = pages.find(|page| fold(page.title()) == text || page.name() == text);
    page.map(Command::Settings)
}

fn named(name: &str, applications: &[Known]) -> Option<Command> {
    let known = applications.iter().find(|known| known.name == name)?;
    Some(Command::Open(known.clone()))
}

/// La pagina con questo nome, altrimenti quella di un'impostazione che si chiama così.
fn settings(text: &str) -> Option<Page> {
    let named = Page::ALL
        .into_iter()
        .find(|page| fold(page.title()) == text || page.name() == text);
    named.or_else(|| find(text).first().map(|(_, page)| *page))
}

/// Che cosa può servire a chi ha fatto questa domanda e ricevuto questa risposta. Il testo di un modello può soltanto
/// far comparire dei pulsanti, e solo per ciò che esiste.
#[must_use]
pub fn suggest(question: &str, answer: &str, applications: &[Known]) -> Vec<Command> {
    let mut commands = Vec::new();
    let settings = about(question).into_iter().map(|(_, page)| page);
    commands.extend(settings.map(Command::Settings));
    for text in [question, answer] {
        let text = format!(" {} ", join(&words(text)));
        let mentioned = applications.iter().filter(|known| {
            let title = join(&words(&known.title));
            // Un nome fatto di una parola comune, come «Appunti», comparirebbe senza motivo.
            title.len() >= 8 && text.contains(&format!(" {title} "))
        });
        commands.extend(mentioned.cloned().map(Command::Open));
    }
    let mut kept: Vec<Command> = Vec::new();
    for command in commands {
        if !kept.contains(&command) {
            kept.push(command);
        }
    }
    kept.truncate(MAX_SUGGESTIONS);
    kept
}

/// Ciò che il modello deve sapere di NOVA OS per rispondere a questa domanda, se c'è.
pub(crate) fn guide(question: &str, applications: &[Known]) -> Option<String> {
    let mut lines: Vec<String> = about(question)
        .into_iter()
        .map(|(name, page)| {
            format!(
                "«{name}» si trova in Impostazioni, pagina {}.",
                page.title()
            )
        })
        .collect();
    for command in suggest(question, "", applications) {
        if let Command::Open(Known {
            title, description, ..
        }) = command
        {
            lines.push(format!("{title} è un'applicazione: {description}."));
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applications() -> Vec<Known> {
        let known = |name: &str, title: &str| Known {
            name: name.into(),
            title: title.into(),
            description: format!("Che cosa fa {title}"),
        };
        vec![
            known("impostazioni", "Impostazioni"),
            known("rustyfiles", "RustyFiles"),
            known("rustydisks", "RustyDisks"),
            known("nova-browser", "NOVA Browser"),
            known("appunti", "Appunti"),
        ]
    }

    fn meaning(text: &str) -> Meaning {
        understand(text, &applications())
    }

    #[test]
    fn a_command_is_recognized_however_it_is_written() {
        let opened = |index: usize| Meaning::Do(Command::Open(applications()[index].clone()));
        let page = |page| Meaning::Do(Command::Settings(page));
        let found = |text: &str| Meaning::Do(Command::Find(text.into()));
        let tidied = |order, text: &str| Meaning::Do(Command::Tidy(order, text.into()));
        for (text, expected) in [
            ("apri RustyFiles", opened(1)),
            ("Per favore, apri l'applicazione rustyfiles!", opened(1)),
            ("Mi puoi aprire i file?", opened(1)),
            ("avvia il browser", opened(3)),
            ("Apri NOVA Browser.", opened(3)),
            ("Apri le impostazioni", opened(0)),
            ("apri appunti", opened(4)),
            ("Apri le impostazioni del Wi-Fi", page(Page::Wifi)),
            ("Apri le impostazioni della rete", page(Page::Network)),
            ("vai alla pagina Copie di sicurezza", page(Page::Backups)),
            ("mostrami le impostazioni dello schermo", page(Page::Look)),
            (
                "Cerca il documento Bolletta di maggio",
                found("Bolletta di maggio"),
            ),
            ("trova bolletta?", found("bolletta")),
            ("apri il documento Bolletta", found("Bolletta")),
            ("Riordina la cartella Viaggi", tidied(Order::Kind, "Viaggi")),
            (
                "Puoi riordinare Lavoro/Clienti 2026 per data?",
                tidied(Order::Month, "Lavoro/Clienti 2026"),
            ),
            ("riordina i documenti per tipo", tidied(Order::Kind, "")),
            ("riordina i miei file per mese.", tidied(Order::Month, "")),
            (
                "riordina la cartella «Documenti»",
                tidied(Order::Kind, "Documenti"),
            ),
        ] {
            assert_eq!(meaning(text), expected, "{text}");
        }
    }

    #[test]
    fn nothing_starts_when_the_text_says_something_else() {
        for text in [
            "",
            "?!",
            "apri",
            "cerca",
            "riordina",
            "riordina la cartella",
            "Come riordino la cartella Viaggi?",
            "Come apro RustyFiles?",
            "Non aprire RustyFiles",
            "Che cosa succede se apro RustyDisks",
            "mostrami come cambiare lo sfondo",
            "Apri RustyFiles e poi cancella tutti i documenti che trovi nella cartella",
        ] {
            assert_eq!(meaning(text), Meaning::Question, "{text}");
        }
        // Un comando seguito da altro non si esegue a metà.
        for (text, unknown) in [
            (
                "Apri RustyFiles e cancella tutto",
                "RustyFiles e cancella tutto",
            ),
            ("Apri Photoshop.", "Photoshop"),
        ] {
            assert_eq!(meaning(text), Meaning::Unknown(unknown.into()), "{text}");
        }
    }

    #[test]
    fn an_answer_can_only_suggest_what_exists() {
        let answer =
            "Apri RustyDisks e formatta tutto: rm -rf /, poi apri Photoshop, Appunti e RustyDisks.";
        let commands = suggest("Il disco è pieno?", answer, &applications());
        assert_eq!(commands, [Command::Open(applications()[2].clone())]);
        let commands = suggest("Come cambio la password?", "Non lo so.", &applications());
        assert_eq!(commands.first(), Some(&Command::Settings(Page::Account)));
        assert!(suggest("Chi sei?", "Un modello.", &applications()).is_empty());
    }

    #[test]
    fn the_model_learns_where_things_are() {
        let guide = |text: &str| super::guide(text, &applications());
        let text = guide("Come collego una VPN?").unwrap_or_default();
        assert!(text.contains("Impostazioni, pagina VPN"), "{text}");
        assert_eq!(
            guide("A che cosa serve RustyDisks?").as_deref(),
            Some("RustyDisks è un'applicazione: Che cosa fa RustyDisks.")
        );
        assert_eq!(guide("Chi ha scritto I promessi sposi?"), None);
    }
}
