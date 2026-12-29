//! Conserva l'ultimo fotogramma e ridisegna solo la zona cambiata.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use nova_theme::Color;
use nova_ui_core::{Command, Point, Rect, Scene, TextMeasurer};

use crate::{Area, Icons, Renderer, Target, blur};

/// Oltre questa distanza, in deviazioni standard, la sfocatura non porta più colore: tre medie
/// mobili hanno un'estensione finita, poco maggiore di tre.
const BLUR_REACH: f32 = 3.2;
/// Margine per lettere e contorni che escono di poco dal proprio rettangolo.
const OVERHANG: f32 = 4.0;

/// Ciò che sta sotto alla scena.
#[derive(Clone, Debug)]
pub enum Background {
    /// Tinta unita. Se non è opaca lascia intravedere ciò che sta dietro alla superficie.
    Color(Color),
    /// Lascia vedere ciò che sta dietro alla superficie.
    Clear,
    /// Pixel di tutto il fotogramma: rosso, verde, blu e opacità, premoltiplicati.
    Image(Vec<u8>),
}

#[derive(Debug)]
pub struct Retained {
    background: Background,
    frame: Vec<u8>,
    width: u32,
    height: u32,
    scene: Option<Scene>,
    scale: f32,
}

impl Retained {
    /// # Panics
    ///
    /// Se l'immagine di sfondo non ha le dimensioni indicate.
    pub fn new(background: Background, width: u32, height: u32, scale: f32) -> Self {
        let length = width as usize * height as usize * 4;
        let frame = match &background {
            Background::Image(data) => data.clone(),
            Background::Color(_) | Background::Clear => vec![0; length],
        };
        assert!(frame.len() == length, "sfondo di dimensioni diverse");
        Self {
            background,
            frame,
            width,
            height,
            scene: None,
            scale,
        }
    }

    /// Libera i pixel. Al prossimo cambiamento si ridisegna tutto, e fino ad allora il fotogramma è vuoto.
    pub fn release(&mut self) {
        self.frame = Vec::new();
    }

    /// Pixel del fotogramma: rosso, verde, blu e opacità, premoltiplicati.
    pub fn frame(&self) -> &[u8] {
        &self.frame
    }

    /// Parte di una riga del fotogramma. Vuota se esce dai suoi limiti.
    pub fn row(&self, x: u32, y: u32, width: u32) -> &[u8] {
        let start = (y as usize * self.width as usize + x as usize) * 4;
        self.frame
            .get(start..start + width as usize * 4)
            .unwrap_or_default()
    }

    /// Porta il fotogramma alla nuova scena e restituisce le zone cambiate.
    pub fn update(
        &mut self,
        scene: Scene,
        renderer: &mut dyn Renderer,
        icons: &mut dyn Icons,
    ) -> Result<Vec<Area>, String> {
        let screen = Area {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        };
        let glass = self.glass(&scene, screen);
        let changed = match &self.scene {
            None => vec![screen],
            Some(previous) => changed_bounds(previous, &scene, renderer)
                .into_iter()
                .filter_map(|rect| Area::covering(rect, self.scale, screen))
                .collect(),
        };
        let changed = if self.frame.is_empty() && !changed.is_empty() {
            self.frame = vec![0; offset(self.width, 0, self.height)];
            vec![screen]
        } else {
            changed
        };
        let mut damage: Vec<Area> = Vec::new();
        for area in changed {
            let mut area = spread_through_glass(area, &glass, screen);
            // Le zone che si toccano si uniscono, così nessun pixel si disegna due volte.
            while let Some(index) = damage
                .iter()
                .position(|other| area.intersection(*other).is_some())
            {
                area = area.union(damage.swap_remove(index));
            }
            damage.push(area);
        }
        for area in &damage {
            let needed = needed_by_glass(*area, &glass, screen);
            let mut part = self.crop(needed);
            let target = Target {
                data: &mut part,
                width: needed.width,
                height: needed.height,
                scale: self.scale,
                origin: (needed.x, needed.y),
            };
            renderer.render(&scene, target, icons)?;
            self.copy(&part, needed, *area);
        }
        self.scene = Some(scene);
        Ok(damage)
    }

    /// Lo sfondo di una zona.
    fn crop(&self, area: Area) -> Vec<u8> {
        match &self.background {
            Background::Color(color) => {
                let Color { r, g, b, a } = *color;
                let scaled = |value: u8| ((u16::from(value) * u16::from(a) + 127) / 255) as u8;
                let pixel = [scaled(r), scaled(g), scaled(b), a];
                pixel.repeat(area.width as usize * area.height as usize)
            }
            Background::Clear => vec![0; area.width as usize * area.height as usize * 4],
            Background::Image(data) => {
                let length = area.width as usize * 4;
                (area.y..area.bottom())
                    .flat_map(|y| {
                        let start = offset(self.width, area.x, y);
                        &data[start..start + length]
                    })
                    .copied()
                    .collect()
            }
        }
    }

    /// Copia nel fotogramma `area`, contenuta in `source`, di cui `part` ha i pixel.
    fn copy(&mut self, part: &[u8], source: Area, area: Area) {
        let length = area.width as usize * 4;
        for y in area.y..area.bottom() {
            let from = offset(source.width, area.x - source.x, y - source.y);
            let to = offset(self.width, area.x, y);
            self.frame[to..to + length].copy_from_slice(&part[from..from + length]);
        }
    }

    /// Zone di vetro con la portata della sfocatura, dal basso verso l'alto.
    fn glass(&self, scene: &Scene, screen: Area) -> Vec<(Area, u32)> {
        let glass = scene.commands.iter().filter_map(|command| match command {
            Command::Backdrop { rect, blur, .. } => {
                let area = Area::covering(*rect, self.scale, screen)?;
                let reach = blur * self.scale * BLUR_REACH + 2.0 * blur::GRID as f32;
                Some((area, libm::ceilf(reach) as u32))
            }
            _ => None,
        });
        glass.collect()
    }
}

/// Una modifica sotto al vetro si vede anche intorno, ma solo dentro allo stesso vetro.
fn spread_through_glass(mut damage: Area, glass: &[(Area, u32)], screen: Area) -> Area {
    for (area, reach) in glass {
        if let Some(visible) = grow(damage, *reach, screen).intersection(*area)
            && damage.intersection(*area).is_some()
        {
            damage = damage.union(visible);
        }
    }
    damage
}

/// Per sfocare una zona servono i pixel vicini, che il vetro prende solo da sotto di sé.
fn needed_by_glass(damage: Area, glass: &[(Area, u32)], screen: Area) -> Area {
    let mut needed = damage;
    for (area, reach) in glass.iter().rev() {
        if let Some(inside) = needed.intersection(*area)
            && let Some(source) = grow(inside, *reach, screen).intersection(*area)
        {
            needed = needed.union(source);
        }
    }
    needed
}

fn grow(area: Area, amount: u32, screen: Area) -> Area {
    let amount = amount.next_multiple_of(blur::GRID as u32);
    let (x, y) = (area.x.saturating_sub(amount), area.y.saturating_sub(amount));
    Area {
        x,
        y,
        width: (area.right() + amount).min(screen.width) - x,
        height: (area.bottom() + amount).min(screen.height) - y,
    }
}

/// Posizione di un pixel in un'immagine larga `width`.
fn offset(width: u32, x: u32, y: u32) -> usize {
    (y as usize * width as usize + x as usize) * 4
}

/// Rettangoli delle operazioni presenti in una sola delle due scene.
fn changed_bounds(previous: &Scene, next: &Scene, measurer: &dyn TextMeasurer) -> Vec<Rect> {
    let (mut old, mut new) = (previous.commands.as_slice(), next.commands.as_slice());
    let mut changed = Vec::new();
    while !old.is_empty() || !new.is_empty() {
        if let (Some(a), Some(b)) = (old.first(), new.first())
            && a == b
        {
            (old, new) = (&old[1..], &new[1..]);
            continue;
        }
        // Salta il minor numero di operazioni che riporta le due scene allo stesso punto.
        let total = old.len() + new.len();
        let (skipped_old, skipped_new) = (1..total)
            .flat_map(|skipped| (0..=skipped).map(move |a| (a, skipped - a)))
            .find(|(a, b)| matches!((old.get(*a), new.get(*b)), (Some(x), Some(y)) if x == y))
            .unwrap_or((old.len(), new.len()));
        let commands = old[..skipped_old].iter().chain(&new[..skipped_new]);
        changed.extend(commands.filter_map(|command| bounds(command, measurer)));
        (old, new) = (&old[skipped_old..], &new[skipped_new..]);
    }
    changed
}

fn bounds(command: &Command, measurer: &dyn TextMeasurer) -> Option<Rect> {
    let rect = match command {
        Command::Shadow { rect, shadow, .. } => {
            let reach = shadow.blur * 1.6 + shadow.spread;
            let moved = shadow.offset_x.abs().max(shadow.offset_y.abs());
            rect.inset(-(reach + moved))
        }
        Command::Backdrop { rect, .. }
        | Command::Fill { rect, .. }
        | Command::Stroke { rect, .. }
        | Command::Icon { rect, .. }
        | Command::ScaledIcon { rect, .. }
        | Command::Image { rect, .. }
        | Command::Cells { rect, .. }
        | Command::Ring { rect, .. }
        | Command::PushClip { rect, .. } => *rect,
        Command::Line { from, to, .. } => {
            let (left, top) = (from.x.min(to.x), from.y.min(to.y));
            Rect::new(left, top, from.x.max(to.x) - left, from.y.max(to.y) - top)
        }
        Command::Polygon { points, .. } => {
            let first = points.first()?;
            let (mut start, mut end) = (*first, *first);
            for point in points {
                start = Point {
                    x: start.x.min(point.x),
                    y: start.y.min(point.y),
                };
                end = Point {
                    x: end.x.max(point.x),
                    y: end.y.max(point.y),
                };
            }
            Rect::new(start.x, start.y, end.x - start.x, end.y - start.y)
        }
        Command::Text {
            text, x, y, style, ..
        } => Rect::new(*x, *y, measurer.width(text, *style), style.line_height),
        Command::CenteredText {
            text, rect, style, ..
        } => {
            let width = measurer.width(text, *style).max(rect.width);
            rect.centered(width, rect.height)
        }
        Command::PopClip => return None,
    };
    Some(rect.inset(-OVERHANG))
}
