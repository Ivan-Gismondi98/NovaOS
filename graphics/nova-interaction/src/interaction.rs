//! Interazioni a cui si può assegnare un'operazione, con il loro nome nei file esportati.

use alloc::format;
use alloc::string::{String, ToString};
use core::fmt;
use core::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Lettera minuscola o cifra, secondo la disposizione di tastiera attiva.
    Character(char),
    /// Tasto funzione, da 1 a 24.
    Function(u8),
    Tab,
    Enter,
    Escape,
    Space,
    Backspace,
    Delete,
    /// Stamp.
    Print,
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    /// Tasto con il simbolo di sistema.
    pub system: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        control: false,
        alt: false,
        shift: false,
        system: false,
    };
    pub const SYSTEM: Self = Self {
        system: true,
        ..Self::NONE
    };
}

impl Modifiers {
    /// Testo per l'utente, con un `+` finale se ce n'è almeno uno.
    pub fn label(self) -> String {
        let names = [
            ("Ctrl+", self.control),
            ("Alt+", self.alt),
            ("Maiusc+", self.shift),
            ("Sistema+", self.system),
        ];
        let active = names.into_iter().filter(|(_, is_active)| *is_active);
        active.map(|(name, _)| name).collect()
    }
}

impl Key {
    fn label(self) -> String {
        match self {
            Self::Character(character) => character.to_uppercase().collect(),
            Self::Function(number) => format!("F{number}"),
            Self::Tab => "Tab".into(),
            Self::Enter => "Invio".into(),
            Self::Escape => "Esc".into(),
            Self::Print => "Stamp".into(),
            Self::Space => "Spazio".into(),
            Self::Backspace => "Backspace".into(),
            Self::Delete => "Canc".into(),
            Self::Up => "Freccia su".into(),
            Self::Down => "Freccia giù".into(),
            Self::Left => "Freccia sinistra".into(),
            Self::Right => "Freccia destra".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interaction {
    /// `count` va da 1 a 3.
    Click {
        button: Button,
        count: u8,
        modifiers: Modifiers,
    },
    /// Pressione prolungata, con il grado da 1 a 4.
    Hold(u8),
    /// Tocco breve con più dita, da 2 a 5.
    Tap(u8),
    /// Movimento con più dita, da 2 a 5.
    Swipe {
        fingers: u8,
        direction: Direction,
    },
    Pinch,
    Rotate,
    Shortcut {
        modifiers: Modifiers,
        key: Key,
    },
}

impl Interaction {
    pub const fn click(button: Button, count: u8) -> Self {
        Self::Click {
            button,
            count,
            modifiers: Modifiers::NONE,
        }
    }

    pub const fn swipe(fingers: u8, direction: Direction) -> Self {
        Self::Swipe { fingers, direction }
    }

    pub const fn shortcut(modifiers: Modifiers, key: Key) -> Self {
        Self::Shortcut { modifiers, key }
    }

    /// Interazioni che il sistema non lascia riassegnare: annullano una modalità, aprono la
    /// schermata protetta o ripristinano il profilo Standard.
    pub const RESERVED: [Self; 3] = [
        Self::shortcut(Modifiers::NONE, Key::Escape),
        Self::shortcut(CONTROL_ALT, Key::Delete),
        Self::shortcut(CONTROL_ALT, Key::Escape),
    ];

    /// Testo per l'utente. Il nome nei file esportati si ottiene con `Display`.
    pub fn label(self) -> String {
        match self {
            Self::Click {
                button,
                count,
                modifiers,
            } if modifiers == Modifiers::NONE => {
                let count = match count {
                    1 => "clic",
                    2 => "doppio clic",
                    _ => "triplo clic",
                };
                match button {
                    Button::Left => count.into(),
                    Button::Right => format!("{count} destro"),
                    Button::Middle => format!("{count} centrale"),
                    Button::Back => format!("{count} sul pulsante Indietro"),
                    Button::Forward => format!("{count} sul pulsante Avanti"),
                }
            }
            Self::Hold(stage) => format!("pressione prolungata, grado {stage}"),
            Self::Tap(fingers) => format!("tocco con {fingers} dita"),
            Self::Swipe { fingers, direction } => {
                let direction = match direction {
                    Direction::Up => "l'alto",
                    Direction::Down => "il basso",
                    Direction::Left => "sinistra",
                    Direction::Right => "destra",
                };
                format!("{fingers} dita verso {direction}")
            }
            Self::Pinch => "due dita che si avvicinano o si allontanano".into(),
            Self::Rotate => "rotazione con due dita".into(),
            Self::Shortcut { modifiers, key } => format!("{}{}", modifiers.label(), key.label()),
            Self::Click { .. } => self.to_string(),
        }
    }

    /// Richiede più dita, un percorso o una durata, quindi non è alla portata di tutti.
    pub fn is_complex(self) -> bool {
        match self {
            Self::Hold(_) | Self::Pinch | Self::Rotate => true,
            Self::Tap(fingers) | Self::Swipe { fingers, .. } => fingers > 2,
            Self::Click { count, .. } => count > 2,
            Self::Shortcut { .. } => false,
        }
    }

    pub(crate) fn is_valid(self) -> bool {
        match self {
            Self::Click { count, .. } => (1..=3).contains(&count),
            Self::Hold(stage) => (1..=4).contains(&stage),
            Self::Tap(fingers) | Self::Swipe { fingers, .. } => (2..=5).contains(&fingers),
            Self::Pinch | Self::Rotate => true,
            Self::Shortcut { modifiers, key } => match key {
                // Un carattere senza Ctrl, Alt o Sistema renderebbe impossibile scriverlo.
                Key::Character(character) => {
                    let combined = modifiers.control || modifiers.alt || modifiers.system;
                    combined && character.is_alphanumeric() && !character.is_uppercase()
                }
                Key::Function(number) => (1..=24).contains(&number),
                _ => modifiers != Modifiers::NONE || matches!(key, Key::Escape | Key::Print),
            },
        }
    }
}

const CONTROL_ALT: Modifiers = Modifiers {
    control: true,
    alt: true,
    ..Modifiers::NONE
};

const BUTTONS: [(&str, Button); 5] = [
    ("sinistro", Button::Left),
    ("destro", Button::Right),
    ("centrale", Button::Middle),
    ("indietro", Button::Back),
    ("avanti", Button::Forward),
];

const DIRECTIONS: [(&str, Direction); 4] = [
    ("su", Direction::Up),
    ("giù", Direction::Down),
    ("sinistra", Direction::Left),
    ("destra", Direction::Right),
];

const CLICKS: [(&str, u8); 3] = [("clic", 1), ("doppio-clic", 2), ("triplo-clic", 3)];

const KEYS: [(&str, Key); 11] = [
    ("tab", Key::Tab),
    ("invio", Key::Enter),
    ("esc", Key::Escape),
    ("spazio", Key::Space),
    ("backspace", Key::Backspace),
    ("canc", Key::Delete),
    ("stamp", Key::Print),
    ("freccia-su", Key::Up),
    ("freccia-giù", Key::Down),
    ("freccia-sinistra", Key::Left),
    ("freccia-destra", Key::Right),
];

pub(crate) fn name_of<T: Copy + PartialEq>(names: &[(&'static str, T)], value: T) -> &'static str {
    names
        .iter()
        .find_map(|(name, other)| (*other == value).then_some(*name))
        .unwrap_or("?")
}

pub(crate) fn value_of<T: Copy>(names: &[(&str, T)], text: &str) -> Option<T> {
    names
        .iter()
        .find_map(|(name, value)| (*name == text).then_some(*value))
}

impl fmt::Display for Modifiers {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, active) in [
            ("ctrl+", self.control),
            ("alt+", self.alt),
            ("maiusc+", self.shift),
            ("sistema+", self.system),
        ] {
            if active {
                formatter.write_str(name)?;
            }
        }
        Ok(())
    }
}

impl fmt::Display for Interaction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Click {
                button,
                count,
                modifiers,
            } => {
                let click = name_of(&CLICKS, count);
                write!(
                    formatter,
                    "{modifiers}{click}:{}",
                    name_of(&BUTTONS, button)
                )
            }
            Self::Hold(stage) => write!(formatter, "pressione:{stage}"),
            Self::Tap(fingers) => write!(formatter, "tocco:{fingers}"),
            Self::Swipe { fingers, direction } => {
                let direction = name_of(&DIRECTIONS, direction);
                write!(formatter, "swipe:{fingers}:{direction}")
            }
            Self::Pinch => formatter.write_str("pinch"),
            Self::Rotate => formatter.write_str("rotazione"),
            Self::Shortcut { modifiers, key } => {
                write!(formatter, "{modifiers}tasto:")?;
                match key {
                    Key::Character(character) => write!(formatter, "{character}"),
                    Key::Function(number) => write!(formatter, "f{number}"),
                    key => formatter.write_str(name_of(&KEYS, key)),
                }
            }
        }
    }
}

/// Il testo non corrisponde a un'interazione ammessa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownInteraction;

impl FromStr for Interaction {
    type Err = UnknownInteraction;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let interaction = parse(text).ok_or(UnknownInteraction)?;
        if interaction.is_valid() {
            Ok(interaction)
        } else {
            Err(UnknownInteraction)
        }
    }
}

fn parse(text: &str) -> Option<Interaction> {
    let mut modifiers = Modifiers::NONE;
    let mut rest = text;
    for (name, active) in [
        ("ctrl+", &mut modifiers.control),
        ("alt+", &mut modifiers.alt),
        ("maiusc+", &mut modifiers.shift),
        ("sistema+", &mut modifiers.system),
    ] {
        if let Some(next) = rest.strip_prefix(name) {
            *active = true;
            rest = next;
        }
    }
    let (kind, value) = rest.split_once(':').unwrap_or((rest, ""));
    if let Some(count) = value_of(&CLICKS, kind) {
        return Some(Interaction::Click {
            button: value_of(&BUTTONS, value)?,
            count,
            modifiers,
        });
    }
    if kind == "tasto" {
        let key = value_of(&KEYS, value).or_else(|| parse_key(value))?;
        return Some(Interaction::Shortcut { modifiers, key });
    }
    if modifiers != Modifiers::NONE {
        return None;
    }
    match kind {
        "pressione" => Some(Interaction::Hold(digit(value)?)),
        "tocco" => Some(Interaction::Tap(digit(value)?)),
        "swipe" => {
            let (fingers, direction) = value.split_once(':')?;
            Some(Interaction::Swipe {
                fingers: digit(fingers)?,
                direction: value_of(&DIRECTIONS, direction)?,
            })
        }
        "pinch" if rest == kind => Some(Interaction::Pinch),
        "rotazione" if rest == kind => Some(Interaction::Rotate),
        _ => None,
    }
}

fn parse_key(text: &str) -> Option<Key> {
    let mut characters = text.chars();
    let first = characters.next()?;
    if characters.as_str().is_empty() {
        return Some(Key::Character(first));
    }
    let number = text.strip_prefix('f')?;
    // Una sola forma per ogni tasto: "f01" e "f+1" non sono ammessi.
    let canonical = number.bytes().all(|byte| byte.is_ascii_digit()) && !number.starts_with('0');
    canonical.then(|| number.parse().ok().map(Key::Function))?
}

fn digit(text: &str) -> Option<u8> {
    match text.as_bytes() {
        [byte @ b'0'..=b'9'] => Some(byte - b'0'),
        _ => None,
    }
}
