//! Testo con una preferenza per riga, `nome = valore`. Le righe vuote e quelle che iniziano con `#` non contano.

use core::fmt;

use nova_theme::{
    Color, DockPlacement, DockSize, MinuteOfDay, Motion, TextScale, ThemeError, ThemeId, themes,
};

use crate::{Appearance, Energy, Preferences, TimeZone, Transparency};

/// Byte di un testo, al massimo: quanti ne porta un messaggio.
pub const MAX_TEXT: usize = 1024;
/// Prima riga di un file. Un numero diverso indica un formato che questa versione non conosce.
pub(crate) const VERSION: (&str, &str) = ("versione", "1");

const APPEARANCES: [(&str, Appearance); 3] = [
    ("chiaro", Appearance::Light),
    ("scuro", Appearance::Dark),
    ("automatico", Appearance::Automatic),
];
const CONTRASTS: [(&str, bool); 2] = [("normale", false), ("aumentato", true)];
const BUTTON_SIDES: [(&str, bool); 2] = [("sinistra", false), ("destra", true)];
const SWITCHES: [(&str, bool); 2] = [("spento", false), ("acceso", true)];
const MOTIONS: [(&str, Motion); 3] = [
    ("completo", Motion::Full),
    ("ridotto", Motion::Reduced),
    ("spento", Motion::Off),
];
const TRANSPARENCIES: [(&str, Transparency); 3] = [
    ("auto", Transparency::Auto),
    ("accesa", Transparency::On),
    ("spenta", Transparency::Off),
];
const DOCKS: [(&str, Option<DockPlacement>); 3] = [
    ("tema", None),
    ("basso", Some(DockPlacement::Bottom)),
    ("lato", Some(DockPlacement::Side)),
];
const ENERGIES: [(&str, Energy); 6] = [
    ("equilibrato", Energy::Balanced),
    ("prestazioni", Energy::Performance),
    ("efficienza", Energy::Efficiency),
    ("giochi", Energy::Gaming),
    ("creativita", Energy::Creative),
    ("sviluppo", Energy::Development),
];
const DELAYS: [(&str, Option<u8>); 6] = [
    ("mai", None),
    ("1", Some(1)),
    ("5", Some(5)),
    ("10", Some(10)),
    ("15", Some(15)),
    ("30", Some(30)),
];
/// Colore che segue il tema.
const FROM_THEME: &str = "tema";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    /// Il testo supera [`MAX_TEXT`].
    Length,
    /// Il file è di un'altra versione, oppure non la indica.
    Version,
    /// Manca `=`, oppure la preferenza compare due volte.
    Line,
    /// Preferenza che questa versione non conosce.
    Name,
    Value,
    /// Valori corretti che insieme non si possono applicare.
    Theme(ThemeError),
}

const ZOOMS: [(&str, u16); 4] = [("100%", 100), ("125%", 125), ("150%", 150), ("200%", 200)];

fn find<T: Copy>(values: &[(&str, T)], text: &str) -> Result<T, Error> {
    let found = values.iter().find(|(name, _)| *name == text);
    found.map(|(_, value)| *value).ok_or(Error::Value)
}

fn name<T: PartialEq>(values: &[(&'static str, T)], value: &T) -> &'static str {
    let found = values.iter().find(|(_, other)| other == value);
    // Ogni valore ha un nome.
    found.map_or("", |(name, _)| name)
}

/// Solo cifre: `parse` accetterebbe anche un segno.
pub(crate) fn number(text: &str) -> Option<u16> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())?
}

fn theme(text: &str) -> Result<ThemeId, Error> {
    let found = themes::ALL.iter().find(|theme| theme.id.0 == text);
    found.map(|theme| theme.id).ok_or(Error::Value)
}

fn time(text: &str) -> Result<MinuteOfDay, Error> {
    let part = |text: &str| {
        (text.len() == 2)
            .then(|| number(text)?.try_into().ok())
            .flatten()
    };
    text.split_once(':')
        .and_then(|(hour, minute)| MinuteOfDay::new(part(hour)?, part(minute)?))
        .ok_or(Error::Value)
}

fn accent(text: &str) -> Result<Option<Color>, Error> {
    if text == FROM_THEME {
        return Ok(None);
    }
    let digits = text.strip_prefix('#').filter(|digits| {
        digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
    });
    let value = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
    let [_, r, g, b] = value.ok_or(Error::Value)?.to_be_bytes();
    Ok(Some(Color::rgb(r, g, b)))
}

/// Nomi e valori di un testo, nell'ordine in cui compaiono.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = Result<(&str, &str), Error>> {
    text.lines().filter_map(line)
}

/// Nome e valore di una riga. `None` se non conta.
pub(crate) fn line(text: &str) -> Option<Result<(&str, &str), Error>> {
    let text = text.trim();
    if text.is_empty() || text.starts_with('#') {
        return None;
    }
    let parts = text.split_once('=').ok_or(Error::Line);
    Some(parts.map(|(name, value)| (name.trim(), value.trim())))
}

impl Preferences {
    /// Legge un file. Le preferenze assenti hanno il valore iniziale e quelle di una versione più recente si
    /// tralasciano.
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_TEXT {
            return Err(Error::Length);
        }
        let mut lines = lines(text);
        if lines.next() != Some(Ok(VERSION)) {
            return Err(Error::Version);
        }
        let mut preferences = Self::default();
        preferences.apply(lines, true)?;
        Ok(preferences)
    }

    /// Applica alcune scelte, tutte o nessuna. Il testo non indica la versione.
    pub fn changed(&self, text: &str) -> Result<Self, Error> {
        if text.len() > MAX_TEXT {
            return Err(Error::Length);
        }
        let mut preferences = *self;
        preferences.apply(lines(text), false)?;
        Ok(preferences)
    }

    fn apply<'a>(
        &mut self,
        lines: impl Iterator<Item = Result<(&'a str, &'a str), Error>>,
        skips_unknown: bool,
    ) -> Result<(), Error> {
        let mut seen = 0_u32;
        for line in lines {
            let (name, value) = line?;
            let index = match name {
                "tema-chiaro" => {
                    self.light_theme = theme(value)?;
                    0
                }
                "tema-scuro" => {
                    self.dark_theme = theme(value)?;
                    1
                }
                "aspetto" => {
                    self.appearance = find(&APPEARANCES, value)?;
                    2
                }
                "chiaro-dalle" => {
                    self.light_from = time(value)?;
                    3
                }
                "scuro-dalle" => {
                    self.dark_from = time(value)?;
                    4
                }
                "colore" => {
                    self.accent = accent(value)?;
                    5
                }
                "contrasto" => {
                    self.increased_contrast = find(&CONTRASTS, value)?;
                    6
                }
                "testo" => {
                    let percent = value.strip_suffix('%').and_then(number);
                    self.text_scale = percent
                        .and_then(TextScale::from_percent)
                        .ok_or(Error::Value)?;
                    7
                }
                "movimento" => {
                    self.motion = find(&MOTIONS, value)?;
                    8
                }
                "trasparenza" => {
                    self.transparency = find(&TRANSPARENCIES, value)?;
                    9
                }
                "dock" => {
                    self.dock = find(&DOCKS, value)?;
                    10
                }
                "dimensione-dock" => {
                    let percent = value.strip_suffix('%').and_then(number);
                    self.dock_size = percent
                        .and_then(DockSize::from_percent)
                        .ok_or(Error::Value)?;
                    11
                }
                "lettore-schermo" => {
                    self.reads_aloud = find(&SWITCHES, value)?;
                    12
                }
                "blocco-automatico" => {
                    self.lock_after = find(&DELAYS, value)?;
                    13
                }
                "fuso-orario" => {
                    self.time_zone = TimeZone::find(value).ok_or(Error::Value)?;
                    14
                }
                "ingrandimento" => {
                    self.zoom = find(&ZOOMS, value)?;
                    15
                }
                "spegni-schermo" => {
                    self.sleep_after = find(&DELAYS, value)?;
                    16
                }
                "pulsanti-finestre" => {
                    self.has_buttons_on_right = find(&BUTTON_SIDES, value)?;
                    17
                }
                "energia" => {
                    self.energy = find(&ENERGIES, value)?;
                    18
                }
                _ if skips_unknown => continue,
                _ => return Err(Error::Name),
            };
            if seen & 1 << index != 0 {
                return Err(Error::Line);
            }
            seen |= 1 << index;
        }
        self.check().map_err(Error::Theme)
    }
}

/// Il testo di un file, con tutte le preferenze.
impl fmt::Display for Preferences {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut line =
            |name: &str, value: fmt::Arguments<'_>| writeln!(formatter, "{name} = {value}");
        line(VERSION.0, format_args!("{}", VERSION.1))?;
        line("tema-chiaro", format_args!("{}", self.light_theme.0))?;
        line("tema-scuro", format_args!("{}", self.dark_theme.0))?;
        line(
            "aspetto",
            format_args!("{}", name(&APPEARANCES, &self.appearance)),
        )?;
        for (name, time) in [
            ("chiaro-dalle", self.light_from),
            ("scuro-dalle", self.dark_from),
        ] {
            let minutes = time.minutes();
            line(
                name,
                format_args!("{:02}:{:02}", minutes / 60, minutes % 60),
            )?;
        }
        match self.accent {
            None => line("colore", format_args!("{FROM_THEME}"))?,
            Some(Color { r, g, b, .. }) => {
                line("colore", format_args!("#{r:02x}{g:02x}{b:02x}"))?;
            }
        }
        line(
            "contrasto",
            format_args!("{}", name(&CONTRASTS, &self.increased_contrast)),
        )?;
        line("testo", format_args!("{}%", self.text_scale.percent()))?;
        line(
            "movimento",
            format_args!("{}", name(&MOTIONS, &self.motion)),
        )?;
        line(
            "trasparenza",
            format_args!("{}", name(&TRANSPARENCIES, &self.transparency)),
        )?;
        line("dock", format_args!("{}", name(&DOCKS, &self.dock)))?;
        let size = self.dock_size.percent();
        line("dimensione-dock", format_args!("{size}%"))?;
        let side = name(&BUTTON_SIDES, &self.has_buttons_on_right);
        line("pulsanti-finestre", format_args!("{side}"))?;
        let reader = name(&SWITCHES, &self.reads_aloud);
        line("lettore-schermo", format_args!("{reader}"))?;
        let minutes = name(&DELAYS, &self.lock_after);
        line("blocco-automatico", format_args!("{minutes}"))?;
        let minutes = name(&DELAYS, &self.sleep_after);
        line("spegni-schermo", format_args!("{minutes}"))?;
        line(
            "ingrandimento",
            format_args!("{}", name(&ZOOMS, &self.zoom)),
        )?;
        line("fuso-orario", format_args!("{}", self.time_zone.name()))?;
        line("energia", format_args!("{}", name(&ENERGIES, &self.energy)))
    }
}
