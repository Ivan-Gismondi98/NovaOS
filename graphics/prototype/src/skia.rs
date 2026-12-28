//! Candidato B: tiny-skia per il disegno, cosmic-text per il testo.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight, fontdb,
};
use nova_theme::{Color, Shadow, TextStyle};
use nova_ui_core::{Command, Paint, Rect, Scene, TextMeasurer};
use tiny_skia::{
    BlendMode, FillRule, FilterQuality, GradientStop, LineCap, LinearGradient, Mask, Path,
    PathBuilder, Pattern, Pixmap, PixmapMut, PixmapPaint, PixmapRef, Point, SpreadMode, Stroke,
    Transform,
};

use crate::engine::{Area, Engine, Timing, icon_place};
use nova_renderer::{Icons, Renderer, blur};

/// cosmic-text applica solo l'asse del peso, quindi la larghezza 87,5% è già nel file.
const FONT: &[u8] = include_bytes!("../assets/NotoSans-latin-87.ttf");

type TextKey = (String, u32, u32, u16);
type ShadowKey = ([u32; 6], Color);

struct TextState {
    fonts: FontSystem,
    glyphs: SwashCache,
    cache: HashMap<TextKey, Rc<Buffer>>,
}

pub struct SkiaEngine {
    text: RefCell<TextState>,
    shadows: HashMap<ShadowKey, Rc<Pixmap>>,
}

impl Default for SkiaEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SkiaEngine {
    pub fn new() -> Self {
        // `FontSystem::new_with_fonts` aggiungerebbe i font del computer, che possono
        // sostituire in silenzio quello scelto.
        let mut database = fontdb::Database::new();
        database.load_font_source(fontdb::Source::Binary(Arc::new(FONT)));
        Self {
            text: RefCell::new(TextState {
                fonts: FontSystem::new_with_locale_and_db("it-IT".into(), database),
                glyphs: SwashCache::new(),
                cache: HashMap::new(),
            }),
            shadows: HashMap::new(),
        }
    }

    fn layout(&self, text: &str, style: TextStyle, scale: f32) -> Rc<Buffer> {
        let (size, line_height) = (style.size * scale, style.line_height * scale);
        let key = (
            text.to_owned(),
            (size * 100.0) as u32,
            (line_height * 100.0) as u32,
            style.weight,
        );
        let state = &mut *self.text.borrow_mut();
        let TextState { fonts, cache, .. } = state;
        Rc::clone(cache.entry(key).or_insert_with(|| {
            let mut buffer = Buffer::new(fonts, Metrics::new(size, line_height));
            let mut attributes = Attrs::new().weight(Weight(style.weight));
            let face = fonts.db().faces().next().cloned();
            if let Some(face) = &face {
                attributes = attributes.stretch(face.stretch);
                if let Some((family, _)) = face.families.first() {
                    attributes = attributes.family(Family::Name(family));
                }
            }
            buffer.set_size(None, None);
            buffer.set_text(text, &attributes, Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            Rc::new(buffer)
        }))
    }

    /// Ombra già sfocata e svuotata all'interno, con il margine usato intorno.
    fn shadow(
        &mut self,
        rect: Rect,
        radius: f32,
        shadow: Shadow,
        scale: f32,
    ) -> Result<(Rc<Pixmap>, f32), String> {
        let margin = (shadow.blur * 1.5 + shadow.spread + shadow.offset_y.abs()) * scale;
        let margin = margin.ceil();
        let values = [
            rect.width,
            rect.height,
            radius,
            shadow.blur,
            shadow.offset_y,
            scale,
        ];
        let key = (values.map(f32::to_bits), shadow.color);
        if let Some(pixmap) = self.shadows.get(&key) {
            return Ok((Rc::clone(pixmap), margin));
        }
        let extent = |value: f32| (value * scale + 2.0 * margin).ceil() as u32;
        let mut pixmap = Pixmap::new(extent(rect.width), extent(rect.height))
            .ok_or("dimensione dell'ombra non valida")?;
        let local = Rect::new(margin / scale, margin / scale, rect.width, rect.height);
        let moved = Rect {
            x: local.x + shadow.offset_x,
            y: local.y + shadow.offset_y,
            ..local
        }
        .inset(-shadow.spread);
        fill(
            &mut pixmap.as_mut(),
            Transform::identity(),
            moved,
            radius,
            solid(shadow.color),
            scale,
            None,
        );
        let blurred = blur::image(
            pixmap.data(),
            pixmap.width(),
            pixmap.height(),
            shadow.blur * scale / 2.0,
        );
        pixmap.data_mut().copy_from_slice(&blurred);
        let mut eraser = solid(Color::BLACK);
        eraser.blend_mode = BlendMode::DestinationOut;
        fill(
            &mut pixmap.as_mut(),
            Transform::identity(),
            local,
            radius,
            eraser,
            scale,
            None,
        );
        let pixmap = Rc::new(pixmap);
        self.shadows.insert(key, Rc::clone(&pixmap));
        Ok((pixmap, margin))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "parametri di una sola operazione di disegno"
    )]
    fn draw_text(
        &self,
        target: &mut Target<'_>,
        clip: Option<&Mask>,
        text: &str,
        x: f32,
        y: f32,
        style: TextStyle,
        color: Color,
    ) {
        let scale = target.scale;
        let origin = (target.origin.0 as i32, target.origin.1 as i32);
        let frame = &mut target.frame;
        let buffer = self.layout(text, style, scale);
        let state = &mut *self.text.borrow_mut();
        let (width, height) = (frame.width() as i32, frame.height() as i32);
        for run in buffer.layout_runs() {
            let baseline = (y * scale + run.line_y).round();
            for glyph in run.glyphs {
                let placed = glyph.physical((x * scale, baseline), 1.0);
                let Some(image) = state.glyphs.get_image(&mut state.fonts, placed.cache_key) else {
                    continue;
                };
                // Il font di prova non contiene emoji: basta la copertura.
                if image.content != SwashContent::Mask {
                    continue;
                }
                let left = placed.x + image.placement.left - origin.0;
                let top = placed.y - image.placement.top - origin.1;
                let columns = image.placement.width as usize;
                if columns == 0 {
                    continue;
                }
                for (row, line) in image.data.chunks_exact(columns).enumerate() {
                    let pixel_y = top + row as i32;
                    if pixel_y < 0 || pixel_y >= height {
                        continue;
                    }
                    for (column, coverage) in line.iter().enumerate() {
                        let pixel_x = left + column as i32;
                        if *coverage == 0 || pixel_x < 0 || pixel_x >= width {
                            continue;
                        }
                        let index = (pixel_y * width + pixel_x) as usize;
                        let mut alpha = u32::from(*coverage) * u32::from(color.a) / 255;
                        if let Some(mask) = clip {
                            alpha = alpha * u32::from(mask.data()[index]) / 255;
                        }
                        blend(
                            &mut frame.data_mut()[index * 4..index * 4 + 3],
                            color,
                            alpha,
                        );
                    }
                }
            }
        }
    }
}

/// Mescola un colore su un pixel opaco.
fn blend(pixel: &mut [u8], color: Color, alpha: u32) {
    for (target, source) in pixel.iter_mut().zip([color.r, color.g, color.b]) {
        let mixed = u32::from(source) * alpha + u32::from(*target) * (255 - alpha);
        *target = ((mixed + 127) / 255) as u8;
    }
}

fn convert(color: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(color.r, color.g, color.b, color.a)
}

fn solid(color: Color) -> tiny_skia::Paint<'static> {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(convert(color));
    paint
}

/// Rettangolo con angoli arrotondati, in pixel fisici.
fn rounded(rect: Rect, radius: f32, scale: f32) -> Option<Path> {
    let (left, top) = (rect.x * scale, rect.y * scale);
    let (right, bottom) = (rect.right() * scale, rect.bottom() * scale);
    let radius = (radius * scale)
        .min((right - left) / 2.0)
        .min((bottom - top) / 2.0);
    let mut path = PathBuilder::new();
    if radius <= 0.0 {
        path.push_rect(tiny_skia::Rect::from_ltrb(left, top, right, bottom)?);
        return path.finish();
    }
    // Distanza dei punti di controllo che approssima un quarto di cerchio.
    let control = radius * (1.0 - 0.552_284_8);
    path.move_to(left + radius, top);
    path.line_to(right - radius, top);
    path.cubic_to(
        right - control,
        top,
        right,
        top + control,
        right,
        top + radius,
    );
    path.line_to(right, bottom - radius);
    path.cubic_to(
        right,
        bottom - control,
        right - control,
        bottom,
        right - radius,
        bottom,
    );
    path.line_to(left + radius, bottom);
    path.cubic_to(
        left + control,
        bottom,
        left,
        bottom - control,
        left,
        bottom - radius,
    );
    path.line_to(left, top + radius);
    path.cubic_to(left, top + control, left + control, top, left + radius, top);
    path.close();
    path.finish()
}

fn fill(
    frame: &mut PixmapMut<'_>,
    place: Transform,
    rect: Rect,
    radius: f32,
    mut paint: tiny_skia::Paint<'_>,
    scale: f32,
    clip: Option<&Mask>,
) {
    paint.anti_alias = true;
    if let Some(path) = rounded(rect, radius, scale) {
        frame.fill_path(&path, &paint, FillRule::Winding, place, clip);
    }
}

/// Arco in senso orario dall'alto, come spezzata: `tiny-skia` non ha archi.
fn arc(rect: Rect, share: f32, scale: f32) -> Option<Path> {
    const STEPS: u8 = 64;
    let (center, radius) = (rect.center(), rect.width / 2.0);
    let mut path = PathBuilder::new();
    for step in 0..=STEPS {
        let angle = share.clamp(0.0, 1.0) * TAU * f32::from(step) / f32::from(STEPS);
        let x = (center.x + radius * angle.sin()) * scale;
        let y = (center.y - radius * angle.cos()) * scale;
        if step == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.finish()
}

impl TextMeasurer for SkiaEngine {
    fn width(&self, text: &str, style: TextStyle) -> f32 {
        self.layout(text, style, 1.0)
            .layout_runs()
            .map(|run| run.glyphs.last().map_or(0.0, |glyph| glyph.x + glyph.w))
            .fold(0.0, f32::max)
    }
}

impl Engine for SkiaEngine {
    fn name(&self) -> &'static str {
        "tiny-skia + cosmic-text"
    }
}

/// La memoria su cui si disegna, come la vuole tiny-skia.
struct Target<'a> {
    frame: PixmapMut<'a>,
    scale: f32,
    origin: (u32, u32),
}

impl<'a> Target<'a> {
    fn new(target: nova_renderer::Target<'a>) -> Result<Self, String> {
        let nova_renderer::Target {
            data,
            width,
            height,
            scale,
            origin,
        } = target;
        let frame = PixmapMut::from_bytes(data, width, height);
        Ok(Self {
            frame: frame.ok_or("memoria del disegno non valida")?,
            scale,
            origin,
        })
    }

    fn memory(&mut self) -> nova_renderer::Target<'_> {
        nova_renderer::Target {
            width: self.frame.width(),
            height: self.frame.height(),
            data: self.frame.data_mut(),
            scale: self.scale,
            origin: self.origin,
        }
    }
}

impl Renderer for SkiaEngine {
    fn render(
        &mut self,
        scene: &Scene,
        target: nova_renderer::Target<'_>,
        icons: &mut dyn Icons,
    ) -> Result<Timing, String> {
        let mut target = Target::new(target)?;
        let scale = target.scale;
        // Le scene usano coordinate dello schermo, anche quando se ne disegna una parte.
        let (left, top) = (target.origin.0 as f32, target.origin.1 as f32);
        let place = Transform::from_translate(-left, -top);
        let mut timing = Timing::default();
        let mut clips: Vec<Mask> = Vec::new();
        for command in &scene.commands {
            let clip = clips.last();
            match command {
                Command::Shadow {
                    rect,
                    radius,
                    shadow,
                } => {
                    let (pixmap, margin) = self.shadow(*rect, *radius, *shadow, scale)?;
                    target.frame.draw_pixmap(
                        (rect.x * scale - margin).round() as i32,
                        (rect.y * scale - margin).round() as i32,
                        (*pixmap).as_ref(),
                        &PixmapPaint::default(),
                        place,
                        clip,
                    );
                }
                Command::Backdrop { rect, radius, blur } => {
                    let Some(area) = Area::covering(*rect, scale, target.memory().area()) else {
                        continue;
                    };
                    let started = Instant::now();
                    let data = target.memory().blurred(area, blur * scale);
                    timing.blur += started.elapsed();
                    let Area {
                        x,
                        y,
                        width,
                        height,
                    } = area;
                    let image = PixmapRef::from_bytes(&data, width, height)
                        .ok_or("sfocatura non valida")?;
                    let paint = tiny_skia::Paint {
                        shader: Pattern::new(
                            image,
                            SpreadMode::Pad,
                            FilterQuality::Nearest,
                            1.0,
                            Transform::from_translate(x as f32, y as f32),
                        ),
                        ..tiny_skia::Paint::default()
                    };
                    fill(&mut target.frame, place, *rect, *radius, paint, scale, clip);
                }
                Command::Fill {
                    rect,
                    radius,
                    paint,
                } => {
                    let paint = match paint {
                        Paint::Solid(color) => solid(*color),
                        Paint::Horizontal(start, end) | Paint::Vertical(start, end) => {
                            let end_point = if matches!(paint, Paint::Vertical(..)) {
                                Point::from_xy(rect.x * scale, rect.bottom() * scale)
                            } else {
                                Point::from_xy(rect.right() * scale, rect.y * scale)
                            };
                            let stops = vec![
                                GradientStop::new(0.0, convert(*start)),
                                GradientStop::new(1.0, convert(*end)),
                            ];
                            // Un tratto di lunghezza nulla non ha sfumatura.
                            let Some(shader) = LinearGradient::new(
                                Point::from_xy(rect.x * scale, rect.y * scale),
                                end_point,
                                stops,
                                SpreadMode::Pad,
                                Transform::identity(),
                            ) else {
                                continue;
                            };
                            tiny_skia::Paint {
                                shader,
                                ..tiny_skia::Paint::default()
                            }
                        }
                    };
                    fill(&mut target.frame, place, *rect, *radius, paint, scale, clip);
                }
                Command::Stroke {
                    rect,
                    radius,
                    width,
                    color,
                } => {
                    let half = width / 2.0;
                    let path = rounded(rect.inset(half), (radius - half).max(0.0), scale);
                    let stroke = Stroke {
                        width: width * scale,
                        ..Stroke::default()
                    };
                    if let Some(path) = path {
                        let mut paint = solid(*color);
                        paint.anti_alias = true;
                        target
                            .frame
                            .stroke_path(&path, &paint, &stroke, place, clip);
                    }
                }
                Command::Ring {
                    rect,
                    share,
                    width,
                    color,
                } => {
                    let stroke = Stroke {
                        width: width * scale,
                        ..Stroke::default()
                    };
                    if let Some(path) = arc(rect.inset(width / 2.0), *share, scale) {
                        let mut paint = solid(*color);
                        paint.anti_alias = true;
                        target
                            .frame
                            .stroke_path(&path, &paint, &stroke, place, clip);
                    }
                }
                Command::Line {
                    from,
                    to,
                    width,
                    color,
                } => {
                    let mut path = PathBuilder::new();
                    path.move_to(from.x * scale, from.y * scale);
                    path.line_to(to.x * scale, to.y * scale);
                    let stroke = Stroke {
                        width: width * scale,
                        line_cap: LineCap::Round,
                        ..Stroke::default()
                    };
                    if let Some(path) = path.finish() {
                        let mut paint = solid(*color);
                        paint.anti_alias = true;
                        target
                            .frame
                            .stroke_path(&path, &paint, &stroke, place, clip);
                    }
                }
                Command::Polygon { points, color } => {
                    let mut path = PathBuilder::new();
                    for (index, point) in points.iter().enumerate() {
                        if index == 0 {
                            path.move_to(point.x * scale, point.y * scale);
                        } else {
                            path.line_to(point.x * scale, point.y * scale);
                        }
                    }
                    path.close();
                    if let Some(path) = path.finish() {
                        let mut paint = solid(*color);
                        paint.anti_alias = true;
                        target
                            .frame
                            .fill_path(&path, &paint, FillRule::Winding, place, clip);
                    }
                }
                Command::Image { bitmap, rect } => {
                    let (width, height) = (bitmap.width().into(), bitmap.height().into());
                    let image = PixmapRef::from_bytes(bitmap.pixels(), width, height);
                    let fit = Transform::from_row(
                        rect.width * scale / width as f32,
                        0.0,
                        0.0,
                        rect.height * scale / height as f32,
                        rect.x * scale,
                        rect.y * scale,
                    );
                    target.frame.draw_pixmap(
                        0,
                        0,
                        image.ok_or("immagine non valida")?,
                        &PixmapPaint {
                            quality: FilterQuality::Bilinear,
                            ..PixmapPaint::default()
                        },
                        place.pre_concat(fit),
                        clip,
                    );
                }
                Command::Icon { name, rect, color } => {
                    let (x, y, size) = icon_place(*rect, scale);
                    let icon = icons.get(name, size, *color)?;
                    target.frame.draw_pixmap(
                        x as i32,
                        y as i32,
                        PixmapRef::from_bytes(&icon, size, size).ok_or("icona non valida")?,
                        &PixmapPaint::default(),
                        place,
                        clip,
                    );
                }
                Command::Text {
                    text,
                    x,
                    y,
                    style,
                    color,
                } => self.draw_text(&mut target, clip, text, *x, *y, *style, *color),
                Command::CenteredText {
                    text,
                    rect,
                    style,
                    color,
                } => {
                    let x = rect.x + (rect.width - self.width(text, *style)) / 2.0;
                    self.draw_text(&mut target, clip, text, x, rect.y, *style, *color);
                }
                Command::ScaledIcon { .. } => {
                    return Err("icona ingrandita non disponibile".into());
                }
                Command::Cells { .. } => return Err("griglia non disponibile".into()),
                Command::PushClip { rect, radius } => {
                    let path = rounded(*rect, *radius, scale).ok_or("ritaglio non valido")?;
                    let mask = match clips.last() {
                        Some(current) => {
                            let mut mask = current.clone();
                            mask.intersect_path(&path, FillRule::Winding, true, place);
                            mask
                        }
                        None => {
                            let mut mask = Mask::new(target.frame.width(), target.frame.height())
                                .ok_or("ritaglio non valido")?;
                            mask.fill_path(&path, FillRule::Winding, true, place);
                            mask
                        }
                    };
                    clips.push(mask);
                }
                Command::PopClip => {
                    clips.pop();
                }
            }
        }
        Ok(timing)
    }
}
