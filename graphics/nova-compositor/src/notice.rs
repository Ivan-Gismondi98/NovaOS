//! Avviso del sistema sopra alle finestre, con cui l'utente vede che un programma sta leggendo lo schermo.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use nova_renderer::VelloEngine;
use nova_theme::{ResolvedTheme, TextStyle, base};
use nova_ui_core::{Command, Paint, Point, Rect, Scene, TextMeasurer, fit};

use crate::Zone;
use crate::frame::draw;

/// Larghezza massima, in punti.
const WIDTH: f32 = 480.0;
/// Diametro del segnale a sinistra del testo, in punti.
const DOT: f32 = 10.0;

/// Avviso già disegnato, in alto al centro.
#[derive(Debug)]
pub(crate) struct Notice {
    pub(crate) text: String,
    pub(crate) zone: Zone,
    /// Rosso, verde, blu e opacità, premoltiplicati.
    pub(crate) pixels: Vec<u8>,
}

impl Notice {
    /// `width` è quella dello schermo, in pixel.
    pub(crate) fn new(
        text: &str,
        width: i32,
        scale: f32,
        theme: &ResolvedTheme,
        painter: &mut VelloEngine,
    ) -> Result<Self, String> {
        let colors = theme.theme.colors;
        let style = theme.text(base::TYPE_LABEL);
        let style = TextStyle {
            size: style.size * scale,
            line_height: style.line_height * scale,
            ..style
        };
        let [padding, margin, dot] = [base::SPACE_3, base::SPACE_2, DOT].map(|side| side * scale);
        let before = 2.0 * padding + dot;
        let most = (WIDTH * scale).min(width as f32) - before - padding;
        let shown = fit(painter, text, style, most);
        let right = libm::ceilf(before + painter.width(&shown, style) + padding);
        let bottom = libm::ceilf(style.line_height + 2.0 * padding);
        let rect = Rect::new(0.0, 0.0, right, bottom);
        let line = libm::roundf(scale).max(1.0);
        let commands = vec![
            Command::Fill {
                rect,
                radius: bottom / 2.0,
                paint: Paint::Solid(colors.surface),
            },
            Command::Stroke {
                rect,
                radius: bottom / 2.0,
                width: line,
                color: colors.border,
            },
            Command::Line {
                from: Point {
                    x: padding + dot / 2.0,
                    y: bottom / 2.0,
                },
                to: Point {
                    x: padding + dot / 2.0,
                    y: bottom / 2.0,
                },
                width: dot,
                color: colors.danger,
            },
            Command::Text {
                text: shown,
                x: before,
                y: padding,
                style,
                color: colors.text,
            },
        ];
        let zone = Zone::new(0, 0, right as i32, bottom as i32);
        let pixels = draw(painter, &Scene { commands }, zone, 1.0)?;
        Ok(Self {
            text: text.into(),
            zone: zone.moved((width - zone.width()) / 2, margin as i32),
            pixels,
        })
    }
}
