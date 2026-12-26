use core::fmt;

use crate::{Color, ResolvedTheme, ThemeId};

/// Coppia di colori sotto la soglia di leggibilità.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContrastFailure {
    pub theme: ThemeId,
    pub foreground: &'static str,
    pub background: &'static str,
    pub ratio: f32,
    pub minimum: f32,
}

impl fmt::Display for ContrastFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}: contrasto di {} su {} pari a {:.2}:1, minimo {}:1",
            self.theme.0, self.foreground, self.background, self.ratio, self.minimum
        )
    }
}

/// Applica le stesse regole di `scripts/design/verifica_token.py`, più severe per il
/// testo quando l'utente chiede un contrasto elevato.
pub(crate) fn verify(resolved: &ResolvedTheme) -> Result<(), ContrastFailure> {
    let theme = &resolved.theme;
    let colors = &theme.colors;
    let text = if resolved.increased_contrast {
        7.0
    } else {
        4.5
    };
    let glass =
        |color: Color, opacity: f32| color.with_opacity(opacity).over(theme.contrast_backdrop);
    let window = glass(colors.surface, theme.materials.window);
    let tint = |color: Color, below: Color| color.with_opacity(theme.materials.tint).over(below);
    let surfaces = [
        colors.surface,
        window,
        // Titolo e barra laterale sono velature sopra alla finestra.
        tint(colors.titlebar, colors.surface),
        tint(colors.titlebar, window),
        tint(colors.sidebar, colors.surface),
        tint(colors.sidebar, window),
        colors.panel,
        glass(colors.panel, theme.materials.panel),
        // Colori che l'utente può dare a un pannello in Edit Mode.
        glass(colors.sidebar, theme.materials.panel),
    ];
    let bars = [colors.bar, glass(colors.bar, theme.materials.bar)];
    let raised = [colors.surface_raised];
    let field = [colors.field];

    let rules: [(&'static str, Color, &'static str, &[Color], f32); 15] = [
        ("text", colors.text, "surface", &surfaces, text),
        (
            "text_secondary",
            colors.text_secondary,
            "surface",
            &surfaces,
            text,
        ),
        ("link", colors.link, "surface", &surfaces, 4.5),
        ("success", colors.success, "surface", &surfaces, 4.5),
        ("warning", colors.warning, "surface", &surfaces, 4.5),
        ("danger", colors.danger, "surface", &surfaces, 4.5),
        (
            "control_border",
            colors.control_border,
            "surface",
            &surfaces,
            3.0,
        ),
        ("text", colors.text, "surface_raised", &raised, text),
        (
            "text_secondary",
            colors.text_secondary,
            "surface_raised",
            &raised,
            text,
        ),
        ("success", colors.success, "surface_raised", &raised, 4.5),
        ("text", colors.text, "field", &field, text),
        (
            "text_secondary",
            colors.text_secondary,
            "field",
            &field,
            text,
        ),
        ("text", colors.text, "selection", &[colors.selection], text),
        ("text", colors.text, "bar", &bars, text),
        (
            "accent_on",
            colors.accent_on,
            "accent",
            &[colors.accent],
            4.5,
        ),
    ];
    for (foreground, front, background, backs, minimum) in rules {
        for back in backs {
            let ratio = front.contrast(*back);
            if ratio < minimum {
                return Err(ContrastFailure {
                    theme: theme.id,
                    foreground,
                    background,
                    ratio,
                    minimum,
                });
            }
        }
    }
    Ok(())
}
