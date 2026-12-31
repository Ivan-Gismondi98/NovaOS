//! I cookie dei siti tra una finestra e l'altra. Vivono nel motore; qui se ne conserva una copia, che nessuno interpreta.
//!
//! Sul disco va solo la parte con una scadenza, cifrata con una chiave che sta tra i segreti dell'utente: senza la sua
//! password non si legge. Senza chiave non si scrive niente.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use nova_engine_client::MAX_COOKIES;
use zeroize::Zeroize;

use crate::address::site_of;
use crate::safe::{COOKIES, Safe};

/// I cookie di un sito, come li scrive il motore: uno per riga.
#[derive(Default, PartialEq, Eq)]
struct Jar {
    lasting: String,
    passing: String,
}

impl Drop for Jar {
    fn drop(&mut self) {
        self.lasting.zeroize();
        self.passing.zeroize();
    }
}

#[derive(Default)]
pub(crate) struct Cookies {
    safe: Option<Safe>,
    /// Gli ultimi ricevuti, da ridare a un motore nuovo. Con un nome vuoto, quelli di cui non si capisce il sito.
    jars: BTreeMap<String, Jar>,
    /// Siti i cui cookie finiscono sempre con la finestra.
    forgetful: BTreeSet<String>,
}

/// Il sito di un cookie. Non si fida di una riga ambigua: un motore ingannato potrebbe scriverne una per un altro sito.
fn owner(line: &str) -> &str {
    let mut domains = line.split(';').skip(1).filter_map(|part| {
        let (name, value) = part.split_once('=')?;
        name.trim().eq_ignore_ascii_case("domain").then_some(value)
    });
    match (domains.next(), domains.next()) {
        (Some(domain), None) => site_of(domain.trim().trim_start_matches('.')),
        _ => "",
    }
}

fn sort(lasting: &str, passing: &str) -> BTreeMap<String, Jar> {
    let mut jars = BTreeMap::<String, Jar>::new();
    for line in lasting.split_inclusive('\n') {
        jars.entry(owner(line).into())
            .or_default()
            .lasting
            .push_str(line);
    }
    for line in passing.split_inclusive('\n') {
        jars.entry(owner(line).into())
            .or_default()
            .passing
            .push_str(line);
    }
    jars
}

/// Ciò che sta in un messaggio solo.
fn join<'a>(parts: impl Iterator<Item = &'a String>) -> String {
    let mut text = String::new();
    for line in parts.flat_map(|part| part.split_inclusive('\n')) {
        if text.len() + line.len() <= MAX_COOKIES {
            text.push_str(line);
        }
    }
    text
}

impl Cookies {
    /// Quelli dell'ultima volta. Se l'utente non li vuole, si elimina ciò che resta.
    pub(crate) fn open(safe: Safe, is_wanted: bool) -> Self {
        let mut lasting = if is_wanted {
            safe.read(&COOKIES)
                .and_then(|data| String::from_utf8(data).ok())
                .unwrap_or_default()
        } else {
            if let Err(error) = safe.remove(&COOKIES) {
                eprintln!("cookie non eliminati: {error}");
            }
            String::new()
        };
        let jars = sort(&lasting, "");
        lasting.zeroize();
        Self {
            safe: Some(safe),
            jars,
            forgetful: BTreeSet::new(),
        }
    }

    /// Per il resto di ciò che si conserva.
    pub(crate) fn safe(&mut self) -> Option<&mut Safe> {
        self.safe.as_mut()
    }

    pub(crate) fn can_last(&self) -> bool {
        self.safe.is_some()
    }

    /// Da ridare a un motore appena avviato, che è di tutti i siti.
    pub(crate) fn groups(&self) -> Vec<String> {
        let lasting = join(self.jars.values().map(|jar| &jar.lasting));
        let passing = join(self.jars.values().map(|jar| &jar.passing));
        let groups = [lasting, passing].into_iter();
        groups.filter(|group| !group.is_empty()).collect()
    }

    /// Quelli di un sito, da dare al suo motore.
    pub(crate) fn of(&self, site: &str) -> String {
        let jar = self.jars.get(site);
        join(jar.into_iter().flat_map(|jar| [&jar.lasting, &jar.passing]))
    }

    /// I siti che ne hanno.
    pub(crate) fn sites(&self) -> impl Iterator<Item = &str> {
        self.jars
            .keys()
            .map(String::as_str)
            .filter(|site| !site.is_empty())
    }

    /// Quelli di tutti i siti, dal solo motore che c'è.
    pub(crate) fn update(
        &mut self,
        lasting: &str,
        passing: &str,
        is_wanted: bool,
    ) -> io::Result<()> {
        let old = join(self.jars.values().map(|jar| &jar.lasting));
        self.jars = sort(lasting, passing);
        let is_new = old != join(self.jars.values().map(|jar| &jar.lasting));
        if is_new && is_wanted {
            self.save()
        } else {
            Ok(())
        }
    }

    /// Quelli di questi siti, dal motore che li mostra: gli altri che manda non valgono. Restituisce i siti per cui è cambiato
    /// qualcosa.
    pub(crate) fn change(&mut self, sites: &[String], lasting: &str, passing: &str) -> Vec<String> {
        let mut told = sort(lasting, passing);
        let mut changed = Vec::new();
        for site in sites.iter().filter(|site| !site.is_empty()) {
            let new = told.remove(site).unwrap_or_default();
            if *self.jars.get(site).unwrap_or(&Jar::default()) == new {
                continue;
            }
            changed.push(site.clone());
            if new == Jar::default() {
                self.jars.remove(site);
            } else {
                self.jars.insert(site.clone(), new);
            }
        }
        changed
    }

    /// Siti i cui cookie non vanno sul disco. Vero se sono cambiati.
    pub(crate) fn set_forgetful(&mut self, sites: BTreeSet<String>) -> bool {
        let is_new = self.forgetful != sites;
        self.forgetful = sites;
        is_new
    }

    pub(crate) fn save(&mut self) -> io::Result<()> {
        let kept = self.jars.iter();
        let kept = kept.filter(|(site, _)| !self.forgetful.contains(*site));
        let mut content = join(kept.map(|(_, jar)| &jar.lasting));
        let result = self
            .safe
            .as_mut()
            .map_or(Ok(()), |safe| safe.write(&COOKIES, content.as_bytes()));
        content.zeroize();
        result
    }

    /// Dal disco soltanto: la finestra aperta li tiene.
    pub(crate) fn erase(&self) -> io::Result<()> {
        self.safe
            .as_ref()
            .map_or(Ok(()), |safe| safe.remove(&COOKIES))
    }

    pub(crate) fn clear(&mut self) -> io::Result<()> {
        self.jars.clear();
        self.erase()
    }

    pub(crate) fn forget(&mut self, site: &str) {
        self.jars.remove(site);
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
mod tests {
    use std::fs;
    use std::path::Path;

    use zeroize::Zeroizing;

    use super::*;
    use crate::safe::{KEY, PROGRAMS};

    fn safe(folder: &Path, key: u8) -> Safe {
        let mut next = key;
        Safe {
            folder: folder.into(),
            key: Zeroizing::new([key; KEY]),
            random: Box::new(move |data| {
                next = next.wrapping_add(1);
                data.fill(next);
                Ok(())
            }),
        }
    }

    fn found(folder: &Path, key: u8) -> Vec<String> {
        Cookies::open(safe(folder, key), true).groups()
    }

    #[test]
    fn an_engine_speaks_only_for_its_sites() {
        let line =
            |value: &str, domain: &str| format!("0 1 1 9 a={value}; Path=/; Domain={domain}\n");
        let mut cookies = Cookies::default();
        let sites = ["negozio.it".to_owned()];
        let (own, other) = (line("1", "www.negozio.it"), line("2", "banca.it"));
        let told = format!("{own}{other}");
        assert_eq!(cookies.change(&sites, &told, ""), sites);
        assert_eq!(cookies.of("negozio.it"), own);
        assert!(cookies.of("banca.it").is_empty());
        assert!(cookies.change(&sites, &told, "").is_empty());
        // Una riga con due nomi non è di nessuno.
        let twice = own.replace("\n", "; domain=banca.it\n");
        cookies.change(&["banca.it".into()], &twice, "");
        assert!(cookies.of("banca.it").is_empty());
        // Uno che non c'è più è stato eliminato.
        assert_eq!(cookies.change(&sites, "", &other), sites);
        assert_eq!(cookies.sites().count(), 0);
    }

    #[test]
    fn only_lasting_cookies_reach_the_disk_and_never_readable() {
        let folder = std::env::temp_dir().join(format!("nova-cookie-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("cookie");
        let mut cookies = Cookies::open(safe(&folder, 1), true);
        cookies.update("durevole", "passeggero", true).unwrap();
        // A un motore nuovo della stessa finestra si ridanno tutti.
        assert_eq!(cookies.groups().len(), 2);
        let data = fs::read(&file).unwrap();
        assert!(
            !data
                .windows(4)
                .any(|part| part == b"dure" || part == b"pass")
        );
        assert_eq!(found(&folder, 1), ["durevole"]);

        // Un'altra chiave o un byte alterato: come se non ci fossero.
        assert!(found(&folder, 2).is_empty());
        for index in 0..data.len() {
            let mut altered = data.clone();
            altered[index] ^= 1;
            fs::write(&file, altered).unwrap();
            assert!(found(&folder, 1).is_empty());
        }
        fs::write(&file, &data[..23]).unwrap();
        assert!(found(&folder, 1).is_empty());

        // Un file non vale al posto di un altro.
        fs::write(folder.join("programmi"), &data).unwrap();
        assert!(safe(&folder, 1).read(&PROGRAMS).is_none());

        cookies.save().unwrap();
        assert_ne!(fs::read(&file).unwrap(), data);
        cookies.clear().unwrap();
        assert!(!file.exists() && cookies.groups().is_empty());

        // Chi non li vuole conservare non ne lascia.
        cookies.update("a", "", false).unwrap();
        assert!(!file.exists());
        cookies.save().unwrap();
        assert!(Cookies::open(safe(&folder, 1), false).groups().is_empty());
        assert!(!file.exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
