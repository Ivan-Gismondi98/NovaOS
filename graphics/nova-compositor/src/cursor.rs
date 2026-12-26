//! Puntatore del mouse. Le forme sono del sistema: un programma può solo sceglierne una.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use nova_display_protocol::{Cursor, Scale};
use nova_renderer::VelloEngine;
use nova_theme::Color;
use nova_ui_core::{Command, Point, Rect, Scene};

use crate::Zone;
use crate::frame::draw;

/// Lato dell'immagine, in pixel: quello che le schede grafiche accettano.
pub const CURSOR_SIDE: u32 = 64;
/// Lato del disegno, in punti.
const SIDE: f32 = 24.0;
/// Bianco con il bordo nero: si distingue su qualunque sfondo, quindi non dipende dal tema.
const INSIDE: Color = Color::rgb(255, 255, 255);
const OUTLINE: Color = Color::rgb(16, 18, 24);
const FORBIDDEN: Color = Color::rgb(214, 40, 48);
/// Spessore del bordo, in punti.
const BORDER: f32 = 1.25;

/// Immagine di un puntatore, in un quadrato di lato [`CURSOR_SIDE`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorImage {
    /// Rosso, verde, blu e opacità, premoltiplicati.
    pub pixels: Vec<u8>,
    /// Punto dell'immagine che indica, in pixel.
    pub spot: (u32, u32),
}

/// Parte di una forma, in punti.
enum Part {
    Polygon(Vec<(f32, f32)>),
    Line((f32, f32), (f32, f32), f32),
}

/// Disegna un puntatore. `None` se è nascosto.
pub fn draw_cursor(
    cursor: Cursor,
    scale: Scale,
    painter: &mut VelloEngine,
) -> Result<Option<CursorImage>, String> {
    let Some((spot, commands)) = shape(cursor) else {
        return Ok(None);
    };
    let scale = (f32::from(scale.percent()) / 100.0).min(CURSOR_SIDE as f32 / SIDE);
    let side = CURSOR_SIDE.cast_signed();
    let pixels = draw(
        painter,
        &Scene { commands },
        Zone::new(0, 0, side, side),
        scale,
    )?;
    let pixel = |value: f32| (value * scale) as u32;
    Ok(Some(CursorImage {
        pixels,
        spot: (pixel(spot.0), pixel(spot.1)),
    }))
}

/// Punto che indica e disegno, in punti.
fn shape(cursor: Cursor) -> Option<((f32, f32), Vec<Command>)> {
    let middle = (SIDE / 2.0, SIDE / 2.0);
    let commands = match cursor {
        Cursor::Hidden => return None,
        Cursor::Arrow => {
            let points = [
                (2.0, 2.0),
                (2.0, 18.5),
                (5.9, 15.0),
                (8.4, 20.8),
                (11.2, 19.6),
                (8.7, 13.9),
                (13.8, 13.6),
            ];
            return Some(((2.0, 2.0), outlined(&[Part::Polygon(points.into())])));
        }
        // Le linee passano per il centro dei pixel: a grandezza naturale restano nitide.
        Cursor::Text => {
            let parts = [
                Part::Line((12.5, 4.5), (12.5, 19.5), 1.0),
                Part::Line((10.0, 4.5), (15.0, 4.5), 1.0),
                Part::Line((10.0, 19.5), (15.0, 19.5), 1.0),
            ];
            return Some(((12.5, 12.5), outlined(&parts)));
        }
        Cursor::Hand => {
            let mut commands = outlined(&[
                // Indice, medio, anulare, mignolo e pollice.
                Part::Line((9.0, 3.8), (9.0, 14.0), 3.0),
                Part::Line((12.2, 9.4), (12.2, 14.0), 3.0),
                Part::Line((15.4, 10.2), (15.4, 14.0), 3.0),
                Part::Line((18.3, 11.4), (18.3, 15.5), 2.6),
                Part::Line((5.2, 12.6), (8.6, 17.0), 2.8),
                Part::Polygon(vec![
                    (7.5, 12.5),
                    (19.6, 12.5),
                    (19.6, 16.5),
                    (17.6, 21.5),
                    (10.4, 21.5),
                    (6.8, 17.2),
                ]),
            ]);
            // Le dita chiuse si distinguono solo per il contorno.
            for x in [10.7, 13.9, 17.0] {
                commands.push(line((x, 11.0), (x, 14.6), 0.7, OUTLINE));
            }
            return Some(((9.0, 2.5), commands));
        }
        Cursor::Wait => {
            let ring = |inset: f32, share, width, color| Command::Ring {
                rect: Rect::new(0.0, 0.0, SIDE, SIDE).inset(inset),
                share,
                width,
                color,
            };
            vec![
                ring(3.0, 1.0, 3.0 + 2.0 * BORDER, OUTLINE),
                ring(3.0 + BORDER, 1.0, 3.0, Color::rgb(120, 126, 140)),
                ring(3.0 + BORDER, 0.3, 3.0, INSIDE),
            ]
        }
        Cursor::Forbidden => {
            let ring = |inset: f32, width, color| Command::Ring {
                rect: Rect::new(0.0, 0.0, SIDE, SIDE).inset(inset),
                share: 1.0,
                width,
                color,
            };
            let (from, to) = ((7.2, 7.2), (16.8, 16.8));
            vec![
                ring(3.0, 2.6 + 2.0 * BORDER, INSIDE),
                line(from, to, 2.6 + 2.0 * BORDER, INSIDE),
                ring(3.0 + BORDER, 2.6, FORBIDDEN),
                line(from, to, 2.6, FORBIDDEN),
            ]
        }
        Cursor::ResizeHorizontal => double_arrow((1.0, 0.0)),
        Cursor::ResizeVertical => double_arrow((0.0, 1.0)),
        Cursor::ResizeFalling => double_arrow((DIAGONAL, DIAGONAL)),
        Cursor::ResizeRising => double_arrow((DIAGONAL, -DIAGONAL)),
    };
    Some((middle, commands))
}

/// Seno e coseno di 45 gradi.
const DIAGONAL: f32 = core::f32::consts::FRAC_1_SQRT_2;

/// Doppia freccia lungo una direzione di lunghezza 1.
fn double_arrow((x, y): (f32, f32)) -> Vec<Command> {
    let middle = SIDE / 2.0;
    let at = |along: f32, across: f32| {
        (
            middle + along * x - across * y,
            middle + along * y + across * x,
        )
    };
    let head = |side: f32| {
        Part::Polygon(vec![
            at(9.5 * side, 0.0),
            at(5.0 * side, 4.2),
            at(5.0 * side, -4.2),
        ])
    };
    outlined(&[
        Part::Line(at(-5.0, 0.0), at(5.0, 0.0), 2.0),
        head(1.0),
        head(-1.0),
    ])
}

/// Prima il bordo di ogni parte, poi l'interno: insieme sembrano una forma sola.
fn outlined(parts: &[Part]) -> Vec<Command> {
    let mut commands = Vec::new();
    for part in parts {
        match part {
            Part::Line(from, to, width) => {
                commands.push(line(*from, *to, width + 2.0 * BORDER, OUTLINE));
            }
            Part::Polygon(points) => {
                commands.push(polygon(points, OUTLINE));
                let next = points.iter().cycle().skip(1);
                for (from, to) in points.iter().zip(next) {
                    commands.push(line(*from, *to, 2.0 * BORDER, OUTLINE));
                }
            }
        }
    }
    commands.extend(parts.iter().map(|part| match part {
        Part::Line(from, to, width) => line(*from, *to, *width, INSIDE),
        Part::Polygon(points) => polygon(points, INSIDE),
    }));
    commands
}

fn line(from: (f32, f32), to: (f32, f32), width: f32, color: Color) -> Command {
    let point = |(x, y)| Point { x, y };
    Command::Line {
        from: point(from),
        to: point(to),
        width,
        color,
    }
}

fn polygon(points: &[(f32, f32)], color: Color) -> Command {
    let point = |(x, y): &(f32, f32)| Point { x: *x, y: *y };
    Command::Polygon {
        points: points.iter().map(point).collect(),
        color,
    }
}
