//! Cornici delle finestre: ombra, barra del titolo, pulsanti e bordo.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use nova_renderer::{NoIcons, Target, VelloEngine};
use nova_theme::{Color, ResolvedTheme, TextStyle, base};
use nova_ui_core::{Command, Paint, Point, Rect, Scene, fit};
use nova_window_manager::{DrawnTitle, Part, Style, TitleButtons};

use crate::Zone;
use crate::blend::PIXEL;
use crate::strip::Strip;

/// Spazio sopra e sotto al titolo, in punti, quando il testo è ingrandito.
const TITLE_PADDING: f32 = 5.0;
/// Diametro di un pulsante, in punti, e di quello indicato dal puntatore.
const SPHERE: f32 = 16.0;
const SPHERE_POINTED: f32 = 19.0;
const SYMBOL_WIDTH: f32 = 1.7;
/// Opacità dell'interno di un pulsante spento.
const UNLIT_OPACITY: f32 = 0.22;
/// Punti tra il bordo della finestra e il primo pulsante.
const BUTTON_MARGIN: i32 = 7;
/// Oltre questa distanza, in multipli della sfocatura, l'ombra non si vede.
const SHADOW_REACH: f32 = 1.5;

/// Colori di una sfera di vetro.
#[derive(Clone, Copy)]
struct Glass {
    top: Color,
    bottom: Color,
    edge: Color,
    symbol: Color,
}

/// I pulsanti, da sinistra. L'ordine è quello di [`nova_window_manager::Window::part_at`].
const SPHERES: [(Part, Glass); 3] = [
    (
        Part::Close,
        Glass {
            top: base::WINDOW_BUTTON_CLOSE_TOP,
            bottom: base::WINDOW_BUTTON_CLOSE_BOTTOM,
            edge: base::WINDOW_BUTTON_CLOSE_EDGE,
            symbol: base::WINDOW_BUTTON_CLOSE_SYMBOL,
        },
    ),
    (
        Part::Minimize,
        Glass {
            top: base::WINDOW_BUTTON_MINIMIZE_TOP,
            bottom: base::WINDOW_BUTTON_MINIMIZE_BOTTOM,
            edge: base::WINDOW_BUTTON_MINIMIZE_EDGE,
            symbol: base::WINDOW_BUTTON_MINIMIZE_SYMBOL,
        },
    ),
    (
        Part::Maximize,
        Glass {
            top: base::WINDOW_BUTTON_MAXIMIZE_TOP,
            bottom: base::WINDOW_BUTTON_MAXIMIZE_BOTTOM,
            edge: base::WINDOW_BUTTON_MAXIMIZE_EDGE,
            symbol: base::WINDOW_BUTTON_MAXIMIZE_SYMBOL,
        },
    ),
];

/// Misure delle cornici in un tema, in punti. I pulsanti stanno a sinistra: il lato lo sceglie l'utente.
pub fn style(theme: &ResolvedTheme) -> Style {
    let text = theme.text(base::TYPE_LABEL).line_height;
    let title = base::SIZE_TITLEBAR.max(text + 2.0 * TITLE_PADDING);
    Style {
        title_height: libm::ceilf(title) as i32,
        button_width: base::SIZE_HIT_MIN as i32,
        // Quelli esterni sono più larghi del minimo: si premono anche con un dito.
        button_margin: BUTTON_MARGIN,
        has_buttons_on_right: false,
        grip: base::SPACE_2 as i32,
    }
}

/// Tutto ciò da cui dipende il disegno di una cornice. Le misure sono in pixel.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) title: String,
    /// Disegnato dalla scrivania: si usa al posto di `title`.
    pub(crate) drawn: Option<Arc<DrawnTitle>>,
    /// Finestra intera, con la barra del titolo.
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) title_height: i32,
    pub(crate) is_focused: bool,
    /// Copre tutto lo spazio libero: niente ombra, bordo né angoli arrotondati.
    pub(crate) is_maximized: bool,
    /// Copre anche barra e dock. La barra del titolo può essere alta zero.
    pub(crate) is_full_screen: bool,
    pub(crate) buttons: TitleButtons,
    pub(crate) has_buttons_on_right: bool,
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
            let title = Zone::new(0, 0, look.width, top);
            return if top > 0 { vec![title] } else { Vec::new() };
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
            let mut pixels = draw(painter, &scene, zone.moved(margin, margin), 1.0)?;
            self.stamp(&look, zone, &mut pixels);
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

    /// Se rispetto a `frame` cambiano soltanto i pulsanti ridisegna la sola barra del titolo, e restituisce la zona
    /// cambiata. `None` se serve tutta la cornice.
    pub(crate) fn repaint_buttons(
        &self,
        frame: &mut Frame,
        look: &Look,
        painter: &mut VelloEngine,
    ) -> Result<Option<Zone>, String> {
        let same = Look {
            buttons: look.buttons,
            ..frame.look.clone()
        };
        if same != *look {
            return Ok(None);
        }
        let Some(strip) = frame.strips.first_mut() else {
            return Ok(None);
        };
        let margin = self.margin(look);
        let scene = self.scene(look, painter);
        let mut pixels = draw(painter, &scene, strip.zone.moved(margin, margin), 1.0)?;
        self.stamp(look, strip.zone, &mut pixels);
        *strip = Strip::new(strip.zone, &pixels);
        frame.look = same;
        Ok(Some(self.buttons_zone(look)))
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
        if look.drawn.is_none() {
            self.title(look, bar, painter, &mut commands);
        }
        self.buttons(look, bar, &mut commands);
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

    fn title_color(&self, look: &Look) -> Color {
        let colors = self.theme.theme.colors;
        if look.is_focused {
            colors.text
        } else {
            colors.text_secondary
        }
    }

    /// Altezza di una riga di titolo, in pixel.
    pub(crate) fn title_line(&self) -> i32 {
        let text = self.theme.text(base::TYPE_LABEL);
        libm::ceilf(text.line_height * self.scale) as i32
    }

    /// Dove comincia il titolo rispetto alla finestra, e quanto può essere largo.
    fn title_span(&self, look: &Look) -> (f32, f32) {
        let padding = base::SPACE_3 * self.scale;
        let buttons = style(self.theme).buttons_width() as f32 * self.scale;
        let free = look.width as f32 - buttons - 2.0 * padding;
        // Il margine dei pulsanti li separa già dal titolo.
        let start = if look.has_buttons_on_right {
            padding
        } else {
            buttons + base::SPACE_1 * self.scale
        };
        (start, free)
    }

    /// Aggiunge ai pixel di `zone` il titolo disegnato dalla scrivania. Se è troppo largo svanisce verso la fine.
    fn stamp(&self, look: &Look, zone: Zone, pixels: &mut [u8]) {
        let Some(drawn) = &look.drawn else {
            return;
        };
        let (width, height) = (i32::from(drawn.width), i32::from(drawn.height));
        let (start, free) = self.title_span(look);
        let (left, free) = (libm::roundf(start) as i32, free as i32);
        let top = (look.title_height - height) / 2;
        let shown = Zone::new(left, top, left + width.min(free), top + height);
        let bar = Zone::new(0, 0, look.width, look.title_height);
        let Some(shown) = shown
            .intersection(zone)
            .and_then(|shown| shown.intersection(bar))
        else {
            return;
        };
        let fade = if width > free { height.min(free) } else { 0 };
        let Color { r, g, b, a } = self.title_color(look);
        for y in shown.top..shown.bottom {
            let source = ((y - top) * width - left) as usize;
            let row = ((y - zone.top) * zone.width() - zone.left) as usize;
            for x in shown.left..shown.right {
                let mut coverage = u32::from(drawn.coverage[source.wrapping_add(x as usize)]);
                let rest = left + free - x;
                if rest < fade {
                    coverage = coverage * rest as u32 / fade as u32;
                }
                let coverage = (coverage * u32::from(a) + 127) / 255;
                let place = row.wrapping_add(x as usize) * PIXEL;
                for (value, color) in pixels[place..place + PIXEL].iter_mut().zip([r, g, b, 255]) {
                    let sum = u32::from(color) * coverage + u32::from(*value) * (255 - coverage);
                    *value = ((sum + 127) / 255) as u8;
                }
            }
        }
    }

    fn title(&self, look: &Look, bar: Rect, painter: &VelloEngine, commands: &mut Vec<Command>) {
        let text = self.theme.text(base::TYPE_LABEL);
        let text = TextStyle {
            size: text.size * self.scale,
            line_height: text.line_height * self.scale,
            ..text
        };
        let (start, free) = self.title_span(look);
        let title = fit(painter, &look.title, text, free);
        if !title.is_empty() {
            commands.push(Command::Text {
                text: title,
                x: bar.x + start,
                y: bar.y + (bar.height - text.line_height) / 2.0,
                style: text,
                color: self.title_color(look),
            });
        }
    }

    /// Parte della barra del titolo che cambia con i pulsanti, rispetto alla finestra.
    fn buttons_zone(&self, look: &Look) -> Zone {
        let width = libm::ceilf(style(self.theme).buttons_width() as f32 * self.scale) as i32;
        let left = if look.has_buttons_on_right {
            (look.width - width).max(0)
        } else {
            0
        };
        Zone::new(left, 0, (left + width).min(look.width), look.title_height)
    }

    /// Chiudi, riduci a icona e ingrandisci: sfere di vetro, spente nelle finestre che non sono in uso.
    fn buttons(&self, look: &Look, bar: Rect, commands: &mut Vec<Command>) {
        let measures = style(self.theme);
        let is_lit = look.is_focused || look.buttons.pointed.is_some();
        let first = measures.button_margin as f32 + measures.button_width as f32 / 2.0;
        let start = if look.has_buttons_on_right {
            bar.right() - measures.buttons_width() as f32 * self.scale
        } else {
            bar.x
        };
        for (index, (part, glass)) in SPHERES.into_iter().enumerate() {
            let is_pointed = look.buttons.pointed == Some(part);
            let is_pressed = is_pointed && look.buttons.is_pressed;
            let center = Point {
                x: start + (first + (index as i32 * measures.button_width) as f32) * self.scale,
                y: bar.y + bar.height / 2.0,
            };
            let side = if is_pointed { SPHERE_POINTED } else { SPHERE };
            let sphere = self.around(center, side, side, 0.0);
            let radius = sphere.width / 2.0;
            let symbol = if is_lit {
                self.sphere(sphere, glass, is_pointed, is_pressed, commands);
                glass.symbol
            } else {
                self.unlit_sphere(sphere, radius, commands);
                self.theme.theme.colors.text_secondary
            };
            if look.buttons.has_symbols {
                let reach = if is_pointed { 4.1 } else { 3.4 };
                self.symbol(part, look.is_full_screen, center, reach, symbol, commands);
            }
        }
    }

    /// Rettangolo con il centro spostato in alto di `rise`. Le misure sono in punti.
    fn around(&self, center: Point, width: f32, height: f32, rise: f32) -> Rect {
        Rect::new(
            center.x - width / 2.0 * self.scale,
            center.y - (height / 2.0 + rise) * self.scale,
            width * self.scale,
            height * self.scale,
        )
    }

    fn unlit_sphere(&self, sphere: Rect, radius: f32, commands: &mut Vec<Command>) {
        let color = self.theme.theme.colors.text_secondary;
        commands.push(Command::Fill {
            rect: sphere,
            radius,
            paint: Paint::Solid(color.with_opacity(UNLIT_OPACITY)),
        });
        commands.push(Command::Stroke {
            rect: sphere,
            radius,
            width: self.border(),
            color,
        });
    }

    fn sphere(
        &self,
        sphere: Rect,
        glass: Glass,
        is_pointed: bool,
        is_pressed: bool,
        commands: &mut Vec<Command>,
    ) {
        let radius = sphere.width / 2.0;
        if !is_pressed {
            let (opacity, blur) = if is_pointed { (0.8, 9.0) } else { (0.35, 6.0) };
            commands.push(Command::Shadow {
                rect: sphere,
                radius,
                shadow: nova_theme::Shadow {
                    color: glass.bottom.with_opacity(opacity),
                    offset_x: 0.0,
                    offset_y: 0.0,
                    blur: blur * self.scale,
                    spread: 0.0,
                },
            });
        }
        // Premuta non riflette più la luce dall'alto.
        let top = if is_pressed { glass.bottom } else { glass.top };
        commands.push(Command::Fill {
            rect: sphere,
            radius,
            paint: Paint::Vertical(top, glass.bottom),
        });
        commands.push(Command::Stroke {
            rect: sphere,
            radius,
            width: self.border(),
            color: glass.edge,
        });
        if !is_pressed {
            let center = Point {
                x: sphere.x + radius,
                y: sphere.y + radius,
            };
            let side = sphere.width / self.scale;
            let shine = self.around(center, side * 0.54, side * 0.24, side * 0.3);
            commands.push(Command::Fill {
                rect: shine,
                radius: shine.height / 2.0,
                paint: Paint::Solid(Color::WHITE.with_opacity(0.62)),
            });
        }
    }

    /// Simbolo di un pulsante, che arriva a `reach` punti dal centro.
    fn symbol(
        &self,
        part: Part,
        is_full_screen: bool,
        center: Point,
        reach: f32,
        color: Color,
        commands: &mut Vec<Command>,
    ) {
        let width = SYMBOL_WIDTH * self.scale;
        if part == Part::Maximize && is_full_screen {
            // Una finestra più piccola dello schermo.
            let square = self.around(center, reach * 1.6, reach * 1.6, 0.0);
            commands.push(Command::Stroke {
                rect: square.inset(-width / 2.0),
                radius: self.scale + width / 2.0,
                width,
                color,
            });
            return;
        }
        // Estremità di ogni tratto, dal centro.
        let lines: &[[f32; 4]] = match part {
            Part::Close => &[[-0.86, -0.86, 0.86, 0.86], [0.86, -0.86, -0.86, 0.86]],
            Part::Minimize => &[[-1.0, 0.0, 1.0, 0.0]],
            // Due angoli opposti che si allontanano.
            _ => &[
                [0.95, -0.95, -0.15, -0.95],
                [0.95, -0.95, 0.95, 0.15],
                [-0.95, 0.95, 0.15, 0.95],
                [-0.95, 0.95, -0.95, -0.15],
            ],
        };
        let at = |x: f32, y: f32| Point {
            x: center.x + x * reach * self.scale,
            y: center.y + y * reach * self.scale,
        };
        for [x0, y0, x1, y1] in lines {
            commands.push(Command::Line {
                from: at(*x0, *y0),
                to: at(*x1, *y1),
                width,
                color,
            });
        }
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
    use nova_theme::{Appearance, MinuteOfDay, Mode, Preferences, themes};

    use super::*;

    /// Il titolo della scrivania ha il colore del tema, sta dentro alla barra e svanisce se è troppo largo.
    #[test]
    fn drawn_titles_stay_in_the_bar() {
        let noon = MinuteOfDay::new(12, 0).unwrap();
        let theme = Preferences::default().resolve(themes::ALL, noon).unwrap();
        let metrics = Metrics {
            theme: &theme,
            scale: 1.0,
        };
        let height = metrics.title_line();
        let look = |width: i32, drawn: u16| Look {
            title: "東京".into(),
            drawn: Some(Arc::new(DrawnTitle {
                scale: nova_display_protocol::Scale::NORMAL,
                width: drawn,
                height: height as u16,
                coverage: vec![255; usize::from(drawn) * height as usize],
            })),
            width,
            height: 300,
            title_height: 40,
            is_focused: true,
            is_maximized: false,
            is_full_screen: false,
            buttons: TitleButtons::default(),
            has_buttons_on_right: false,
        };
        let Color { r, g, b, .. } = theme.theme.colors.text;
        // Contiene la barra del titolo e un margine, come la prima parte di una cornice.
        let paint = |look: &Look| {
            let zone = Zone::new(-10, -10, look.width + 10, look.title_height);
            let mut pixels = vec![0; (zone.width() * zone.height()) as usize * PIXEL];
            metrics.stamp(look, zone, &mut pixels);
            move |x: i32, y: i32| {
                let place = ((y - zone.top) * zone.width() + x - zone.left) as usize * PIXEL;
                <[u8; PIXEL]>::try_from(&pixels[place..place + PIXEL]).unwrap()
            }
        };
        let top = (40 - height) / 2;

        let short = look(400, 50);
        let left = libm::roundf(metrics.title_span(&short).0) as i32;
        let pixel = paint(&short);
        for (x, y) in [(left, top), (left + 49, top + height - 1)] {
            assert_eq!(pixel(x, y), [r, g, b, 255], "{x} {y}");
        }
        for (x, y) in [
            (left - 1, 20),
            (left + 50, 20),
            (left, top - 1),
            (left, top + height),
        ] {
            assert_eq!(pixel(x, y), [0; 4], "{x} {y}");
        }

        let long = look(400, 1000);
        let end = left + metrics.title_span(&long).1 as i32;
        let pixel = paint(&long);
        assert_eq!(pixel(end - height - 1, 20)[3], 255);
        assert!(pixel(end - height / 2, 20)[3] < 160);
        assert_eq!(pixel(end, 20), [0; 4]);

        // Non c'è posto nemmeno per i pulsanti.
        let _ = paint(&look(20, 1000));
    }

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
            drawn: None,
            width: 8192,
            height: 8192,
            title_height: 88,
            is_focused: true,
            is_maximized: false,
            is_full_screen: false,
            buttons: TitleButtons::default(),
            has_buttons_on_right: false,
        };
        let zones = metrics.zones(&look);
        let area = |zone: &Zone| zone.width() as usize * zone.height() as usize * PIXEL;
        let whole: usize = zones.iter().map(area).sum();
        let frame = metrics.paint(look, &mut VelloEngine::new(true)).unwrap();
        let size: usize = frame.strips.iter().map(Strip::size).sum();
        assert!(size < 1 << 20, "{size} byte su {whole}");
    }

    /// Si distinguono dalla barra del titolo, e i simboli dalle sfere, in ogni tema e con ogni preferenza.
    #[test]
    fn buttons_and_symbols_stand_out() {
        let noon = MinuteOfDay::new(12, 0).unwrap();
        for theme in themes::ALL {
            for increased_contrast in [false, true] {
                let preferences = Preferences {
                    light_theme: themes::PURE.id,
                    dark_theme: if theme.mode == Mode::Dark {
                        theme.id
                    } else {
                        themes::COSMIC.id
                    },
                    appearance: if theme.mode == Mode::Dark {
                        Appearance::Dark
                    } else {
                        Appearance::Light
                    },
                    increased_contrast,
                    ..Preferences::default()
                };
                let theme = preferences.resolve(themes::ALL, noon).unwrap().theme;
                let colors = theme.colors;
                let bar = colors
                    .titlebar
                    .with_opacity(theme.materials.tint)
                    .over(colors.surface);
                for (part, glass) in SPHERES {
                    // Basta il più visibile tra bordo e colore: insieme delimitano la sfera.
                    let edge = glass.edge.contrast(bar).max(glass.bottom.contrast(bar));
                    assert!(edge >= 3.0, "{} {part:?} {edge}", theme.name);
                    let symbol = [glass.top, glass.bottom]
                        .map(|color| glass.symbol.contrast(color))
                        .into_iter()
                        .fold(f32::MAX, f32::min);
                    assert!(symbol >= 3.0, "{part:?} {symbol}");
                }
                let unlit = colors.text_secondary.with_opacity(UNLIT_OPACITY).over(bar);
                let symbol = colors.text_secondary.contrast(unlit);
                assert!(symbol >= 3.0, "{} {symbol}", theme.name);
            }
        }
    }
}
