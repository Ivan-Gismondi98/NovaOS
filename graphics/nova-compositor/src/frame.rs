//! Cornici delle finestre: ombra, barra del titolo, pulsanti e bordo.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use nova_renderer::{NoIcons, Target, VelloEngine};
use nova_theme::{Color, ResolvedTheme, TextStyle, base};
use nova_ui_core::{Command, Paint, Point, Rect, Scene, fit};
use nova_window_manager::Style;

use crate::Zone;
use crate::blend::PIXEL;
use crate::strip::Strip;

/// Spazio sopra e sotto al titolo, in punti, quando il testo è ingrandito.
const TITLE_PADDING: f32 = 5.0;
/// Lato del disegno di un pulsante, in punti.
const ICON: f32 = 20.0;
/// Oltre questa distanza, in multipli della sfocatura, l'ombra non si vede.
const SHADOW_REACH: f32 = 1.5;

/// Misure delle cornici in un tema, in punti.
pub fn style(theme: &ResolvedTheme) -> Style {
    let text = theme.text(base::TYPE_LABEL).line_height;
    let title = base::SIZE_TITLEBAR.max(text + 2.0 * TITLE_PADDING);
    Style {
        title_height: libm::ceilf(title) as i32,
        button_width: base::SIZE_HIT_TOUCH as i32,
        grip: base::SPACE_2 as i32,
    }
}

/// Tutto ciò da cui dipende il disegno di una cornice. Le misure sono in pixel.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) title: String,
    /// Finestra intera, con la barra del titolo.
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) title_height: i32,
    pub(crate) is_focused: bool,
    /// Copre tutto lo schermo: niente ombra, bordo né angoli arrotondati.
    pub(crate) is_maximized: bool,
}

/// Cornice già disegnata.
#[derive(Debug)]
pub(crate) struct Frame {
    pub(crate) look: Look,
    pub(crate) strips: Vec<Strip>,
    /// Parte coperta del tutto dalla barra del titolo, rispetto alla finestra. Se la barra è trasparente la completa
    /// lo sfondo sfocato.
    pub(crate) opaque: Zone,
    /// Opacità degli angoli inferiori: un quadrato per quello di sinistra. L'altro è simmetrico.
    corner: Vec<u8>,
    pub(crate) radius: i32,
}

/// Misure in pixel che non dipendono dalla finestra.
pub(crate) struct Metrics<'a> {
    pub(crate) theme: &'a ResolvedTheme,
    pub(crate) scale: f32,
}

impl Metrics<'_> {
    fn radius(&self, look: &Look) -> i32 {
        if look.is_maximized {
            return 0;
        }
        let radius = libm::roundf(base::RADIUS_XL * self.scale) as i32;
        radius.min(look.width / 2).min(look.height / 2)
    }

    /// Pixel occupati attorno alla finestra, uguali per ogni lato.
    pub(crate) fn margin(&self, look: &Look) -> i32 {
        if look.is_maximized {
            return 0;
        }
        let shadow = self.shadow(look);
        let moved = shadow.offset_x.abs().max(shadow.offset_y.abs());
        libm::ceilf(shadow.blur * SHADOW_REACH + shadow.spread + moved) as i32 + 1
    }

    fn shadow(&self, look: &Look) -> nova_theme::Shadow {
        let shadows = self.theme.theme.shadows;
        let shadow = if look.is_focused {
            shadows.window
        } else {
            shadows.panel
        };
        nova_theme::Shadow {
            color: shadow.color,
            offset_x: shadow.offset_x * self.scale,
            offset_y: shadow.offset_y * self.scale,
            blur: shadow.blur * self.scale,
            spread: shadow.spread * self.scale,
        }
    }

    fn border(&self) -> f32 {
        let points = if self.theme.increased_contrast {
            2.0
        } else {
            1.0
        };
        libm::roundf(points * self.scale).max(1.0)
    }

    /// Zone della cornice, rispetto alla finestra: sopra, ai lati e sotto al contenuto.
    pub(crate) fn zones(&self, look: &Look) -> Vec<Zone> {
        let top = look.title_height;
        if look.is_maximized {
            return vec![Zone::new(0, 0, look.width, top)];
        }
        let margin = self.margin(look);
        let border = (self.border() as i32).min(look.width / 2);
        let (right, end) = (look.width + margin, look.height + margin);
        // Gli angoli arrotondati stanno tutti nella parte inferiore.
        let bottom = (look.height - self.radius(look).max(border)).max(top);
        [
            Zone::new(-margin, -margin, right, top),
            Zone::new(-margin, top, border, bottom),
            Zone::new(look.width - border, top, right, bottom),
            Zone::new(-margin, bottom, right, end),
        ]
        .into_iter()
        .filter(|zone| zone.height() > 0)
        .collect()
    }

    pub(crate) fn paint(&self, look: Look, painter: &mut VelloEngine) -> Result<Frame, String> {
        let scene = self.scene(&look, painter);
        let margin = self.margin(&look);
        let mut strips = Vec::new();
        for zone in self.zones(&look) {
            let pixels = draw(painter, &scene, zone.moved(margin, margin), 1.0)?;
            strips.push(Strip::new(zone, &pixels));
        }
        let radius = self.radius(&look);
        let side = radius as f32;
        // Un rettangolo più grande, di cui si vede solo un angolo.
        let shape = Scene {
            commands: vec![Command::Fill {
                rect: Rect::new(0.0, -3.0 * side, 4.0 * side, 4.0 * side),
                radius: side,
                paint: Paint::Solid(Color::WHITE),
            }],
        };
        let corner = if radius > 0 {
            draw(painter, &shape, Zone::new(0, 0, radius, radius), 1.0)?
        } else {
            Vec::new()
        };
        Ok(Frame {
            opaque: Zone::new(radius, 0, look.width - radius, look.title_height),
            strips,
            corner: corner.into_iter().skip(3).step_by(PIXEL).collect(),
            radius,
            look,
        })
    }

    /// La finestra inizia a `margin` pixel dall'origine: le posizioni non sono mai negative.
    fn scene(&self, look: &Look, painter: &VelloEngine) -> Scene {
        let theme = &self.theme.theme;
        let colors = theme.colors;
        let margin = self.margin(look) as f32;
        let window = Rect::new(margin, margin, look.width as f32, look.height as f32);
        let radius = self.radius(look) as f32;
        let bar = Rect {
            height: look.title_height as f32,
            ..window
        };
        let fill = |color| Command::Fill {
            rect: bar,
            radius: 0.0,
            paint: Paint::Solid(color),
        };
        let mut commands = Vec::new();
        if !look.is_maximized {
            commands.push(Command::Shadow {
                rect: window,
                radius,
                shadow: self.shadow(look),
            });
        }
        commands.push(Command::PushClip {
            rect: window,
            radius,
        });
        commands.push(fill(colors.surface.with_opacity(theme.materials.window)));
        commands.push(fill(colors.titlebar.with_opacity(theme.materials.tint)));
        let color = if look.is_focused {
            colors.text
        } else {
            colors.text_secondary
        };
        self.title(look, bar, color, painter, &mut commands);
        self.buttons(look, bar, color, &mut commands);
        commands.push(Command::PopClip);
        if !look.is_maximized {
            commands.push(Command::Stroke {
                rect: window,
                radius,
                width: self.border(),
                color: colors.border.with_opacity(0.75),
            });
        }
        Scene { commands }
    }

    fn title(
        &self,
        look: &Look,
        bar: Rect,
        color: Color,
        painter: &VelloEngine,
        commands: &mut Vec<Command>,
    ) {
        let text = self.theme.text(base::TYPE_LABEL);
        let text = TextStyle {
            size: text.size * self.scale,
            line_height: text.line_height * self.scale,
            ..text
        };
        let padding = base::SPACE_3 * self.scale;
        let free = bar.width - self.button_width() * 3.0 - 2.0 * padding;
        let title = fit(painter, &look.title, text, free);
        if !title.is_empty() {
            commands.push(Command::Text {
                text: title,
                x: bar.x + padding,
                y: bar.y + (bar.height - text.line_height) / 2.0,
                style: text,
                color,
            });
        }
    }

    fn button_width(&self) -> f32 {
        style(self.theme).button_width as f32 * self.scale
    }

    /// Da destra: chiudi, ingrandisci e riduci a icona. Le forme sono quelle delle icone di sistema.
    fn buttons(&self, look: &Look, bar: Rect, color: Color, commands: &mut Vec<Command>) {
        let button = self.button_width();
        let side = ICON * self.scale;
        let line_width = 1.5 * self.scale;
        let place = |index: f32| Point {
            x: bar.right() - button * (index + 0.5) - side / 2.0,
            y: bar.y + (bar.height - side) / 2.0,
        };
        let mut line = |origin: Point, from: (f32, f32), to: (f32, f32)| {
            let at = |(x, y): (f32, f32)| Point {
                x: origin.x + x * self.scale,
                y: origin.y + y * self.scale,
            };
            commands.push(Command::Line {
                from: at(from),
                to: at(to),
                width: line_width,
                color,
            });
        };
        let close = place(0.0);
        line(close, (5.0, 5.0), (15.0, 15.0));
        line(close, (15.0, 5.0), (5.0, 15.0));
        line(place(2.0), (5.0, 10.0), (15.0, 10.0));
        let maximize = place(1.0);
        let (x, y, size) = if look.is_maximized {
            line(maximize, (7.5, 4.5), (15.5, 4.5));
            line(maximize, (15.5, 4.5), (15.5, 12.5));
            (4.5, 7.5, 8.0)
        } else {
            (4.5, 4.5, 11.0)
        };
        let square = Rect::new(
            maximize.x + x * self.scale,
            maximize.y + y * self.scale,
            size * self.scale,
            size * self.scale,
        );
        commands.push(Command::Stroke {
            rect: square.inset(-line_width / 2.0),
            radius: 2.0 * self.scale + line_width / 2.0,
            width: line_width,
            color,
        });
    }
}

impl Frame {
    /// Opacità del contenuto nell'angolo in basso a sinistra: `x` e `y` partono dal suo quadrato.
    pub(crate) fn corner(&self, x: i32, y: i32) -> u8 {
        self.corner[(y * self.radius + x) as usize]
    }
}

/// Disegna una zona della scena in una memoria nuova.
pub(crate) fn draw(
    painter: &mut VelloEngine,
    scene: &Scene,
    zone: Zone,
    scale: f32,
) -> Result<Vec<u8>, String> {
    let (width, height) = (zone.width() as u32, zone.height() as u32);
    let mut pixels = vec![0; width as usize * height as usize * PIXEL];
    let target = Target {
        data: &mut pixels,
        width,
        height,
        scale,
        origin: (zone.left as u32, zone.top as u32),
    };
    painter.draw(scene, target, &mut NoIcons)?;
    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use nova_theme::{MinuteOfDay, Preferences, themes};

    use super::*;

    /// Un programma può chiedere molte finestre larghissime: le loro cornici non devono esaurire la memoria
    /// del servizio.
    #[test]
    fn huge_windows_have_small_frames() {
        let noon = MinuteOfDay::new(12, 0).unwrap();
        let theme = Preferences::default().resolve(themes::ALL, noon).unwrap();
        let metrics = Metrics {
            theme: &theme,
            scale: 2.0,
        };
        let look = Look {
            title: "Un titolo di lunghezza ordinaria".into(),
            width: 8192,
            height: 8192,
            title_height: 88,
            is_focused: true,
            is_maximized: false,
        };
        let zones = metrics.zones(&look);
        let area = |zone: &Zone| zone.width() as usize * zone.height() as usize * PIXEL;
        let whole: usize = zones.iter().map(area).sum();
        let frame = metrics.paint(look, &mut VelloEngine::new(true)).unwrap();
        let size: usize = frame.strips.iter().map(Strip::size).sum();
        assert!(size < 1 << 20, "{size} byte su {whole}");
    }
}
