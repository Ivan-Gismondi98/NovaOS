//! Ciò che l'utente ha scelto per il browser, conservato nella sua cartella tra una volta e l'altra. Dei siti contiene solo
//! i preferiti, i nomi di quelli che hanno chiesto di mostrare notifiche le eccezioni di Web Shield
//! e quelli a cui ha vietato qualcosa.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use nova_engine_client::{MAX_HOST, MAX_SITES};

use crate::address::lasting;
use crate::browser::plain;
use crate::permits::Permits;
use crate::shield::Shield;

/// Byte del file. Uno più lungo non lo ha scritto il browser.
const MAX_FILE: u64 = 512 << 10;
pub(crate) const MAX_FAVORITES: usize = 100;
/// Lettere del titolo di un preferito.
const MAX_TITLE: usize = 120;

/// Un motore di ricerca: nome nel file, nome per l'utente e inizio dell'indirizzo a cui si aggiungono le parole.
pub(crate) struct Search {
    key: &'static str,
    pub(crate) name: &'static str,
    pub(crate) detail: &'static str,
    pub(crate) address: &'static str,
}

/// Il primo è quello iniziale.
pub(crate) const SEARCHES: [Search; 7] = [
    Search {
        key: "duckduckgo",
        name: "DuckDuckGo",
        detail: "nella versione senza JavaScript",
        address: "https://duckduckgo.com/html/?q=",
    },
    Search {
        key: "google",
        name: "Google",
        detail: "può chiedere di confermare che sei una persona",
        address: "https://www.google.com/search?q=",
    },
    Search {
        key: "bing",
        name: "Bing",
        detail: "di Microsoft",
        address: "https://www.bing.com/search?q=",
    },
    Search {
        key: "brave",
        name: "Brave Search",
        detail: "con un indice proprio",
        address: "https://search.brave.com/search?q=",
    },
    Search {
        key: "startpage",
        name: "Startpage",
        detail: "i risultati di Google, senza dirgli chi cerca",
        address: "https://www.startpage.com/sp/search?query=",
    },
    Search {
        key: "ecosia",
        name: "Ecosia",
        detail: "destina i ricavi agli alberi",
        address: "https://www.ecosia.org/search?q=",
    },
    Search {
        key: "qwant",
        name: "Qwant",
        detail: "europeo",
        address: "https://www.qwant.com/?q=",
    },
];

/// Ingrandimenti a scelta, in percentuale.
pub(crate) const ZOOMS: [u16; 13] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];
const NO_ZOOM: usize = 5;

/// Quello successivo, più grande o più piccolo. Il primo e l'ultimo restano.
pub(crate) fn next_zoom(zoom: u16, is_larger: bool) -> u16 {
    let next = if is_larger {
        ZOOMS.into_iter().find(|other| *other > zoom)
    } else {
        ZOOMS.into_iter().rev().find(|other| *other < zoom)
    };
    next.unwrap_or(zoom)
}

/// Una pagina che l'utente vuole ritrovare.
pub(crate) struct Favorite {
    pub(crate) address: String,
    /// Su una riga; vuoto se la pagina non ne ha.
    pub(crate) title: String,
}

pub(crate) struct Choices {
    /// Assente nelle prove, che non conservano niente.
    file: Option<PathBuf>,
    /// Posto in [`SEARCHES`].
    search: usize,
    /// Di ogni pagina, se la scheda non ne ha uno suo. Uno di [`ZOOMS`].
    zoom: u16,
    /// I cookie restano dopo la chiusura.
    keeps_cookies: bool,
    /// Un motore per ogni sito.
    isolates: bool,
    /// Le pagine visitate si ricordano.
    keeps_history: bool,
    /// Siti che hanno chiesto di mostrare notifiche, e se possono.
    notifications: BTreeMap<String, bool>,
    /// Dal primo aggiunto.
    favorites: Vec<Favorite>,
    pub(crate) shield: Shield,
    pub(crate) permits: Permits,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            file: None,
            search: 0,
            zoom: ZOOMS[NO_ZOOM],
            keeps_cookies: true,
            isolates: true,
            keeps_history: true,
            notifications: BTreeMap::new(),
            favorites: Vec::new(),
            shield: Shield::default(),
            permits: Permits::default(),
        }
    }
}

impl Choices {
    /// Ciò che non si capisce si ignora: conta di più che il browser si apra.
    pub(crate) fn load(file: PathBuf) -> Self {
        let mut choices = Self::default();
        let is_short = fs::metadata(&file).is_ok_and(|data| data.len() <= MAX_FILE);
        let text = is_short.then(|| fs::read_to_string(&file).ok()).flatten();
        for line in text.iter().flat_map(|text| text.lines()) {
            let Some((name, value)) = line.split_once(" = ") else {
                continue;
            };
            match name {
                "ricerca" => {
                    let place = SEARCHES.iter().position(|search| search.key == value);
                    choices.search = place.unwrap_or_default();
                }
                "ingrandimento" => {
                    let zoom = value.parse().ok().filter(|zoom| ZOOMS.contains(zoom));
                    choices.zoom = zoom.unwrap_or(choices.zoom);
                }
                "cookie" => choices.keeps_cookies = value != "no",
                "motori-separati" => choices.isolates = value != "no",
                "cronologia" => choices.keeps_history = value != "no",
                "notifiche" => choices.insert(value, true),
                "senza-notifiche" => choices.insert(value, false),
                "preferito" => {
                    let (address, title) = value.split_once(' ').unwrap_or((value, ""));
                    choices.insert_favorite(address, title);
                }
                _ if choices.permits.read(name, value) => {}
                _ => choices.shield.read(name, value),
            }
        }
        choices.file = Some(file);
        choices
    }

    fn insert(&mut self, site: &str, can_notify: bool) {
        let is_name =
            !site.is_empty() && site.len() <= MAX_HOST && !site.contains(char::is_control);
        if is_name
            && (self.notifications.len() < MAX_SITES || self.notifications.contains_key(site))
        {
            self.notifications.insert(site.into(), can_notify);
        }
    }

    pub(crate) fn search(&self) -> &'static Search {
        &SEARCHES[self.search]
    }

    pub(crate) fn set_search(&mut self, place: usize) -> io::Result<()> {
        self.search = place.min(SEARCHES.len() - 1);
        self.save()
    }

    pub(crate) fn zoom(&self) -> u16 {
        self.zoom
    }

    pub(crate) fn set_zoom(&mut self, zoom: u16) -> io::Result<()> {
        self.zoom = zoom;
        self.save()
    }

    pub(crate) fn keeps_cookies(&self) -> bool {
        self.keeps_cookies
    }

    pub(crate) fn set_keeps_cookies(&mut self, keeps_cookies: bool) -> io::Result<()> {
        self.keeps_cookies = keeps_cookies;
        self.save()
    }

    pub(crate) fn isolates(&self) -> bool {
        self.isolates
    }

    pub(crate) fn set_isolates(&mut self, isolates: bool) -> io::Result<()> {
        self.isolates = isolates;
        self.save()
    }

    pub(crate) fn keeps_history(&self) -> bool {
        self.keeps_history
    }

    pub(crate) fn set_keeps_history(&mut self, keeps_history: bool) -> io::Result<()> {
        self.keeps_history = keeps_history;
        self.save()
    }

    /// Se il sito può mostrare notifiche. Assente se non lo ha ancora chiesto.
    pub(crate) fn can_notify(&self, site: &str) -> Option<bool> {
        self.notifications.get(site).copied()
    }

    pub(crate) fn notifications(&self) -> &BTreeMap<String, bool> {
        &self.notifications
    }

    pub(crate) fn trusted(&self) -> Vec<String> {
        let sites = self
            .notifications
            .iter()
            .filter(|(_, can_notify)| **can_notify);
        sites.map(|(site, _)| site.clone()).collect()
    }

    pub(crate) fn set_notifications(&mut self, site: &str, can_notify: bool) -> io::Result<()> {
        self.insert(site, can_notify);
        self.save()
    }

    /// Il sito dovrà chiederlo di nuovo.
    pub(crate) fn forget(&mut self, site: &str) -> io::Result<()> {
        self.notifications.remove(site);
        self.save()
    }

    pub(crate) fn favorites(&self) -> &[Favorite] {
        &self.favorites
    }

    pub(crate) fn is_favorite(&self, address: &str) -> bool {
        lasting(address)
            .is_some_and(|address| self.favorites.iter().any(|one| one.address == address))
    }

    /// Falso se l'indirizzo non si può conservare o non c'è più posto.
    fn insert_favorite(&mut self, address: &str, title: &str) -> bool {
        let Some(address) = lasting(address) else {
            return false;
        };
        if self.favorites.len() >= MAX_FAVORITES || self.is_favorite(&address) {
            return false;
        }
        let title = plain(title).chars().take(MAX_TITLE).collect();
        self.favorites.push(Favorite { address, title });
        true
    }

    /// Aggiunge la pagina, o la toglie se c'è già.
    pub(crate) fn switch_favorite(&mut self, address: &str, title: &str) -> io::Result<()> {
        if self.is_favorite(address) {
            let address = lasting(address).unwrap_or_default();
            self.favorites.retain(|one| one.address != address);
        } else if !self.insert_favorite(address, title) {
            return Ok(());
        }
        self.save()
    }

    /// Un'interruzione lascia le scelte di prima o quelle nuove, mai metà.
    pub(crate) fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let answer = |is_yes| if is_yes { "sì" } else { "no" };
        let mut text = format!(
            "ricerca = {}\ningrandimento = {}\ncookie = {}\ncronologia = {}\nmotori-separati = {}\n",
            self.search().key,
            self.zoom,
            answer(self.keeps_cookies),
            answer(self.keeps_history),
            answer(self.isolates)
        );
        text.push_str(&self.shield.write());
        text.push_str(&self.permits.write());
        for (site, can_notify) in &self.notifications {
            let name = if *can_notify {
                "notifiche"
            } else {
                "senza-notifiche"
            };
            text.push_str(&format!("{name} = {site}\n"));
        }
        for Favorite { address, title } in &self.favorites {
            text.push_str(&format!("preferito = {address} {title}\n"));
        }
        let new: &Path = &file.with_extension("nuovo");
        fs::write(new, text)?;
        fs::rename(new, file)
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
mod tests {
    use super::*;

    #[test]
    fn favorites_are_limited_and_keep_no_password() {
        let folder = std::env::temp_dir().join(format!("nova-preferiti-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("scelte.txt");
        let mut choices = Choices::load(file.clone());
        choices
            .switch_favorite(
                "https://io:segreta@nova.test/a?b=1",
                "Due\nrighe = \u{202e}una",
            )
            .unwrap();
        choices.switch_favorite("https://nova.test/", "").unwrap();
        for refused in [
            "data:text/html,a",
            "about:blank",
            "https://",
            "https://a.b/ c",
        ] {
            choices.switch_favorite(refused, "No").unwrap();
        }
        assert!(!fs::read_to_string(&file).unwrap().contains("segreta"));
        let mut choices = Choices::load(file.clone());
        let found: Vec<_> = choices.favorites().iter().collect();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].address, "https://nova.test/a?b=1");
        assert_eq!(found[0].title, "Due righe = una");
        assert_eq!(found[1].title, "");
        choices.switch_favorite("https://nova.test/", "").unwrap();
        assert!(!choices.is_favorite("https://nova.test/"));
        for number in 0..2 * MAX_FAVORITES {
            choices
                .switch_favorite(&format!("https://nova.test/{number}"), "")
                .unwrap();
        }
        assert_eq!(Choices::load(file).favorites().len(), MAX_FAVORITES);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_page_grows_and_shrinks_within_limits() {
        assert_eq!(next_zoom(100, true), 110);
        assert_eq!(next_zoom(100, false), 90);
        assert_eq!(next_zoom(300, true), 300);
        assert_eq!(next_zoom(50, false), 50);
        let limits = nova_engine_client::ZOOMS;
        assert_eq!((ZOOMS[0], ZOOMS[12]), (*limits.start(), *limits.end()));
    }

    #[test]
    fn choices_return_after_closing() {
        let folder = std::env::temp_dir().join(format!("nova-browser-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("scelte.txt");
        let mut choices = Choices::load(file.clone());
        assert_eq!(choices.search().name, "DuckDuckGo");
        choices.set_search(2).unwrap();
        choices.set_zoom(next_zoom(100, true)).unwrap();
        choices.set_keeps_cookies(false).unwrap();
        choices.set_keeps_history(false).unwrap();
        choices.set_notifications("nova.test", true).unwrap();
        choices.set_notifications("altro.test", false).unwrap();
        let mut choices = Choices::load(file.clone());
        assert_eq!(choices.search().name, "Bing");
        assert_eq!(choices.zoom(), 110);
        assert!(!choices.keeps_cookies() && !choices.keeps_history());
        assert_eq!(choices.can_notify("nova.test"), Some(true));
        assert_eq!(choices.trusted(), ["nova.test"]);
        choices.forget("nova.test").unwrap();
        assert_eq!(Choices::load(file.clone()).notifications().len(), 1);
        // Un file rovinato vale per ciò che si legge.
        fs::write(
            &file,
            "ricerca = altavista\ningrandimento = 7\n=\nnotifiche = \nnotifiche = a.b\nx = y",
        )
        .unwrap();
        let choices = Choices::load(file.clone());
        assert_eq!(
            (
                choices.search().name,
                choices.zoom(),
                choices.trusted().len()
            ),
            ("DuckDuckGo", 100, 1)
        );
        fs::write(&file, [0xff; 9]).unwrap();
        assert!(Choices::load(file).notifications().is_empty());
        fs::remove_dir_all(folder).unwrap();
    }
}
