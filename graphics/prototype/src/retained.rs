//! Conserva l'ultimo fotogramma e ridisegna solo la zona cambiata.

use nova_renderer::blur;
use nova_ui_core::{Command, Point, Rect, Scene, TextMeasurer};
use tiny_skia::Pixmap;

use crate::engine::{Area, Engine, Target};
use crate::icons::IconStore;

/// Oltre questa distanza, in deviazioni standard, la sfocatura non porta più colore: tre medie
/// mobili hanno un'estensione finita, poco maggiore di tre.
const BLUR_REACH: f32 = 3.2;
/// Margine per lettere e contorni che escono di poco dal proprio rettangolo.
const OVERHANG: f32 = 4.0;

pub struct Retained {
    background: Pixmap,
    frame: Pixmap,
    scene: Option<Scene>,
    scale: f32,
}

impl Retained {
    pub fn new(background: Pixmap, scale: f32) -> Self {
        Self {
            frame: background.clone(),
            background,
            scene: None,
            scale,
        }
    }

    pub fn frame(&self) -> &Pixmap {
        &self.frame
    }

    /// Porta il fotogramma alla nuova scena e restituisce le zone cambiate.
    pub fn update(
        &mut self,
        scene: Scene,
        engine: &mut dyn Engine,
        icons: &mut IconStore,
    ) -> Result<Vec<Area>, String> {
        let screen = Area {
            x: 0,
            y: 0,
            width: self.frame.width(),
            height: self.frame.height(),
        };
        let glass = self.glass(&scene, screen);
        let changed = match &self.scene {
            None => vec![screen],
            Some(previous) => changed_bounds(previous, &scene, engine)
                .into_iter()
                .filter_map(|rect| Area::covering(rect, self.scale, screen))
                .collect(),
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
            let mut part = crop(&self.background, needed)?;
            let target = Target {
                frame: &mut part,
                scale: self.scale,
                origin: (needed.x, needed.y),
            };
            engine.render(&scene, target, icons)?;
            copy(&part, (needed.x, needed.y), &mut self.frame, *area);
        }
        self.scene = Some(scene);
        Ok(damage)
    }

    /// Zone di vetro con la portata della sfocatura, dal basso verso l'alto.
    fn glass(&self, scene: &Scene, screen: Area) -> Vec<(Area, u32)> {
        let glass = scene.commands.iter().filter_map(|command| match command {
            Command::Backdrop { rect, blur, .. } => {
                let area = Area::covering(*rect, self.scale, screen)?;
                let reach = blur * self.scale * BLUR_REACH + 2.0 * blur::GRID as f32;
                Some((area, reach.ceil() as u32))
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

fn crop(source: &Pixmap, area: Area) -> Result<Pixmap, String> {
    let mut part = Pixmap::new(area.width, area.height).ok_or("zona da ridisegnare non valida")?;
    let stride = area.width as usize * 4;
    for (row, target) in part.data_mut().chunks_exact_mut(stride).enumerate() {
        let start = ((area.y as usize + row) * source.width() as usize + area.x as usize) * 4;
        target.copy_from_slice(&source.data()[start..start + stride]);
    }
    Ok(part)
}

/// Copia `area` dello schermo da `part`, che inizia in `origin`.
fn copy(part: &Pixmap, origin: (u32, u32), frame: &mut Pixmap, area: Area) {
    let length = area.width as usize * 4;
    let offset = |pixmap: &Pixmap, x: u32, y: u32| (y * pixmap.width() + x) as usize * 4;
    for y in area.y..area.bottom() {
        let from = offset(part, area.x - origin.0, y - origin.1);
        let to = offset(frame, area.x, y);
        frame.data_mut()[to..to + length].copy_from_slice(&part.data()[from..from + length]);
    }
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
