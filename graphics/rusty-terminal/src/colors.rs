//! Colori scelti dai programmi, leggibili sullo sfondo della finestra.

use nova_terminal_screen::{Attributes, Color as Chosen, Style};
use nova_ui::theme::{Color, Mode, ResolvedTheme};

/// I 16 colori che dipendono dal tema: nero, rosso, verde, giallo, blu, viola, azzurro e bianco, poi gli stessi più
/// accesi. Su fondo chiaro anche il bianco e il giallo sono abbastanza scuri da leggersi.
const LIGHT: [u32; 16] = [
    0x1c_2333, 0xb4_2318, 0x1b_6e3c, 0x8a_5a00, 0x1d_4fd7, 0x8b_2fb0, 0x0b_6b7a, 0x5b_6478,
    0x3d_4658, 0xc9_2a1d, 0x1f_7a43, 0x94_6200, 0x2b_5fe8, 0x9a_3cc0, 0x0f_7486, 0x4a_5366,
];
const DARK: [u32; 16] = [
    0x7c_879c, 0xff_7b72, 0x5b_d98a, 0xf0_c05a, 0x7a_a8ff, 0xd8_9bff, 0x5c_d5e6, 0xd5_dcea,
    0x9a_a5ba, 0xff_9a93, 0x86_e8a8, 0xff_d680, 0x9d_bfff, 0xe5_b8ff, 0x8a_e6f2, 0xff_ffff,
];

/// Testo e sfondo di una cella. Lo sfondo manca se è quello della finestra.
pub(crate) struct Resolved {
    pub(crate) text: Color,
    pub(crate) background: Option<Color>,
}

fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color { r, g, b, a: 255 }
}

fn choose(color: Chosen, theme: &ResolvedTheme) -> Option<Color> {
    let palette = match theme.theme.mode {
        Mode::Light => &LIGHT,
        Mode::Dark => &DARK,
    };
    if let Some(color) = color.fixed() {
        return Some(rgb(color));
    }
    match color {
        Chosen::Numbered(number) => {
            let [_, color @ ..] = palette.get(usize::from(number))?.to_be_bytes();
            Some(rgb(color))
        }
        _ => None,
    }
}

/// La superficie può essere trasparente: come colore del testo non si leggerebbe.
pub(crate) fn opaque(color: Color) -> Color {
    Color { a: 255, ..color }
}

pub(crate) fn resolve(style: Style, is_reversed: bool, theme: &ResolvedTheme) -> Resolved {
    let colors = &theme.theme.colors;
    let text = choose(style.text, theme).unwrap_or(colors.text);
    let background = choose(style.background, theme);
    let is_reversed = is_reversed != style.attributes.has(Attributes::REVERSE);
    let (mut text, background) = if is_reversed {
        let surface = opaque(colors.surface);
        (background.unwrap_or(surface), Some(text))
    } else {
        (text, background)
    };
    if style.attributes.has(Attributes::FAINT) {
        text = text.with_opacity(0.65);
    }
    Resolved { text, background }
}
