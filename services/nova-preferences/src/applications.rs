//! Applicazioni preferite e recenti di un utente, e parti della scrivania che ha nascosto. Le conosce solo la sua
//! scrivania: raccontano che cosa usa.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use nova_permissions::is_valid_name;

use crate::text::{VERSION, lines};
use crate::{Error, MAX_TEXT};

pub const MAX_FAVORITES: usize = 12;
pub const MAX_RECENT: usize = 6;

const FAVORITE: &str = "preferita";
const RECENT: &str = "recente";
const HIDDEN: &str = "nascosto";

/// Parte della scrivania che l'utente può nascondere. Nessuna è l'unica strada verso una funzione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    SystemName,
    Date,
    UserName,
    Favorites,
    Recent,
    Network,
    Volume,
    Version,
}

impl Component {
    /// Nomi brevi: con l'elenco più lungo il testo deve restare entro [`MAX_TEXT`].
    const NAMES: [(&'static str, Self); 8] = [
        ("sistema", Self::SystemName),
        ("data", Self::Date),
        ("utente", Self::UserName),
        ("preferite", Self::Favorites),
        ("recenti", Self::Recent),
        ("rete", Self::Network),
        ("volume", Self::Volume),
        ("versione", Self::Version),
    ];

    pub fn all() -> impl Iterator<Item = Self> {
        Self::NAMES.into_iter().map(|(_, component)| component)
    }
}

/// Parti nascoste.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hidden(u8);

impl Hidden {
    #[must_use]
    pub fn contains(self, component: Component) -> bool {
        self.0 & 1 << component as u8 != 0
    }

    pub fn set(&mut self, component: Component, is_hidden: bool) {
        let bit = 1 << component as u8;
        self.0 = if is_hidden {
            self.0 | bit
        } else {
            self.0 & !bit
        };
    }
}

/// Si indicano con l'identificativo. Possono non essere più installate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applications {
    /// Nell'ordine del dock.
    favorites: Vec<String>,
    /// Dall'ultima avviata.
    recent: Vec<String>,
    pub hidden: Hidden,
}

impl Applications {
    /// Nel dock di chi non ha ancora scelto. Quelle non installate non si vedono.
    #[must_use]
    pub fn initial() -> Self {
        Self {
            favorites: ["rustyfiles", "impostazioni"].map(String::from).into(),
            recent: Vec::new(),
            hidden: Hidden::default(),
        }
    }

    #[must_use]
    pub fn favorites(&self) -> &[String] {
        &self.favorites
    }

    #[must_use]
    pub fn recent(&self) -> &[String] {
        &self.recent
    }

    #[must_use]
    pub fn is_favorite(&self, name: &str) -> bool {
        self.favorites.iter().any(|favorite| favorite == name)
    }

    /// Aggiunge un'applicazione alle preferite o la toglie. Falso se sono già [`MAX_FAVORITES`].
    pub fn toggle_favorite(&mut self, name: &str) -> bool {
        if self.is_favorite(name) {
            self.favorites.retain(|favorite| favorite != name);
        } else if self.favorites.len() == MAX_FAVORITES {
            return false;
        } else {
            self.favorites.push(name.into());
        }
        true
    }

    /// Ordina le preferite come in `names`. Quelle che mancano non lo sono più; un nome nuovo si tralascia.
    pub fn arrange(&mut self, names: &[String]) {
        let mut arranged = Vec::new();
        for name in names {
            if self.is_favorite(name) && !arranged.contains(name) {
                arranged.push(name.clone());
            }
        }
        self.favorites = arranged;
    }

    /// L'utente ha avviato un'applicazione.
    pub fn launched(&mut self, name: &str) {
        self.recent.retain(|recent| recent != name);
        self.recent.insert(0, name.into());
        self.recent.truncate(MAX_RECENT);
    }

    pub fn forget_recent(&mut self) {
        self.recent.clear();
    }

    /// Legge un file, che ha la stessa forma di quello delle preferenze. Una riga sconosciuta si tralascia: può
    /// venire da una versione più recente.
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_TEXT {
            return Err(Error::Length);
        }
        let mut lines = lines(text);
        if lines.next() != Some(Ok(VERSION)) {
            return Err(Error::Version);
        }
        let mut applications = Self::default();
        for line in lines {
            let (kind, name) = line?;
            if kind == HIDDEN {
                // Una parte sconosciuta può venire da una versione più recente.
                let mut names = Component::NAMES.iter();
                if let Some((_, component)) = names.find(|(known, _)| *known == name) {
                    applications.hidden.set(*component, true);
                }
                continue;
            }
            let (list, limit) = match kind {
                FAVORITE => (&mut applications.favorites, MAX_FAVORITES),
                RECENT => (&mut applications.recent, MAX_RECENT),
                _ => continue,
            };
            if !is_valid_name(name) {
                return Err(Error::Value);
            }
            if list.len() == limit || list.iter().any(|other| other == name) {
                return Err(Error::Line);
            }
            list.push(name.into());
        }
        Ok(applications)
    }
}

/// Il testo di un file.
impl fmt::Display for Applications {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(formatter, "{} = {}", VERSION.0, VERSION.1)?;
        for (kind, list) in [(FAVORITE, &self.favorites), (RECENT, &self.recent)] {
            for name in list {
                writeln!(formatter, "{kind} = {name}")?;
            }
        }
        for (name, component) in Component::NAMES {
            if self.hidden.contains(component) {
                writeln!(formatter, "{HIDDEN} = {name}")?;
            }
        }
        Ok(())
    }
}
