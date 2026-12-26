//! Preferenze di un utente e formato in cui si salvano:
//!
//! ```text
//! nova-suoni 1
//! profilo personalizzato
//! volume 80
//! muto no
//! base standard
//! spento file.nel-cestino
//! acceso interfaccia.volume
//! sostituito rete.persa
//! ```
//!
//! `base` e le righe successive descrivono il profilo personalizzato, che si conserva anche mentre ne
//! è in uso un altro. Le righe `sostituito` indicano gli eventi per cui l'utente ha scelto un proprio
//! file: valgono con ogni profilo e seguono tutte le altre.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use nova_audio_protocol::Volume;

use crate::catalog::{MAX_ID, MAX_SOUNDS, Sound, Tier, is_id};

const HEADER: &str = "nova-suoni 1";
/// Byte di un file di preferenze.
pub const MAX_LENGTH: usize = 128 + MAX_SOUNDS * (2 * MAX_ID + 20);

/// Profilo fisso.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    Silent,
    Minimal,
    #[default]
    Standard,
    Complete,
}

impl Preset {
    const ALL: [(Self, &'static str); 4] = [
        (Self::Silent, "silenzioso"),
        (Self::Minimal, "minimal"),
        (Self::Standard, "standard"),
        (Self::Complete, "completo"),
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Silent => "silenzioso",
            Self::Minimal => "minimal",
            Self::Standard => "standard",
            Self::Complete => "completo",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        all.find_map(|(preset, text)| (text == name).then_some(preset))
    }

    #[must_use]
    pub fn includes(self, tier: Tier) -> bool {
        match self {
            Self::Silent => false,
            Self::Minimal => tier <= Tier::Minimal,
            Self::Standard => tier <= Tier::Standard,
            Self::Complete => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Preset(Preset),
    /// Un profilo fisso con le modifiche dell'utente.
    Custom,
}

impl Default for Profile {
    fn default() -> Self {
        Self::Preset(Preset::default())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Riga, contata da 1, mancante o che non si può interpretare.
    Line(usize),
    /// Troppi eventi modificati, o file troppo lungo.
    Full,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    profile: Profile,
    /// Vale per tutti i suoni di sistema, non per le applicazioni.
    pub volume: Volume,
    /// Profilo da cui nasce quello personalizzato.
    base: Preset,
    /// Eventi diversi dalla base. Possono comparire eventi che questo catalogo non conosce.
    changes: Vec<(String, bool)>,
    /// Eventi con un suono scelto dall'utente.
    replaced: Vec<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            profile: Profile::default(),
            volume: Volume::FULL,
            base: Preset::default(),
            changes: Vec::new(),
            replaced: Vec::new(),
        }
    }
}

impl Preferences {
    #[must_use]
    pub fn profile(&self) -> Profile {
        self.profile
    }

    /// Cambia profilo. Quello personalizzato ritrova le ultime modifiche.
    pub fn select(&mut self, profile: Profile) {
        self.profile = profile;
    }

    /// Scelta per un evento, senza tenere conto di volume e silenzio.
    #[must_use]
    pub fn is_enabled(&self, sound: &Sound<'_>) -> bool {
        match self.profile {
            Profile::Preset(preset) => preset.includes(sound.tier),
            Profile::Custom => {
                let change = self.changes.iter().find(|(id, _)| id == sound.id);
                change.map_or(self.base.includes(sound.tier), |(_, is_enabled)| {
                    *is_enabled
                })
            }
        }
    }

    /// Vero se il volume non lascia sentire nulla.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.volume.is_muted || self.volume.level() == 0
    }

    /// Vero se l'evento deve sentirsi.
    #[must_use]
    pub fn is_audible(&self, sound: &Sound<'_>) -> bool {
        !self.is_silent() && self.is_enabled(sound)
    }

    /// Accende o spegne un evento. Da un profilo fisso si passa a quello personalizzato, che parte da
    /// lì e sostituisce il precedente.
    pub fn set_enabled(&mut self, sound: &Sound<'_>, is_enabled: bool) -> Result<(), Error> {
        if self.is_enabled(sound) == is_enabled {
            return Ok(());
        }
        if let Profile::Preset(base) = self.profile {
            self.base = base;
            self.changes.clear();
        }
        self.changes.retain(|(id, _)| id != sound.id);
        if self.base.includes(sound.tier) != is_enabled {
            if self.changes.len() == MAX_SOUNDS {
                return Err(Error::Full);
            }
            self.changes.push((sound.id.into(), is_enabled));
        }
        self.profile = Profile::Custom;
        Ok(())
    }

    #[must_use]
    pub fn is_replaced(&self, sound: &Sound<'_>) -> bool {
        self.replaced.iter().any(|id| id == sound.id)
    }

    /// Indica se per un evento vale il file dell'utente.
    pub fn set_replaced(&mut self, sound: &Sound<'_>, is_replaced: bool) -> Result<(), Error> {
        self.replaced.retain(|id| id != sound.id);
        if is_replaced {
            if self.replaced.len() == MAX_SOUNDS {
                return Err(Error::Full);
            }
            self.replaced.push(sound.id.into());
        }
        Ok(())
    }

    /// Eventi con un suono scelto dall'utente, anche se non sono nel catalogo.
    pub fn replaced(&self) -> impl Iterator<Item = &str> {
        self.replaced.iter().map(String::as_str)
    }

    #[must_use]
    pub fn encode(&self) -> String {
        let profile = match self.profile {
            Profile::Preset(preset) => preset.name(),
            Profile::Custom => "personalizzato",
        };
        let muted = if self.volume.is_muted { "sì" } else { "no" };
        let (volume, base) = (self.volume.level(), self.base.name());
        let mut text = String::new();
        // Scrivere in una stringa non fallisce.
        let _ = writeln!(
            text,
            "{HEADER}\nprofilo {profile}\nvolume {volume}\nmuto {muted}\nbase {base}"
        );
        for (id, is_enabled) in &self.changes {
            let state = if *is_enabled { "acceso" } else { "spento" };
            let _ = writeln!(text, "{state} {id}");
        }
        for id in &self.replaced {
            let _ = writeln!(text, "sostituito {id}");
        }
        text
    }

    /// Legge ciò che ha scritto [`Self::encode`]. Un file errato si rifiuta per intero.
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_LENGTH {
            return Err(Error::Full);
        }
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(Error::Line(1));
        }
        let mut value = |number, key| {
            let words = lines.next().and_then(|line| line.split_once(' '));
            let value = words.filter(|(found, _)| *found == key);
            value.map(|(_, value)| value).ok_or(Error::Line(number))
        };
        let profile = match value(2, "profilo")? {
            "personalizzato" => Profile::Custom,
            name => Profile::Preset(Preset::parse(name).ok_or(Error::Line(2))?),
        };
        let level = value(3, "volume")?.parse().map_err(|_| Error::Line(3))?;
        let is_muted = match value(4, "muto")? {
            "sì" => true,
            "no" => false,
            _ => return Err(Error::Line(4)),
        };
        let volume = Volume::new(level, is_muted).ok_or(Error::Line(3))?;
        let base = Preset::parse(value(5, "base")?).ok_or(Error::Line(5))?;
        let mut changes: Vec<(String, bool)> = Vec::new();
        let mut replaced: Vec<String> = Vec::new();
        for (index, line) in lines.enumerate() {
            let error = Error::Line(index + 6);
            let (key, id) = line.split_once(' ').ok_or(error)?;
            if !is_id(id) {
                return Err(error);
            }
            let is_enabled = match key {
                "acceso" => true,
                "spento" => false,
                "sostituito" if replaced.iter().any(|other| other == id) => return Err(error),
                "sostituito" => {
                    if replaced.len() == MAX_SOUNDS {
                        return Err(Error::Full);
                    }
                    replaced.push(id.into());
                    continue;
                }
                _ => return Err(error),
            };
            if !replaced.is_empty() || changes.iter().any(|(other, _)| other == id) {
                return Err(error);
            }
            if changes.len() == MAX_SOUNDS {
                return Err(Error::Full);
            }
            changes.push((id.into(), is_enabled));
        }
        Ok(Self {
            profile,
            volume,
            base,
            changes,
            replaced,
        })
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;
    use crate::catalog::Catalog;

    const TEXT: &str = include_str!("../../../assets/audio/catalogo.txt");

    fn count(preferences: &Preferences, catalog: &Catalog<'_>) -> usize {
        let sounds = catalog.sounds().iter();
        sounds.filter(|sound| preferences.is_audible(sound)).count()
    }

    #[test]
    fn profiles_enable_the_approved_sounds() {
        let catalog = Catalog::parse(TEXT).unwrap();
        let mut preferences = Preferences::default();
        assert_eq!(count(&preferences, &catalog), 17);
        for (preset, expected) in [
            (Preset::Silent, 0),
            (Preset::Minimal, 6),
            (Preset::Standard, 17),
            (Preset::Complete, 40),
        ] {
            preferences.select(Profile::Preset(preset));
            assert_eq!(count(&preferences, &catalog), expected);
        }
    }

    #[test]
    fn a_change_starts_a_custom_profile_from_the_current_one() {
        let catalog = Catalog::parse(TEXT).unwrap();
        let trash = catalog.find("file.nel-cestino").unwrap();
        let volume = catalog.find("interfaccia.volume").unwrap();
        let mut preferences = Preferences::default();
        // Confermare ciò che vale già non cambia profilo.
        preferences.set_enabled(trash, true).unwrap();
        assert_eq!(preferences.profile(), Profile::default());

        preferences.set_enabled(trash, false).unwrap();
        preferences.set_enabled(volume, true).unwrap();
        assert_eq!(preferences.profile(), Profile::Custom);
        assert!(!preferences.is_enabled(trash) && preferences.is_enabled(volume));
        assert_eq!(count(&preferences, &catalog), 17);

        // Un altro profilo non cancella le modifiche.
        preferences.select(Profile::Preset(Preset::Silent));
        assert_eq!(count(&preferences, &catalog), 0);
        preferences.select(Profile::Custom);
        assert!(!preferences.is_enabled(trash) && preferences.is_enabled(volume));

        // Una modifica fatta da un altro profilo ne crea uno nuovo.
        preferences.select(Profile::Preset(Preset::Silent));
        preferences.set_enabled(volume, true).unwrap();
        assert_eq!(count(&preferences, &catalog), 1);

        // Tornando alla base non resta nulla da ricordare.
        preferences.set_enabled(volume, false).unwrap();
        assert_eq!(preferences.changes, []);
    }

    #[test]
    fn silence_wins_over_every_choice() {
        let catalog = Catalog::parse(TEXT).unwrap();
        let mut preferences = Preferences::default();
        preferences.select(Profile::Preset(Preset::Complete));
        for volume in [Volume::new(0, false), Volume::new(100, true)] {
            preferences.volume = volume.unwrap();
            assert_eq!(count(&preferences, &catalog), 0);
        }
        preferences.volume = Volume::new(1, false).unwrap();
        assert_eq!(count(&preferences, &catalog), 40);
    }

    #[test]
    fn preferences_survive_the_round_trip() {
        let catalog = Catalog::parse(TEXT).unwrap();
        let mut preferences = Preferences::default();
        assert_eq!(
            Preferences::parse(&preferences.encode()),
            Ok(preferences.clone())
        );
        for sound in catalog.sounds() {
            let is_enabled = preferences.is_enabled(sound);
            preferences.set_enabled(sound, !is_enabled).unwrap();
            preferences.set_replaced(sound, true).unwrap();
        }
        let first = &catalog.sounds()[0];
        preferences.set_replaced(first, false).unwrap();
        assert!(!preferences.is_replaced(first));
        assert_eq!(preferences.replaced().count(), 39);
        preferences.volume = Volume::new(35, true).unwrap();
        for profile in [Profile::Custom, Profile::Preset(Preset::Minimal)] {
            preferences.select(profile);
            assert_eq!(
                Preferences::parse(&preferences.encode()),
                Ok(preferences.clone())
            );
        }
    }

    #[test]
    fn the_longest_file_can_be_read_again() {
        let ids = (0..MAX_SOUNDS).map(|index| {
            let last = |digit: usize| char::from(b"abcdefghijklmnop"[digit % 16]);
            let name = "a".repeat(MAX_ID - 4);
            format!("{name}.a{}{}", last(index / 16), last(index))
        });
        let replaced: Vec<_> = ids.collect();
        let preferences = Preferences {
            profile: Profile::Custom,
            changes: replaced.iter().map(|id| (id.clone(), false)).collect(),
            replaced,
            ..Preferences::default()
        };
        let text = preferences.encode();
        assert_eq!(Preferences::parse(&text), Ok(preferences));
        let more = text + "sostituito a.b\n";
        assert_eq!(Preferences::parse(&more), Err(Error::Full));
    }

    #[test]
    fn wrong_files_are_refused() {
        let right =
            "nova-suoni 1\nprofilo standard\nvolume 80\nmuto no\nbase standard\nspento a.b\n";
        assert!(Preferences::parse(right).is_ok());
        for (from, to, line) in [
            ("suoni 1", "suoni 2", 1),
            ("profilo standard", "profilo altro", 2),
            ("profilo", "profili", 2),
            ("volume 80", "volume 101", 3),
            ("volume 80", "volume -1", 3),
            ("muto no", "muto forse", 4),
            ("base standard", "base personalizzato", 5),
            ("spento a.b", "sospeso a.b", 6),
            ("spento a.b", "spento ../b", 6),
            ("spento a.b", "spento a.b\nacceso a.b", 7),
            ("spento a.b\n", "\n", 6),
            ("spento a.b", "sostituito a.b\nsostituito a.b", 7),
            ("spento a.b", "sostituito a.b\nspento a.b", 7),
        ] {
            let text = right.replacen(from, to, 1);
            assert_eq!(Preferences::parse(&text), Err(Error::Line(line)), "{to}");
        }
        for length in 0..right.len() - "\nspento a.b\n".len() {
            assert!(Preferences::parse(&right[..length]).is_err(), "{length}");
        }
    }
}
