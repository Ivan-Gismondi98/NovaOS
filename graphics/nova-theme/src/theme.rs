use crate::{Color, DockSize, Motion, TextScale};

/// Identificatore stabile, salvato nelle preferenze dell'utente.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ThemeId(pub &'static str);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

/// Posizione del dock: sullo schermo ce n'è sempre uno solo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockPlacement {
    Bottom,
    Side,
}

/// Segno sotto le applicazioni aperte nel dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunningIndicator {
    Dot,
    Line,
}

/// Presentazione degli interruttori nei Controlli Rapidi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickTile {
    TileOutside,
    CircleOutside,
    TileInside,
}

/// Colori semantici: i componenti usano questi ruoli e non conoscono il tema attivo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub bar: Color,
    /// Corpo delle finestre.
    pub surface: Color,
    /// Velature sopra al corpo della finestra, con opacità [`Materials::tint`].
    pub titlebar: Color,
    pub sidebar: Color,
    /// Pannelli, menu e dock.
    pub panel: Color,
    pub surface_raised: Color,
    pub field: Color,
    pub selection: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub link: Color,
    pub accent: Color,
    pub accent_on: Color,
    pub accent_alt: Color,
    pub control_border: Color,
    pub border: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FolderColors {
    pub top: Color,
    pub bottom: Color,
    pub tab: Color,
}

/// Opacità delle superfici sopra lo sfondo; 1 equivale al materiale solido.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Materials {
    pub window: f32,
    pub panel: f32,
    pub bar: f32,
    /// Velatura di titolo e barra laterale; non dipende dallo sfondo e resta anche con i
    /// materiali solidi.
    pub tint: f32,
}

impl Materials {
    /// Stessi colori, senza lasciare intravedere lo sfondo.
    pub const fn solid(self) -> Self {
        Self {
            window: 1.0,
            panel: 1.0,
            bar: 1.0,
            tint: self.tint,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub color: Color,
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadows {
    pub window: Shadow,
    pub panel: Shadow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub family: &'static [&'static str],
    pub size: f32,
    pub line_height: f32,
    pub weight: u16,
}

/// Tema così com'è definito dai token, prima delle preferenze dell'utente.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub id: ThemeId,
    pub name: &'static str,
    pub mode: Mode,
    pub suggested_dock: DockPlacement,
    pub running_indicator: RunningIndicator,
    pub quick_tile: QuickTile,
    pub colors: Colors,
    pub folder: FolderColors,
    pub materials: Materials,
    pub shadows: Shadows,
    pub dock_radius: f32,
    /// Intensità del bagliore su logo, dock e controlli attivi.
    pub glow: f32,
    /// Colore sfavorevole dietro al vetro, usato per verificare il contrasto.
    pub contrast_backdrop: Color,
}

/// Tema pronto per essere disegnato, con le preferenze già applicate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedTheme {
    pub theme: Theme,
    pub dock: DockPlacement,
    pub dock_size: DockSize,
    pub motion: Motion,
    pub text_scale: TextScale,
    pub increased_contrast: bool,
}

impl ResolvedTheme {
    /// Stile di testo ingrandito secondo le preferenze.
    pub fn text(&self, style: TextStyle) -> TextStyle {
        let factor = self.text_scale.factor();
        TextStyle {
            size: style.size * factor,
            line_height: style.line_height * factor,
            ..style
        }
    }
}
