use core::fmt;

use crate::{Color, ContrastFailure, DockPlacement, Mode, Motion, ResolvedTheme, Theme, ThemeId};

/// Ora locale in minuti dalla mezzanotte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MinuteOfDay(u16);

impl MinuteOfDay {
    pub const fn new(hour: u8, minute: u8) -> Option<Self> {
        if hour < 24 && minute < 60 {
            Some(Self(hour as u16 * 60 + minute as u16))
        } else {
            None
        }
    }

    pub const fn minutes(self) -> u16 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
    /// Il tema chiaro vale da `light_from` compreso a `dark_from` escluso.
    Automatic {
        light_from: MinuteOfDay,
        dark_from: MinuteOfDay,
    },
}

/// Ingrandimento del testo, dal 100% al 200%.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextScale(u16);

impl TextScale {
    pub const NORMAL: Self = Self(100);

    pub const fn from_percent(percent: u16) -> Option<Self> {
        if percent >= 100 && percent <= 200 {
            Some(Self(percent))
        } else {
            None
        }
    }

    pub const fn percent(self) -> u16 {
        self.0
    }

    pub fn factor(self) -> f32 {
        f32::from(self.0) / 100.0
    }
}

/// Dimensione del dock in percentuale, da 80 a 140.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockSize(u16);

impl DockSize {
    pub const NORMAL: Self = Self(100);
    /// Con la dimensione più piccola ogni elemento resta più grande dell'area minima da toccare.
    pub const MIN: Self = Self(80);
    pub const MAX: Self = Self(140);
    const STEP: u16 = 10;
    /// Passi tra la dimensione minima e la massima.
    pub const STEPS: u16 = (Self::MAX.0 - Self::MIN.0) / Self::STEP;

    pub const fn from_percent(percent: u16) -> Option<Self> {
        if percent >= Self::MIN.0 && percent <= Self::MAX.0 {
            Some(Self(percent))
        } else {
            None
        }
    }

    pub const fn percent(self) -> u16 {
        self.0
    }

    pub fn factor(self) -> f32 {
        f32::from(self.0) / 100.0
    }

    /// Posizione su un cursore, da zero a uno.
    pub fn position(self) -> f32 {
        f32::from(self.0 - Self::MIN.0) / f32::from(Self::MAX.0 - Self::MIN.0)
    }

    /// Dimensione indicata da un cursore, a passi del 10%.
    pub fn at(position: f32) -> Self {
        let step = (position.clamp(0.0, 1.0) * f32::from(Self::STEPS) + 0.5) as u16;
        Self(Self::MIN.0 + step * Self::STEP)
    }
}

/// Scelte dell'utente. Le impostazioni di accessibilità prevalgono sul tema.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    pub light_theme: ThemeId,
    pub dark_theme: ThemeId,
    pub appearance: Appearance,
    pub accent: Option<Color>,
    pub increased_contrast: bool,
    /// Spenta finché non si sa se il computer la regge: la decisione spetta a chi applica
    /// le preferenze.
    pub transparency: bool,
    pub motion: Motion,
    pub text_scale: TextScale,
    /// `None` segue il suggerimento del tema.
    pub dock: Option<DockPlacement>,
    pub dock_size: DockSize,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            light_theme: crate::themes::PURE.id,
            dark_theme: crate::themes::COSMIC.id,
            appearance: Appearance::Light,
            accent: None,
            increased_contrast: false,
            transparency: false,
            motion: Motion::Full,
            text_scale: TextScale::NORMAL,
            dock: None,
            dock_size: DockSize::NORMAL,
        }
    }
}

/// Motivo per cui le preferenze non si possono applicare.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ThemeError {
    UnknownTheme(ThemeId),
    WrongMode {
        theme: ThemeId,
        expected: Mode,
    },
    /// Inizio del tema chiaro e di quello scuro coincidono.
    EmptySchedule,
    InsufficientContrast(ContrastFailure),
}

impl fmt::Display for ThemeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTheme(id) => write!(formatter, "tema sconosciuto: {}", id.0),
            Self::WrongMode { theme, expected } => {
                let mode = match expected {
                    Mode::Light => "chiaro",
                    Mode::Dark => "scuro",
                };
                write!(formatter, "il tema {} non è {mode}", theme.0)
            }
            Self::EmptySchedule => formatter.write_str("gli orari chiaro e scuro coincidono"),
            Self::InsufficientContrast(failure) => failure.fmt(formatter),
        }
    }
}

impl core::error::Error for ThemeError {}

impl Preferences {
    fn active_mode(&self, now: MinuteOfDay) -> Result<Mode, ThemeError> {
        let is_light = match self.appearance {
            Appearance::Light => true,
            Appearance::Dark => false,
            Appearance::Automatic {
                light_from,
                dark_from,
            } => {
                if light_from == dark_from {
                    return Err(ThemeError::EmptySchedule);
                }
                if light_from < dark_from {
                    now >= light_from && now < dark_from
                } else {
                    now >= light_from || now < dark_from
                }
            }
        };
        Ok(if is_light { Mode::Light } else { Mode::Dark })
    }

    /// Applica le preferenze ai temi disponibili e verifica il risultato.
    ///
    /// Entrambi i temi scelti vengono controllati, anche quello non attivo: un errore
    /// deve emergere al momento della scelta e non al passaggio automatico.
    pub fn resolve(&self, themes: &[Theme], now: MinuteOfDay) -> Result<ResolvedTheme, ThemeError> {
        let light = self.prepare(themes, self.light_theme, Mode::Light)?;
        let dark = self.prepare(themes, self.dark_theme, Mode::Dark)?;
        Ok(match self.active_mode(now)? {
            Mode::Light => light,
            Mode::Dark => dark,
        })
    }

    fn prepare(
        &self,
        themes: &[Theme],
        id: ThemeId,
        expected: Mode,
    ) -> Result<ResolvedTheme, ThemeError> {
        let mut theme = *themes
            .iter()
            .find(|theme| theme.id == id)
            .ok_or(ThemeError::UnknownTheme(id))?;
        if theme.mode != expected {
            return Err(ThemeError::WrongMode {
                theme: id,
                expected,
            });
        }
        if let Some(accent) = self.accent {
            theme.colors.accent = Color { a: 255, ..accent };
            theme.colors.accent_on = theme.colors.accent.readable_foreground();
        }
        if self.increased_contrast {
            let strongest = match theme.mode {
                Mode::Light => Color::BLACK,
                Mode::Dark => Color::WHITE,
            };
            theme.colors.text_secondary = theme.colors.text;
            theme.colors.text = strongest;
            theme.colors.control_border = strongest;
            theme.colors.border = strongest;
            theme.glow = 0.0;
        }
        theme.dock_radius *= self.dock_size.factor();
        if self.increased_contrast || !self.transparency {
            theme.materials = theme.materials.solid();
        }
        let resolved = ResolvedTheme {
            theme,
            dock: self.dock.unwrap_or(theme.suggested_dock),
            dock_size: self.dock_size,
            motion: self.motion,
            text_scale: self.text_scale,
            increased_contrast: self.increased_contrast,
        };
        crate::contrast::verify(&resolved).map_err(ThemeError::InsufficientContrast)?;
        Ok(resolved)
    }
}
