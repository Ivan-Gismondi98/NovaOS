//! Ciò che l'utente ha scelto per il browser, conservato nella sua cartella tra una volta e l'altra. Dei siti contiene solo
//! i nomi di quelli che hanno chiesto di mostrare notifiche.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use nova_engine_client::{MAX_HOST, MAX_SITES};

/// Byte del file. Uno più lungo non lo ha scritto il browser.
const MAX_FILE: u64 = 256 << 10;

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

#[derive(Default)]
pub(crate) struct Choices {
    /// Assente nelle prove, che non conservano niente.
    file: Option<PathBuf>,
    /// Posto in [`SEARCHES`].
    search: usize,
    /// Siti che hanno chiesto di mostrare notifiche, e se possono.
    notifications: BTreeMap<String, bool>,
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
                "notifiche" => choices.insert(value, true),
                "senza-notifiche" => choices.insert(value, false),
                _ => {}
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

    /// Un'interruzione lascia le scelte di prima o quelle nuove, mai metà.
    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut text = format!("ricerca = {}\n", self.search().key);
        for (site, can_notify) in &self.notifications {
            let name = if *can_notify {
                "notifiche"
            } else {
                "senza-notifiche"
            };
            text.push_str(&format!("{name} = {site}\n"));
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
    fn choices_return_after_closing() {
        let folder = std::env::temp_dir().join(format!("nova-browser-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("scelte.txt");
        let mut choices = Choices::load(file.clone());
        assert_eq!(choices.search().name, "DuckDuckGo");
        choices.set_search(2).unwrap();
        choices.set_notifications("nova.test", true).unwrap();
        choices.set_notifications("altro.test", false).unwrap();
        let mut choices = Choices::load(file.clone());
        assert_eq!(choices.search().name, "Bing");
        assert_eq!(choices.can_notify("nova.test"), Some(true));
        assert_eq!(choices.trusted(), ["nova.test"]);
        choices.forget("nova.test").unwrap();
        assert_eq!(Choices::load(file.clone()).notifications().len(), 1);
        // Un file rovinato vale per ciò che si legge.
        fs::write(
            &file,
            "ricerca = altavista\n=\nnotifiche = \nnotifiche = a.b\nx = y",
        )
        .unwrap();
        let choices = Choices::load(file.clone());
        assert_eq!(
            (choices.search().name, choices.trusted().len()),
            ("DuckDuckGo", 1)
        );
        fs::write(&file, [0xff; 9]).unwrap();
        assert!(Choices::load(file).notifications().is_empty());
        fs::remove_dir_all(folder).unwrap();
    }
}
