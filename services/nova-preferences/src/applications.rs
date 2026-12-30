//! Applicazioni preferite e recenti di un utente, e parti della scrivania che ha nascosto. Le conosce solo la sua
//! scrivania: raccontano che cosa usa.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write as _};

use nova_permissions::is_valid_name;

use crate::text::{VERSION, lines};
use crate::{Error, MAX_TEXT};

pub const MAX_FAVORITES: usize = 12;
pub const MAX_RECENT: usize = 6;

const FAVORITE: &str = "preferita";
const RECENT: &str = "recente";
const HIDDEN: &str = "nascosto";
const ORDER: &str = "ordine";
const BAR: &str = "barra";
const LOW: &str = "basso";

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

/// Parte della scrivania che l'utente può spostare tra quelle del suo gruppo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Movable {
    Clock,
    Controls,
    Notifications,
    User,
    Favorites,
    Recent,
    Network,
    Volume,
    Quiet,
    Version,
}

/// Dove sta una [`Movable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Il lato destro della barra.
    Bar,
    Launcher,
    Controls,
}

impl Group {
    const ALL: [Self; 3] = [Self::Bar, Self::Launcher, Self::Controls];
}

impl Movable {
    /// Nell'ordine iniziale. Una lettera ciascuna: con un nome il testo più lungo supererebbe [`MAX_TEXT`].
    const LETTERS: [(char, Self, Group); 10] = [
        ('o', Self::Clock, Group::Bar),
        ('c', Self::Controls, Group::Bar),
        ('n', Self::Notifications, Group::Bar),
        ('u', Self::User, Group::Bar),
        ('p', Self::Favorites, Group::Launcher),
        ('r', Self::Recent, Group::Launcher),
        ('t', Self::Network, Group::Controls),
        ('v', Self::Volume, Group::Controls),
        ('s', Self::Quiet, Group::Controls),
        ('e', Self::Version, Group::Controls),
    ];

    fn known(self) -> (char, Self, Group) {
        Self::LETTERS[self as usize]
    }
}

/// Ordine delle parti di ogni gruppo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order([Movable; Movable::LETTERS.len()]);

impl Default for Order {
    fn default() -> Self {
        Self(Movable::LETTERS.map(|(_, movable, _)| movable))
    }
}

impl Order {
    pub fn of(&self, group: Group) -> impl Iterator<Item = Movable> {
        let all = self.0.into_iter();
        all.filter(move |movable| movable.known().2 == group)
    }

    /// Scambia una parte con quella accanto, nello stesso gruppo. Non fa nulla se è già al limite.
    pub fn shift(&mut self, movable: Movable, is_forward: bool) {
        let group = movable.known().2;
        let mut places =
            Vec::from_iter((0..self.0.len()).filter(|index| self.0[*index].known().2 == group));
        if !is_forward {
            places.reverse();
        }
        let found = places.windows(2).find(|pair| self.0[pair[0]] == movable);
        if let Some(pair) = found {
            self.0.swap(pair[0], pair[1]);
        }
    }

    pub fn reset(&mut self, group: Group) {
        let initial: Vec<Movable> = Self::default().of(group).collect();
        self.set(&initial);
    }

    /// Mette per prime, nel loro gruppo, le parti indicate. Le altre seguono: possono essere di una versione più recente
    /// di chi ha scelto l'ordine.
    fn set(&mut self, first: &[Movable]) {
        let mut wanted: Vec<Movable> = Vec::new();
        for movable in first.iter().chain(&self.0) {
            // Una parte ripetuta ne farebbe sparire un'altra.
            if !wanted.contains(movable) {
                wanted.push(*movable);
            }
        }
        for place in &mut self.0 {
            let group = place.known().2;
            let next = wanted.iter().position(|movable| movable.known().2 == group);
            if let Some(next) = next {
                *place = wanted.remove(next);
            }
        }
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
    pub order: Order,
    /// La barra sta sul lato inferiore dello schermo.
    pub is_bar_low: bool,
}

impl Applications {
    /// Nel dock di chi non ha ancora scelto. Quelle non installate non si vedono.
    #[must_use]
    pub fn initial() -> Self {
        Self {
            favorites: [
                "nova-browser",
                "rustyfiles",
                "rustystore",
                "rustyterminal",
                "impostazioni",
            ]
            .map(String::from)
            .into(),
            recent: Vec::new(),
            hidden: Hidden::default(),
            order: Order::default(),
            is_bar_low: false,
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

    /// Mette un'applicazione tra le preferite, prima di quella indicata o in fondo, o la sposta lì. Falso se non è tra le
    /// preferite e sono già [`MAX_FAVORITES`].
    pub fn place_favorite(&mut self, name: &str, before: Option<&str>) -> bool {
        if !self.is_favorite(name) && self.favorites.len() == MAX_FAVORITES {
            return false;
        }
        self.favorites.retain(|favorite| favorite != name);
        let before = before.and_then(|before| self.favorites.iter().position(|it| it == before));
        let place = before.unwrap_or(self.favorites.len());
        self.favorites.insert(place, name.into());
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
            if kind == BAR {
                applications.is_bar_low = name == LOW;
                continue;
            }
            if kind == ORDER {
                let known = |letter| {
                    let mut letters = Movable::LETTERS.iter();
                    letters.find(|(known, ..)| *known == letter)
                };
                let order: Vec<Movable> = name
                    .chars()
                    .filter_map(|letter| Some(known(letter)?.1))
                    .collect();
                applications.order.set(&order);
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
        if self.order != Order::default() {
            write!(formatter, "{ORDER} =")?;
            for group in Group::ALL {
                formatter.write_char(' ')?;
                for movable in self.order.of(group) {
                    formatter.write_char(movable.known().0)?;
                }
            }
            writeln!(formatter)?;
        }
        if self.is_bar_low {
            writeln!(formatter, "{BAR} = {LOW}")?;
        }
        Ok(())
    }
}
