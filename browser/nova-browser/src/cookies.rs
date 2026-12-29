//! I cookie dei siti tra una finestra e l'altra. Vivono nel motore; qui se ne conserva una copia, che nessuno interpreta.
//!
//! Sul disco va solo la parte con una scadenza, cifrata con una chiave che sta tra i segreti dell'utente: senza la sua
//! password non si legge. Senza chiave non si scrive niente.

use std::{io, mem};

use zeroize::Zeroize;

use crate::safe::{COOKIES, Safe};

#[derive(Default)]
pub(crate) struct Cookies {
    safe: Option<Safe>,
    /// Gli ultimi ricevuti, da ridare a un motore nuovo.
    lasting: String,
    passing: String,
}

impl Cookies {
    /// Quelli dell'ultima volta. Se l'utente non li vuole, si elimina ciò che resta.
    pub(crate) fn open(safe: Safe, is_wanted: bool) -> Self {
        let lasting = if is_wanted {
            safe.read(&COOKIES)
                .and_then(|data| String::from_utf8(data).ok())
                .unwrap_or_default()
        } else {
            if let Err(error) = safe.remove(&COOKIES) {
                eprintln!("cookie non eliminati: {error}");
            }
            String::new()
        };
        Self {
            safe: Some(safe),
            lasting,
            passing: String::new(),
        }
    }

    /// Per il resto di ciò che si conserva.
    pub(crate) fn safe(&mut self) -> Option<&mut Safe> {
        self.safe.as_mut()
    }

    pub(crate) fn can_last(&self) -> bool {
        self.safe.is_some()
    }

    /// Da ridare a un motore appena avviato.
    pub(crate) fn groups(&self) -> impl Iterator<Item = String> {
        let groups = [&self.lasting, &self.passing].into_iter();
        groups.filter(|group| !group.is_empty()).cloned()
    }

    pub(crate) fn update(
        &mut self,
        lasting: String,
        passing: String,
        is_wanted: bool,
    ) -> io::Result<()> {
        self.passing.zeroize();
        self.passing = passing;
        let mut old = mem::replace(&mut self.lasting, lasting);
        let is_new = old != self.lasting;
        old.zeroize();
        if is_new && is_wanted {
            self.save()
        } else {
            Ok(())
        }
    }

    pub(crate) fn save(&mut self) -> io::Result<()> {
        let content = &self.lasting;
        self.safe
            .as_mut()
            .map_or(Ok(()), |safe| safe.write(&COOKIES, content.as_bytes()))
    }

    /// Dal disco soltanto: la finestra aperta li tiene.
    pub(crate) fn erase(&self) -> io::Result<()> {
        self.safe
            .as_ref()
            .map_or(Ok(()), |safe| safe.remove(&COOKIES))
    }

    pub(crate) fn clear(&mut self) -> io::Result<()> {
        self.lasting.zeroize();
        self.passing.zeroize();
        self.erase()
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
        Cookies::open(safe(folder, key), true).groups().collect()
    }

    #[test]
    fn only_lasting_cookies_reach_the_disk_and_never_readable() {
        let folder = std::env::temp_dir().join(format!("nova-cookie-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("cookie");
        let mut cookies = Cookies::open(safe(&folder, 1), true);
        cookies
            .update("durevole".into(), "passeggero".into(), true)
            .unwrap();
        // A un motore nuovo della stessa finestra si ridanno tutti.
        assert_eq!(cookies.groups().count(), 2);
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
        assert!(!file.exists() && cookies.groups().next().is_none());

        // Chi non li vuole conservare non ne lascia.
        cookies.update("a".into(), String::new(), false).unwrap();
        assert!(!file.exists());
        cookies.save().unwrap();
        assert!(
            Cookies::open(safe(&folder, 1), false)
                .groups()
                .next()
                .is_none()
        );
        assert!(!file.exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
