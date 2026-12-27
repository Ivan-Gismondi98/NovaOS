//! Temi di NOVA OS: token tipizzati, preferenze di aspetto e cambio di tema.
//!
//! I valori vengono dai file JSON in `docs/design/design-system/`. Il crate non disegna
//! nulla e non dipende da librerie grafiche, così può servire a shell e applicazioni.
#![no_std]

mod color;
mod contrast;
mod generated;
mod manager;
mod motion;
mod preferences;
mod theme;

#[cfg(test)]
mod tests;

pub use color::Color;
pub use contrast::ContrastFailure;
pub use generated::{base, themes};
pub use manager::{Change, ThemeManager};
pub use motion::{CubicBezier, Effect, Milliseconds, Motion};
pub use preferences::{Appearance, DockSize, MinuteOfDay, Preferences, TextScale, ThemeError};
pub use theme::{
    Colors, DockPlacement, FolderColors, Materials, Mode, QuickTile, ResolvedTheme,
    RunningIndicator, Shadow, Shadows, TextStyle, Theme, ThemeId,
};
