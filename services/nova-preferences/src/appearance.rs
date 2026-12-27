//! Aspetto per i programmi con finestre: solo ciò che serve a disegnare, già scelto tra chiaro e scuro.

use nova_display_protocol::{Appearance, Motion as WindowMotion, ThemeName};
use nova_theme::{
    Color, DockPlacement, DockSize, MinuteOfDay, Mode, Motion, ResolvedTheme, TextScale, Theme,
    ThemeError, themes,
};

use crate::{NOON, Preferences};

impl Preferences {
    /// Tema che vale a quest'ora e descrizione da inviare ai programmi.
    pub fn at(
        &self,
        now: MinuteOfDay,
        automatic: bool,
    ) -> Result<(ResolvedTheme, Appearance), ThemeError> {
        let resolved = self.theme(automatic).resolve(themes::ALL, now)?;
        let Theme { id, mode, .. } = resolved.theme;
        let appearance = Appearance {
            theme: ThemeName::new(id.0).ok_or(ThemeError::UnknownTheme(id))?,
            is_dark: mode == Mode::Dark,
            accent: self.accent.map(|Color { r, g, b, .. }| [r, g, b]),
            increased_contrast: self.increased_contrast,
            motion: match self.motion {
                Motion::Full => WindowMotion::Full,
                Motion::Reduced => WindowMotion::Reduced,
                Motion::Off => WindowMotion::Off,
            },
            text_percent: self.text_scale.percent(),
            is_transparent: self.transparency.is_on(automatic),
            has_side_dock: resolved.dock == DockPlacement::Side,
            dock_percent: resolved.dock_size.percent(),
            is_read_aloud: self.reads_aloud,
            // Lo aggiunge chi conosce la data.
            utc_quarters: 0,
        };
        Ok((resolved, appearance))
    }
}

/// Tema con cui un programma disegna. Se non ha quello scelto, perché è più vecchio del sistema, usa quello
/// iniziale chiaro o scuro. `None` se l'aspetto non si può applicare.
#[must_use]
pub fn resolve(appearance: &Appearance) -> Option<ResolvedTheme> {
    let mode = if appearance.is_dark {
        Mode::Dark
    } else {
        Mode::Light
    };
    let mut preferences = nova_theme::Preferences {
        appearance: match mode {
            Mode::Light => nova_theme::Appearance::Light,
            Mode::Dark => nova_theme::Appearance::Dark,
        },
        accent: appearance.accent.map(|[r, g, b]| Color::rgb(r, g, b)),
        increased_contrast: appearance.increased_contrast,
        transparency: appearance.is_transparent,
        motion: match appearance.motion {
            WindowMotion::Full => Motion::Full,
            WindowMotion::Reduced => Motion::Reduced,
            WindowMotion::Off => Motion::Off,
        },
        text_scale: TextScale::from_percent(appearance.text_percent)?,
        dock: Some(if appearance.has_side_dock {
            DockPlacement::Side
        } else {
            DockPlacement::Bottom
        }),
        dock_size: DockSize::from_percent(appearance.dock_percent)?,
        ..nova_theme::Preferences::default()
    };
    let known = themes::ALL
        .iter()
        .find(|theme| theme.id.0 == appearance.theme.as_str() && theme.mode == mode);
    if let Some(theme) = known {
        match mode {
            Mode::Light => preferences.light_theme = theme.id,
            Mode::Dark => preferences.dark_theme = theme.id,
        }
    }
    preferences.resolve(themes::ALL, NOON).ok()
}
