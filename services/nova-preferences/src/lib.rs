//! Preferenze di un utente.
//!
//! [`Preferences`] le conserva e le scrive in un testo leggibile, uguale nel file, nei messaggi del servizio
//! e in quelli per il servizio grafico. [`Applications`] fa lo stesso con le applicazioni preferite e recenti,
//! [`Folders`] con le cartelle del dock, [`Notifications`] con le notifiche e [`Gestures`] con mouse e gesti. [`protocol`] contiene le richieste al
//! servizio e [`appearance`] ciò che ricevono i programmi con finestre.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod appearance;
mod applications;
mod folders;
mod gestures;
mod notifications;
pub mod protocol;
mod text;
mod zone;

#[cfg(test)]
mod tests;

use nova_theme::{
    Color, DockPlacement, DockSize, MinuteOfDay, Motion, TextScale, ThemeError, ThemeId, themes,
};

pub use applications::{
    Applications, Component, Group, Hidden, MAX_FAVORITES, MAX_RECENT, Movable, Order,
};
pub use folders::{Folders, MAX_FOLDERS, Unplaced};
pub use gestures::{Gestures, POINTER_SPEEDS, PRESS_TIMES, ProfileError};
pub use notifications::{MAX_MUTED, Notifications};
pub use text::{Error, MAX_TEXT};
pub use zone::TimeZone;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    Light,
    Dark,
    /// Secondo gli orari scelti.
    Automatic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transparency {
    /// Decide il sistema, secondo il computer.
    #[default]
    Auto,
    On,
    Off,
}

impl Transparency {
    /// `automatic` è la scelta del sistema per questo computer.
    #[must_use]
    pub fn is_on(self, automatic: bool) -> bool {
        match self {
            Self::Auto => automatic,
            Self::On => true,
            Self::Off => false,
        }
    }
}

/// Profilo di sistema mentre questo utente usa il computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Energy {
    #[default]
    Balanced,
    /// Il lavoro in secondo piano cede quasi tutto il tempo alle applicazioni.
    Performance,
    /// Il lavoro in secondo piano ha un limite anche a processori liberi, e la trasparenza automatica è spenta.
    Efficiency,
    /// L'applicazione in uso riceve più tempo delle altre.
    Gaming,
    /// Un'applicazione che lavora con più thread riceve più tempo di una che ne usa uno.
    Creative,
    /// I programmi avviati da un'applicazione, come una compilazione, non la rallentano.
    Development,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    pub light_theme: ThemeId,
    pub dark_theme: ThemeId,
    pub appearance: Appearance,
    /// Orari dell'aspetto automatico. Restano anche quando non è in uso.
    pub light_from: MinuteOfDay,
    pub dark_from: MinuteOfDay,
    /// `None` segue il tema.
    pub accent: Option<Color>,
    pub increased_contrast: bool,
    pub text_scale: TextScale,
    pub motion: Motion,
    pub transparency: Transparency,
    /// `None` segue il suggerimento del tema.
    pub dock: Option<DockPlacement>,
    pub dock_size: DockSize,
    /// I pulsanti delle finestre stanno a destra del titolo invece che a sinistra.
    pub has_buttons_on_right: bool,
    /// Un lettore dice il componente in uso.
    pub reads_aloud: bool,
    /// Minuti senza usare il computer dopo i quali lo schermo si blocca. `None`: mai.
    pub lock_after: Option<u8>,
    /// Minuti senza usare il computer dopo i quali gli schermi si spengono. `None`: mai.
    pub sleep_after: Option<u8>,
    pub time_zone: TimeZone,
    /// Percentuale con cui ingrandire tutto ciò che è sullo schermo, oltre a quanto decide il sistema.
    pub zoom: u16,
    pub energy: Energy,
}

const fn hour(hour: u8) -> MinuteOfDay {
    match MinuteOfDay::new(hour, 0) {
        Some(time) => time,
        None => panic!("ora errata"),
    }
}

/// Un orario qualsiasi, per i controlli che non dipendono dall'ora.
const NOON: MinuteOfDay = hour(12);

impl Default for Preferences {
    fn default() -> Self {
        let theme = nova_theme::Preferences::default();
        Self {
            light_theme: theme.light_theme,
            dark_theme: theme.dark_theme,
            appearance: Appearance::Light,
            light_from: hour(7),
            dark_from: hour(19),
            accent: None,
            increased_contrast: false,
            text_scale: TextScale::NORMAL,
            motion: Motion::Full,
            transparency: Transparency::Auto,
            dock: None,
            dock_size: DockSize::NORMAL,
            has_buttons_on_right: false,
            reads_aloud: false,
            lock_after: Some(10),
            sleep_after: Some(15),
            time_zone: TimeZone::INITIAL,
            zoom: 100,
            energy: Energy::Balanced,
        }
    }
}

impl Preferences {
    /// Se la trasparenza dipende da quanto è veloce il computer. Il profilo Efficiency la evita comunque.
    #[must_use]
    pub fn measures_transparency(&self) -> bool {
        self.transparency == Transparency::Auto && self.energy != Energy::Efficiency
    }

    /// Controlla che si possano applicare, a qualsiasi ora: temi esistenti e leggibili, orari diversi.
    pub fn check(&self) -> Result<(), ThemeError> {
        if self.light_from == self.dark_from {
            return Err(ThemeError::EmptySchedule);
        }
        for automatic in [false, true] {
            self.theme(automatic).resolve(themes::ALL, NOON)?;
        }
        Ok(())
    }

    /// La parte che riguarda l'aspetto. `automatic` indica se la trasparenza va usata quando decide il sistema.
    #[must_use]
    pub fn theme(&self, automatic: bool) -> nova_theme::Preferences {
        nova_theme::Preferences {
            light_theme: self.light_theme,
            dark_theme: self.dark_theme,
            appearance: match self.appearance {
                Appearance::Light => nova_theme::Appearance::Light,
                Appearance::Dark => nova_theme::Appearance::Dark,
                Appearance::Automatic => nova_theme::Appearance::Automatic {
                    light_from: self.light_from,
                    dark_from: self.dark_from,
                },
            },
            accent: self.accent,
            increased_contrast: self.increased_contrast,
            transparency: self.transparency.is_on(automatic),
            motion: self.motion,
            text_scale: self.text_scale,
            dock: self.dock,
            dock_size: self.dock_size,
        }
    }
}
