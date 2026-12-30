//! Le pagine visitate negli ultimi trenta giorni, e la pagina che le mostra. Restano su questo computer, cifrate con la
//! chiave dei cookie: senza i segreti dell'utente valgono solo finché la finestra è aperta.

use std::collections::BTreeSet;
use std::io;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nova_ui::calendar;
use nova_ui::core::{Align, ButtonStyle, Length, Node, TextEdit, TextRole, WidgetId};
use nova_ui::theme::base;

use crate::address::{lasting, server, shown};
use crate::browser::{Browser, plain};
use crate::safe::{HISTORY, MAX_HISTORY, Safe};

pub const HISTORY_LIST: WidgetId = WidgetId::new("browser.cronologia.elenco");
pub const HISTORY_SEARCH: WidgetId = WidgetId::new("browser.cronologia.cerca");
pub const KEEP_HISTORY: WidgetId = WidgetId::new("browser.cronologia.conserva");
/// Una visita, il pulsante che la elimina e quello che elimina tutte quelle dello stesso sito.
pub const VISIT: WidgetId = WidgetId::new("browser.visita");
pub const FORGET_VISIT: WidgetId = WidgetId::new("browser.elimina-visita");
pub const FORGET_VISITS: WidgetId = WidgetId::new("browser.elimina-visite");
/// Quanto eliminare, uno di [`PERIODS`], e il pulsante che lo fa.
pub const PERIOD: WidgetId = WidgetId::new("browser.cronologia.periodo");
pub const FORGET_PERIOD: WidgetId = WidgetId::new("browser.cronologia.elimina");

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
/// Secondi per cui si conserva una visita: lo decide la specifica, cap. 22.4.
const KEPT: u64 = 30 * DAY;
/// Primo gennaio 2026. Un orologio che segna prima è sbagliato, e non fa scadere niente.
const NO_CLOCK: u64 = 1_767_225_600;
const MAX_VISITS: usize = 10_000;
/// Righe mostrate insieme. Le altre si trovano cercando.
const MAX_ROWS: usize = 200;
const MAX_TITLE: usize = 120;
/// Tra un cambiamento e la scrittura, per non scrivere tutto a ogni pagina.
const DELAY: Duration = Duration::from_secs(3);
/// Larghezza del contenuto, in punti.
const WIDTH: f32 = 720.0;

/// Nome e durata in secondi. L'ultimo comprende tutto.
pub(crate) const PERIODS: [(&str, u64); 4] = [
    ("L'ultima ora", HOUR),
    ("Le ultime 24 ore", DAY),
    ("Gli ultimi 7 giorni", 7 * DAY),
    ("Tutto", u64::MAX),
];
const MONTHS: [&str; 12] = [
    "gennaio",
    "febbraio",
    "marzo",
    "aprile",
    "maggio",
    "giugno",
    "luglio",
    "agosto",
    "settembre",
    "ottobre",
    "novembre",
    "dicembre",
];

/// Parti di un indirizzo che seguono chi le apre, o che lasciano entrare chi le legge.
const DROPPED: [&str; 21] = [
    "fbclid", "gclid", "gbraid", "wbraid", "dclid", "msclkid", "yclid", "twclid", "igshid",
    "mc_cid", "mc_eid", "_ga", "_gl", "code", "state", "sid", "otp", "pwd", "pass", "ticket",
    "apikey",
];
const DROPPED_STARTS: [&str; 3] = ["utm_", "auth", "sig"];
const DROPPED_WORDS: [&str; 6] = [
    "token", "password", "passwd", "secret", "session", "api_key",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Visit {
    /// Secondi dal 1970.
    when: u64,
    pub(crate) address: String,
    title: String,
}

impl Visit {
    fn host(&self) -> String {
        server(&self.address).map_or_else(String::new, |(server, _)| server.host)
    }
}

#[derive(Default)]
pub(crate) struct History {
    /// Dalla più vecchia.
    visits: Vec<Visit>,
    /// Da quando c'è qualcosa da scrivere.
    changed: Option<Instant>,
    pub(crate) wanted: TextEdit,
    pub(crate) scroll: f32,
    /// Uno di [`PERIODS`].
    pub(crate) period: usize,
    /// Quarti d'ora da aggiungere a UTC.
    pub(crate) utc_quarters: i8,
}

pub(crate) fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs()
}

/// L'indirizzo da ricordare, senza ciò che serve solo a seguire l'utente o a entrare al suo posto.
fn cleaned(address: &str) -> Option<String> {
    let address = lasting(address)?;
    let (rest, fragment) = match address.split_once('#') {
        // Alcuni siti mettono qui i codici di accesso, per non mandarli al server.
        Some((rest, fragment)) => (rest, Some(fragment).filter(|text| !text.contains('='))),
        None => (address.as_str(), None),
    };
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let is_kept = |part: &&str| {
        let name = part.split('=').next().unwrap_or_default().to_lowercase();
        !(name.is_empty()
            || DROPPED.contains(&name.as_str())
            || DROPPED_STARTS.iter().any(|start| name.starts_with(start))
            || DROPPED_WORDS.iter().any(|word| name.contains(word)))
    };
    let query: Vec<_> = query.split('&').filter(is_kept).collect();
    let mut result = place.to_owned();
    if !query.is_empty() {
        result.push('?');
        result.push_str(&query.join("&"));
    }
    if let Some(fragment) = fragment {
        result.push('#');
        result.push_str(fragment);
    }
    Some(result)
}

impl History {
    /// Legge ciò che resta dell'ultima volta. Se l'utente non la vuole, lo elimina.
    pub(crate) fn open(&mut self, safe: &Safe, is_wanted: bool, now: u64) {
        if !is_wanted {
            if let Err(error) = safe.remove(&HISTORY) {
                eprintln!("cronologia non eliminata: {error}");
            }
            return;
        }
        let data = safe.read(&HISTORY).unwrap_or_default();
        let text = String::from_utf8(data).unwrap_or_default();
        let visits = text.lines().filter_map(|line| {
            let (when, rest) = line.split_once(' ')?;
            let (address, title) = rest.split_once(' ')?;
            Some(Visit {
                when: when.parse().ok()?,
                address: lasting(address)?,
                title: plain(title),
            })
        });
        self.visits = visits.take(MAX_VISITS).collect();
        self.expire(now);
    }

    /// Toglie le visite troppo vecchie, e quelle di un futuro impossibile.
    fn expire(&mut self, now: u64) {
        if now < NO_CLOCK {
            return;
        }
        let count = self.visits.len();
        self.visits.retain(|visit| visit.when.abs_diff(now) <= KEPT);
        if self.visits.len() != count {
            self.change();
        }
    }

    fn change(&mut self) {
        self.changed.get_or_insert_with(Instant::now);
    }

    fn day(&self, when: u64) -> u64 {
        when.saturating_add_signed(i64::from(self.utc_quarters) * 15 * 60) / DAY
    }

    /// Una pagina arrivata. Dello stesso indirizzo resta una visita al giorno, l'ultima. Falso se non si può ricordare.
    pub(crate) fn add(&mut self, address: &str, title: &str, now: u64) -> bool {
        let Some(address) = cleaned(address) else {
            return false;
        };
        self.expire(now);
        let today = self.day(now);
        let is_same = |visit: &Visit| visit.address == address && self.day(visit.when) == today;
        if let Some(index) = self.visits.iter().rposition(is_same) {
            self.visits.remove(index);
        }
        if self.visits.len() >= MAX_VISITS {
            self.visits.remove(0);
        }
        self.visits.push(Visit {
            when: now,
            address,
            title: plain(title).chars().take(MAX_TITLE).collect(),
        });
        self.change();
        true
    }

    /// Il titolo può arrivare dopo la pagina, e cambiare.
    pub(crate) fn name(&mut self, address: &str, title: &str) {
        let title: String = plain(title).chars().take(MAX_TITLE).collect();
        if title.is_empty() {
            return;
        }
        let address = cleaned(address);
        let mut visits = self.visits.iter_mut().rev();
        if let Some(visit) = visits.find(|visit| Some(&visit.address) == address.as_ref())
            && visit.title != title
        {
            visit.title = title;
            self.change();
        }
    }

    /// L'ultima visita non c'è stata: la pagina non è arrivata.
    pub(crate) fn withdraw(&mut self, address: &str) {
        let address = cleaned(address);
        let last = |visit: &Visit| Some(&visit.address) == address.as_ref();
        if let Some(index) = self.visits.iter().rposition(last) {
            self.visits.remove(index);
            self.change();
        }
    }

    /// Aggiunge i nomi dei siti visitati.
    pub(crate) fn collect_hosts(&self, hosts: &mut BTreeSet<String>) {
        hosts.extend(self.visits.iter().map(Visit::host));
    }

    /// Le visite che contengono tutte le parole cercate, dalla più recente.
    pub(crate) fn found(&self) -> Vec<&Visit> {
        let wanted = self.wanted.text().to_lowercase();
        let words: Vec<_> = wanted.split_whitespace().collect();
        let is_found = |visit: &&Visit| {
            let text = format!("{} {}", visit.title, shown(&visit.address)).to_lowercase();
            words.iter().all(|word| text.contains(word))
        };
        let mut visits: Vec<_> = self.visits.iter().rev().collect();
        // Un orologio corretto all'indietro può averle messe in disordine.
        visits.sort_by_key(|visit| std::cmp::Reverse(visit.when));
        visits.into_iter().filter(is_found).take(MAX_ROWS).collect()
    }

    fn forget(&mut self, is_unwanted: impl Fn(&Visit) -> bool) {
        self.visits.retain(|visit| !is_unwanted(visit));
        self.change();
    }

    pub(crate) fn forget_visit(&mut self, visit: &Visit) {
        self.forget(|other| other == visit);
    }

    pub(crate) fn forget_site(&mut self, visit: &Visit) {
        let host = visit.host();
        self.forget(|other| other.host() == host);
    }

    /// Elimina il periodo scelto. Le visite di un'ora non ancora arrivata sono le più recenti.
    pub(crate) fn forget_period(&mut self, now: u64) {
        let (_, length) = PERIODS[self.period];
        let start = now.saturating_sub(length);
        self.forget(|visit| visit.when >= start);
    }

    pub(crate) fn clear(&mut self) {
        self.forget(|_| true);
    }

    pub(crate) fn is_due(&self) -> bool {
        self.changed.is_some_and(|start| start.elapsed() >= DELAY)
    }

    pub(crate) fn has_changed(&self) -> bool {
        self.changed.is_some()
    }

    /// Scrive ciò che è cambiato. Senza i segreti non scrive niente.
    pub(crate) fn save(&mut self, safe: Option<&mut Safe>, is_wanted: bool) -> io::Result<()> {
        if self.changed.take().is_none() {
            return Ok(());
        }
        let Some(safe) = safe else {
            return Ok(());
        };
        if !is_wanted {
            return safe.remove(&HISTORY);
        }
        let lines = self.visits.iter().map(|visit| {
            let Visit {
                when,
                address,
                title,
            } = visit;
            format!("{when} {address} {title}\n")
        });
        let lines: Vec<_> = lines.collect();
        // Se non ci stanno tutte, restano le più recenti.
        let mut room = MAX_HISTORY;
        let kept = lines.iter().rev().take_while(|line| {
            let has_room = line.len() <= room;
            room = room.saturating_sub(line.len());
            has_room
        });
        let first = lines.len() - kept.count();
        safe.write(&HISTORY, lines[first..].concat().as_bytes())
    }

    fn day_name(&self, when: u64, now: u64) -> String {
        let (day, today) = (self.day(when), self.day(now));
        match today.checked_sub(day) {
            Some(0) => "Oggi".into(),
            Some(1) => "Ieri".into(),
            _ => {
                let (year, month, day) = calendar(day * DAY);
                let month = MONTHS[usize::from(month.clamp(1, 12)) - 1];
                format!("{day} {month} {year}")
            }
        }
    }
}

pub(crate) fn show(browser: &Browser, width: f32, scale: f32) -> Node {
    let history = &browser.history;
    let is_wanted = browser.choices.keeps_history();
    let detail = match (is_wanted, browser.cookies.can_last()) {
        (false, _) => "NOVA Browser non ricorda le pagine che visiti.",
        (true, true) => {
            "Le pagine degli ultimi 30 giorni, cifrate su questo computer. Nessun altro le riceve."
        }
        (true, false) => {
            "Sparisce quando chiudi la finestra: per conservarla servono i tuoi segreti, che ora non sono aperti."
        }
    };
    let mut nodes = vec![
        Node::text("Cronologia", TextRole::Title),
        Node::paragraph(detail, TextRole::Caption),
        Node::switch(KEEP_HISTORY, "Ricorda le pagine che visito", is_wanted),
    ];
    if is_wanted {
        nodes.push(Node::field(
            HISTORY_SEARCH,
            "Cerca nella cronologia",
            "Parole del titolo o dell'indirizzo",
            &history.wanted,
        ));
        nodes.extend(show_visits(history, now()));
        nodes.extend(show_periods(history));
    }
    let column = Node::column(nodes)
        .gap(base::SPACE_2)
        .padding(base::SPACE_4)
        .width(Length::Fixed((WIDTH * scale).min(width)));
    let column = Node::column([column])
        .align(Align::Center)
        .width(Length::Fill);
    Node::scroll(HISTORY_LIST, "Cronologia", history.scroll, column)
}

fn show_visits(history: &History, now: u64) -> Vec<Node> {
    let found = history.found();
    if found.is_empty() {
        let text = if history.visits.is_empty() {
            "Nessuna pagina visitata."
        } else {
            "Nessuna pagina contiene queste parole."
        };
        return vec![Node::text(text, TextRole::Body)];
    }
    let mut nodes = Vec::new();
    let mut last = None;
    let is_partial = found.len() == MAX_ROWS;
    for (index, visit) in (0..).zip(found) {
        let day = history.day_name(visit.when, now);
        if last.as_ref() != Some(&day) {
            nodes.push(Node::text(day.clone(), TextRole::Heading));
            last = Some(day);
        }
        nodes.push(show_visit(index, visit));
    }
    if is_partial {
        nodes.push(Node::text(
            format!("Queste sono le {MAX_ROWS} più recenti. Le altre si trovano cercando."),
            TextRole::Caption,
        ));
    }
    nodes
}

fn show_visit(index: u32, visit: &Visit) -> Node {
    let address = plain(&shown(&visit.address));
    let name = if visit.title.is_empty() {
        address.clone()
    } else {
        visit.title.clone()
    };
    let one = format!("Elimina «{name}» dalla cronologia");
    let all = format!("Elimina ogni visita a {}", plain(&visit.host()));
    Node::row([
        Node::list_item(VISIT.item(index), "document", name, address).symbol(),
        Node::icon_button(FORGET_VISIT.item(index), "close", one),
        Node::icon_button(FORGET_VISITS.item(index), "trash", all),
    ])
    .gap(base::SPACE_1)
    .align(Align::Center)
    .width(Length::Fill)
}

fn show_periods(history: &History) -> Vec<Node> {
    if history.visits.is_empty() {
        return Vec::new();
    }
    let mut nodes = vec![Node::text("Elimina un periodo", TextRole::Heading)];
    for (index, (name, _)) in (0..).zip(PERIODS) {
        let is_chosen = history.period == index as usize;
        nodes.push(Node::radio(PERIOD.item(index), name, is_chosen));
    }
    nodes.push(Node::button(
        FORGET_PERIOD,
        "Elimina dalla cronologia",
        ButtonStyle::Primary,
    ));
    nodes
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
mod tests {
    use std::fs;
    use std::path::Path;

    use nova_ui::core::EditCommand;

    use super::*;
    use crate::safe::KEY;

    /// 30 dicembre 2026, a mezzogiorno UTC.
    const NOON: u64 = 1_798_632_000;

    fn safe(folder: &Path, key: u8) -> Safe {
        let mut next = 0_u8;
        Safe {
            folder: folder.into(),
            key: [key; KEY].into(),
            random: Box::new(move |data| {
                next = next.wrapping_add(1);
                data.fill(next);
                Ok(())
            }),
        }
    }

    fn addresses(history: &History) -> Vec<&str> {
        let found = history.found().into_iter();
        found.map(|visit| visit.address.as_str()).collect()
    }

    #[test]
    fn addresses_lose_what_follows_or_lets_in() {
        for (address, expected) in [
            (
                "https://a.it/b?q=gatti&utm_source=x&fbclid=1",
                "https://a.it/b?q=gatti",
            ),
            ("https://io:segreta@a.it/", "https://a.it/"),
            ("https://a.it/entra?code=9&state=2", "https://a.it/entra"),
            ("https://a.it/?access_token=9&p=2", "https://a.it/?p=2"),
            ("https://a.it/?PassWord=9", "https://a.it/"),
            ("https://a.it/#id_token=9", "https://a.it/"),
            ("https://a.it/x?p=1#capitolo", "https://a.it/x?p=1#capitolo"),
            ("https://a.it/x?", "https://a.it/x"),
        ] {
            assert_eq!(cleaned(address).as_deref(), Some(expected));
        }
        for refused in [
            "about:blank",
            "data:text/html,a",
            "blob:https://a.it/1",
            "https://a.it/ b",
        ] {
            assert_eq!(cleaned(refused), None, "{refused}");
        }
    }

    #[test]
    fn visits_last_thirty_days() {
        let mut history = History::default();
        assert!(history.add("https://vecchio.it/", "", NOON - KEPT - 1));
        assert!(history.add("https://limite.it/", "", NOON - KEPT));
        assert!(history.add("https://oggi.it/", "", NOON));
        assert_eq!(
            addresses(&history),
            ["https://oggi.it/", "https://limite.it/"]
        );
        // Un orologio che non sa l'ora non elimina niente.
        history.add("https://senza-ora.it/", "", 100);
        assert_eq!(history.found().len(), 3);
        history.expire(NOON);
        assert_eq!(history.found().len(), 2);
    }

    #[test]
    fn a_page_counts_once_a_day_in_the_place_of_the_user() {
        let mut history = History {
            utc_quarters: 4,
            ..History::default()
        };
        let midnight = NOON + 11 * HOUR;
        history.add("https://a.it/", "Prima", midnight - 2);
        history.add("https://b.it/", "", midnight - 1);
        history.add("https://a.it/", "", midnight);
        history.add("https://a.it/", "Dopo\nmezzanotte", midnight + 1);
        assert_eq!(
            addresses(&history),
            ["https://a.it/", "https://b.it/", "https://a.it/"]
        );
        assert_eq!(history.found()[0].title, "Dopo mezzanotte");
        let names = [midnight, midnight - 1, midnight - 3 * DAY];
        let names = names.map(|when| history.day_name(when, midnight));
        assert_eq!(names, ["Oggi", "Ieri", "28 dicembre 2026"]);
    }

    #[test]
    fn visits_are_found_and_erased() {
        let mut history = History::default();
        for (address, title, age) in [
            ("https://a.it/1", "Ricette di pane", 40 * DAY / 2),
            ("https://b.it/", "Pane", 2 * DAY),
            ("https://a.it/2", "Notizie", 2 * HOUR),
            ("https://sub.a.it/", "Altro", MINUTE),
        ] {
            history.add(address, title, NOON - age);
        }
        let write = |history: &mut History, text: &str| {
            history.wanted = TextEdit::with_text(text);
            history.wanted.apply(EditCommand::SelectAll);
        };
        write(&mut history, "PANE a.it");
        assert_eq!(addresses(&history), ["https://a.it/1"]);
        write(&mut history, "");
        history.period = 0;
        history.forget_period(NOON);
        assert_eq!(history.found().len(), 3);
        let visit = history.found()[0].clone();
        history.forget_site(&visit);
        assert_eq!(addresses(&history), ["https://b.it/"]);
        history.period = 3;
        history.forget_period(NOON);
        assert!(history.found().is_empty());
    }

    #[test]
    fn the_disk_holds_nothing_readable_and_nothing_unwanted() {
        let folder = std::env::temp_dir().join(format!("nova-cronologia-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("cronologia");
        let open = |key, is_wanted| {
            let mut history = History::default();
            history.open(&safe(&folder, key), is_wanted, NOON);
            history
        };
        let mut history = History::default();
        history.add("https://segreto.it/", "Titolo", NOON);
        history.save(None, true).unwrap();
        assert!(!file.exists());
        history.add("https://segreto.it/", "Titolo", NOON);
        history.save(Some(&mut safe(&folder, 1)), true).unwrap();
        let data = fs::read(&file).unwrap();
        assert!(
            !data
                .windows(4)
                .any(|part| part == b"segr" || part == b"Tito")
        );
        assert_eq!(open(1, true).found(), history.found());
        assert!(open(2, true).found().is_empty());

        // Troppe per il file: restano le più recenti.
        let long = "x".repeat(1900);
        for number in 0..2000 {
            history.add(&format!("https://a.it/{number}/{long}"), "", NOON + number);
        }
        history.save(Some(&mut safe(&folder, 1)), true).unwrap();
        let again = open(1, true);
        assert_eq!(again.found()[0], history.found()[0]);
        assert!(again.visits.len() > 500 && again.visits.len() < 2000);

        assert!(open(1, false).found().is_empty() && !file.exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
