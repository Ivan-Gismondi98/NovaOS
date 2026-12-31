//! Forme disegnate con vello_cpu, testo disposto con parley.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::f64::consts::TAU;
use core::ops::Range;
use core::time::Duration;

use nova_theme::{Color, TextStyle};
use nova_ui_core::{Command, Paint, Point, Rect, Scene, TextMeasurer, Writing, has_rtl};
use parley::editing::{Cursor, Selection};
use parley::fontique::{Blob, Collection, CollectionOptions, FontInfoOverride, SourceCache};
use parley::{
    Affinity, FontContext, FontFamily, FontFamilyName, FontWeight, FontWidth, Layout,
    LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty,
};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{Affine, Arc as Curve, BezPath, Cap, Line, RoundedRect, Shape, Stroke};
use vello_cpu::peniko::{Fill, Gradient, ImageAlphaType, ImageSampler};
use vello_cpu::{
    Glyph, Image, ImageSource, Level, PixelMetadata, PixmapMut, RasterizerSettings, RenderContext,
    RenderSettings, Resources, TargetInit,
};

use crate::{Area, Target};

const FONT: &[u8] = include_bytes!("../assets/NotoSans-latin.ttf");
const FAMILY: &str = "Noto Sans";
/// Altri caratteri dello stesso disegno, con la sola larghezza [`UI_WIDTH`]: si usano per ciò che manca nel primo.
const OTHERS: [(&str, &[u8]); 5] = [
    (
        "Noto Sans Latin Extended",
        include_bytes!("../assets/NotoSans-latin-ext.ttf"),
    ),
    (
        "Noto Sans Greek",
        include_bytes!("../assets/NotoSans-greek.ttf"),
    ),
    (
        "Noto Sans Cyrillic",
        include_bytes!("../assets/NotoSans-cyrillic.ttf"),
    ),
    (
        "Noto Sans Hebrew",
        include_bytes!("../assets/NotoSans-hebrew.ttf"),
    ),
    (
        "Noto Sans Arabic",
        include_bytes!("../assets/NotoSans-arabic.ttf"),
    ),
];
/// Asse larghezza approvato per l'interfaccia, in percentuale.
pub const UI_WIDTH: f32 = nova_theme::base::FONT_UI_WIDTH;
/// Testi già disposti conservati. I titoli li scelgono i programmi: non devono riempire la memoria.
const MAX_LAYOUTS: usize = 512;

/// Tempo speso per la sfocatura dentro a un disegno. Zero senza la libreria standard.
#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    pub blur: Duration,
}

/// Immagini delle icone.
pub trait Icons {
    /// Icona quadrata di `size` pixel fisici: rosso, verde, blu e opacità, premoltiplicati.
    fn get(
        &mut self,
        name: &'static str,
        size: u32,
        color: Option<Color>,
    ) -> Result<Vec<u8>, String>;
}

/// Per le scene senza icone.
#[derive(Debug)]
pub struct NoIcons;

impl Icons for NoIcons {
    fn get(&mut self, name: &'static str, _: u32, _: Option<Color>) -> Result<Vec<u8>, String> {
        Err(format!("icona assente: {name}"))
    }
}

/// Dimensione fisica di un'icona e posizione allineata ai pixel.
pub fn icon_place(rect: Rect, scale: f32) -> (f32, f32, u32) {
    let size = libm::roundf(rect.width * scale).max(1.0);
    (
        libm::roundf(rect.x * scale),
        libm::roundf(rect.y * scale),
        size as u32,
    )
}

#[derive(Clone, Copy)]
struct Face {
    style: TextStyle,
    /// Il carattere a larghezza fissa.
    is_grid: bool,
    /// Assente se la dice il testo stesso.
    writing: Option<Writing>,
}

impl From<TextStyle> for Face {
    fn from(style: TextStyle) -> Self {
        Self {
            style,
            is_grid: false,
            writing: None,
        }
    }
}

/// Testo, corpo in centesimi di pixel fisico, interlinea, peso, se è di una griglia, e con quale scrittura.
type TextKey = (String, u32, u32, u16, bool, Option<Writing>);

struct TextState {
    fonts: FontContext,
    layouts: LayoutContext<()>,
    cache: BTreeMap<TextKey, Rc<Layout<()>>>,
    /// Carattere delle griglie.
    grid_family: Option<String>,
    /// Famiglie aggiunte con [`VelloEngine::add_font`].
    added: Vec<String>,
}

/// Famiglie nell'ordine in cui cercare i caratteri di un testo.
fn sorted(added: &[String], writing: Writing) -> Vec<&str> {
    let first = match writing {
        Writing::Japanese => "JP",
        Writing::Korean => "KR",
        Writing::Traditional => "TC",
        Writing::Simplified => "SC",
    };
    let mut families: Vec<&str> = added.iter().map(String::as_str).collect();
    // L'ordinamento conserva l'ordine di chi è pari.
    families.sort_by_key(|family| match family.rsplit(' ').next() {
        Some(end) if end == first => 0,
        Some("TC") => 1,
        _ => 2,
    });
    families
}

pub struct VelloEngine {
    text: RefCell<TextState>,
    context: RenderContext,
    resources: Resources,
    settings: RenderSettings,
}

impl VelloEngine {
    /// `portable` rinuncia alle istruzioni vettoriali, per risultati uguali su ogni CPU.
    pub fn new(portable: bool) -> Self {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        collection.register_fonts(Blob::new(Arc::new(FONT)), None);
        for (name, font) in OTHERS {
            let info = FontInfoOverride {
                family_name: Some(name),
                ..FontInfoOverride::default()
            };
            collection.register_fonts(Blob::new(Arc::new(font)), Some(info));
        }
        let settings = RenderSettings {
            level: if portable {
                Level::baseline()
            } else {
                fastest()
            },
            num_threads: 0,
        };
        Self {
            text: RefCell::new(TextState {
                fonts: FontContext {
                    collection,
                    source_cache: SourceCache::default(),
                },
                layouts: LayoutContext::new(),
                cache: BTreeMap::new(),
                grid_family: None,
                added: Vec::new(),
            }),
            context: RenderContext::new_with(1, 1, settings),
            resources: Resources::new(),
            settings,
        }
    }

    /// Libera ciò che accelera il disegno: testi già disposti, lettere già disegnate, superficie di lavoro.
    pub fn release(&mut self) {
        self.text.get_mut().cache.clear();
        self.context = RenderContext::new_with(1, 1, self.settings);
        self.resources = Resources::new();
    }

    /// Carattere a larghezza fissa delle griglie. Senza si usa quello dell'interfaccia.
    pub fn set_grid_font(&mut self, font: &'static [u8]) {
        let state = self.text.get_mut();
        let collection = &mut state.fonts.collection;
        let families = collection.register_fonts(Blob::new(Arc::new(font)), None);
        let name = families
            .first()
            .and_then(|(family, _)| collection.family_name(*family));
        state.grid_family = name.map(ToOwned::to_owned);
        state.cache.clear();
    }

    /// Carattere di altre scritture, da usare per ciò che manca in quelli dell'interfaccia. Falso se non si può leggere.
    pub fn add_font(&mut self, font: &'static [u8]) -> bool {
        let state = self.text.get_mut();
        let collection = &mut state.fonts.collection;
        let families = collection.register_fonts(Blob::new(Arc::new(font)), None);
        let name = families
            .first()
            .and_then(|(family, _)| collection.family_name(*family));
        let Some(name) = name else {
            return false;
        };
        state.added.push(name.to_owned());
        state.cache.clear();
        true
    }

    fn layout(&self, text: &str, face: Face, scale: f32) -> Rc<Layout<()>> {
        let Face {
            style,
            is_grid,
            writing,
        } = face;
        let key = (
            text.to_owned(),
            (style.size * scale * 100.0) as u32,
            (style.line_height * scale * 100.0) as u32,
            style.weight,
            is_grid,
            writing,
        );
        let state = &mut *self.text.borrow_mut();
        let TextState {
            fonts,
            layouts,
            cache,
            grid_family,
            added,
        } = state;
        let family = grid_family.as_deref().filter(|_| is_grid).unwrap_or(FAMILY);
        if cache.len() >= MAX_LAYOUTS {
            cache.clear();
        }
        Rc::clone(cache.entry(key).or_insert_with(|| {
            let mut builder = layouts.ranged_builder(fonts, text, scale, false);
            let [latin, greek, cyrillic, hebrew, arabic] =
                OTHERS.map(|(name, _)| FontFamilyName::named(name));
            let first = FontFamilyName::named(family);
            let mut families = [first, latin, greek, cyrillic, hebrew, arabic].to_vec();
            let writing = writing.unwrap_or_else(|| Writing::of(text.chars()));
            families.extend(
                sorted(added, writing)
                    .into_iter()
                    .map(FontFamilyName::named),
            );
            builder.push_default(StyleProperty::FontFamily(FontFamily::List(
                families.as_slice().into(),
            )));
            builder.push_default(StyleProperty::FontSize(style.size));
            builder.push_default(StyleProperty::FontWidth(FontWidth::from_percentage(
                UI_WIDTH,
            )));
            builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(
                style.weight,
            ))));
            builder.push_default(StyleProperty::LineHeight(LineHeight::Absolute(
                style.line_height,
            )));
            let mut layout = builder.build(text);
            layout.break_all_lines(None);
            Rc::new(layout)
        }))
    }

    /// Disegna quanto accumulato e svuota il contesto.
    fn flush(&mut self, target: &mut Target<'_>) -> Result<(), String> {
        let (width, height) = (self.context.width(), self.context.height());
        let pixmap =
            PixmapMut::new(width, height, target.data).ok_or("dimensioni del frame non valide")?;
        let settings = RasterizerSettings {
            target_init: TargetInit::SrcOver,
            ..RasterizerSettings::default()
        };
        self.context
            .render_with(pixmap, &mut self.resources, settings);
        self.context.reset();
        self.place(target.origin);
        Ok(())
    }

    /// Le scene usano coordinate dello schermo, anche quando se ne disegna una parte.
    fn place(&mut self, (x, y): (u32, u32)) {
        self.context
            .set_transform(Affine::translate((-f64::from(x), -f64::from(y))));
    }

    fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        face: Face,
        color: Color,
        scale: f32,
    ) -> Result<(), String> {
        let layout = self.layout(text, face, scale);
        self.context.set_paint(convert(color));
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else {
                    continue;
                };
                let baseline = libm::roundf(y * scale + run.baseline());
                let glyphs = run.positioned_glyphs().map(|glyph| Glyph {
                    id: glyph.id,
                    x: x * scale + glyph.x,
                    y: baseline + glyph.y - run.baseline(),
                });
                let shaped = run.run();
                let coords: Vec<i16> = shaped
                    .normalized_coords()
                    .iter()
                    .map(|coord| coord.to_bits())
                    .collect();
                self.context
                    .glyph_run(&mut self.resources, shaped.font())
                    .font_size(shaped.font_size())
                    .normalized_coords(&coords)
                    .hint(false)
                    .fill_glyphs(glyphs)
                    .map_err(|error| format!("testo {text:?} non disegnato: {error:?}"))?;
            }
        }
        Ok(())
    }

    /// Posto di un carattere che la griglia prende da un altro font: in mezzo alle sue celle, sulla stessa linea degli
    /// altri.
    fn place_wide(&self, text: &str, rect: Rect, face: Face, scale: f32) -> (f32, f32) {
        let baseline =
            |layout: &Layout<()>| layout.get(0).map_or(0.0, |line| line.metrics().baseline);
        let layout = self.layout(text, face, scale);
        let space = (rect.width - layout.full_width() / scale).max(0.0);
        let usual = Face {
            writing: None,
            ..face
        };
        let lower = baseline(&self.layout("x", usual, scale)) - baseline(&layout);
        (rect.x + space / 2.0, rect.y + lower / scale)
    }

    /// Adatta un'immagine al rettangolo.
    fn draw_bitmap(
        &mut self,
        pixels: Vec<u8>,
        (width, height): (u16, u16),
        rect: Rect,
        scale: f32,
    ) {
        let area = physical(rect, scale);
        let pixmap = vello_cpu::Pixmap::from_parts(
            pixels,
            width,
            height,
            PixelMetadata {
                alpha_type: ImageAlphaType::AlphaPremultiplied,
                may_have_transparency: true,
            },
        );
        self.context.set_paint(Image {
            image: ImageSource::Pixmap(Arc::new(pixmap)),
            sampler: ImageSampler::default(),
        });
        let fit = Affine::scale_non_uniform(
            area.width() / f64::from(width),
            area.height() / f64::from(height),
        );
        self.context
            .set_paint_transform(Affine::translate((area.x0, area.y0)) * fit);
        self.context.fill_rect(&area);
        self.context.reset_paint_transform();
    }

    fn draw_image(
        &mut self,
        data: Vec<u8>,
        width: u16,
        height: u16,
        x: f32,
        y: f32,
        path: &BezPath,
    ) {
        let pixmap = vello_cpu::Pixmap::from_parts(
            data,
            width,
            height,
            PixelMetadata {
                alpha_type: ImageAlphaType::AlphaPremultiplied,
                may_have_transparency: true,
            },
        );
        self.context.set_paint(Image {
            image: ImageSource::Pixmap(Arc::new(pixmap)),
            sampler: ImageSampler::default(),
        });
        self.context
            .set_paint_transform(Affine::translate((f64::from(x), f64::from(y))));
        self.context.fill_path(path);
        self.context.reset_paint_transform();
    }
}

#[cfg(feature = "std")]
fn fastest() -> Level {
    Level::new()
}

/// Senza la libreria standard valgono solo le istruzioni scelte per il programma.
#[cfg(not(feature = "std"))]
fn fastest() -> Level {
    Level::baseline()
}

#[cfg(feature = "std")]
fn now() -> Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

#[cfg(not(feature = "std"))]
fn now() -> Duration {
    Duration::ZERO
}

fn convert(color: Color) -> AlphaColor<Srgb> {
    AlphaColor::from_rgba8(color.r, color.g, color.b, color.a)
}

fn physical(rect: Rect, scale: f32) -> vello_cpu::kurbo::Rect {
    let scaled = |value: f32| f64::from(value * scale);
    vello_cpu::kurbo::Rect::new(
        scaled(rect.x),
        scaled(rect.y),
        scaled(rect.right()),
        scaled(rect.bottom()),
    )
}

fn rounded(rect: Rect, radius: f32, scale: f32) -> BezPath {
    RoundedRect::from_rect(physical(rect, scale), f64::from(radius * scale)).to_path(0.05)
}

impl TextMeasurer for VelloEngine {
    fn width(&self, text: &str, style: TextStyle) -> f32 {
        // `full_width` comprende gli spazi finali, che contano per il cursore.
        self.layout(text, style.into(), 1.0).full_width()
    }

    fn caret(&self, text: &str, index: usize, style: TextStyle) -> f32 {
        if !has_rtl(text) {
            return self.width(&text[..index], style);
        }
        let layout = self.layout(text, style.into(), 1.0);
        cursor(&layout, index).geometry(&layout, 0.0).x0 as f32
    }

    fn position(&self, text: &str, place: f32, style: TextStyle) -> usize {
        if !has_rtl(text) {
            return LeftToRight(self).position(text, place, style);
        }
        let layout = self.layout(text, style.into(), 1.0);
        Cursor::from_point(&layout, place, 0.0).index()
    }

    fn spans(&self, text: &str, part: Range<usize>, style: TextStyle) -> Vec<Range<f32>> {
        if !has_rtl(text) {
            return LeftToRight(self).spans(text, part, style);
        }
        let layout = self.layout(text, style.into(), 1.0);
        let [start, end] = [part.start, part.end].map(|index| cursor(&layout, index));
        let boxes = Selection::new(start, end).geometry(&layout).into_iter();
        boxes
            .map(|(area, _)| area.x0 as f32..area.x1 as f32)
            .collect()
    }
}

/// Le misure previste per i testi con una sola direzione.
struct LeftToRight<'a>(&'a VelloEngine);

impl TextMeasurer for LeftToRight<'_> {
    fn width(&self, text: &str, style: TextStyle) -> f32 {
        self.0.width(text, style)
    }
}

fn cursor(layout: &Layout<()>, index: usize) -> Cursor {
    Cursor::from_byte_index(layout, index, Affinity::Upstream)
}

/// Libreria che disegna le scene e ne misura i testi.
pub trait Renderer: TextMeasurer {
    /// Aggiunge la scena alla memoria. Dopo un errore ne resta disegnata solo una parte.
    fn render(
        &mut self,
        scene: &Scene,
        target: Target<'_>,
        icons: &mut dyn Icons,
    ) -> Result<Timing, String>;
}

impl Renderer for VelloEngine {
    fn render(
        &mut self,
        scene: &Scene,
        target: Target<'_>,
        icons: &mut dyn Icons,
    ) -> Result<Timing, String> {
        self.draw(scene, target, icons)
    }
}

impl VelloEngine {
    /// Aggiunge la scena alla memoria. Dopo un errore ne resta disegnata solo una parte.
    pub fn draw(
        &mut self,
        scene: &Scene,
        mut target: Target<'_>,
        icons: &mut dyn Icons,
    ) -> Result<Timing, String> {
        let size = |value: u32| u16::try_from(value).map_err(|_| "frame troppo grande");
        let (width, height) = (size(target.width)?, size(target.height)?);
        if (self.context.width(), self.context.height()) != (width, height) {
            self.context = RenderContext::new_with(width, height, self.settings);
        }
        self.place(target.origin);
        let scale = target.scale;
        let mut timing = Timing::default();
        for command in &scene.commands {
            match command {
                Command::Shadow {
                    rect,
                    radius,
                    shadow,
                } => {
                    let sigma = shadow.blur * scale / 2.0;
                    let outer = Rect {
                        x: rect.x + shadow.offset_x,
                        y: rect.y + shadow.offset_y,
                        ..*rect
                    }
                    .inset(-shadow.spread);
                    // Regola pari-dispari: resta visibile solo l'esterno del rettangolo.
                    let mut visible = outer.inset(-shadow.blur * 1.5);
                    visible = Rect::new(visible.x, visible.y, visible.width, visible.height);
                    let mut path = physical(visible, scale).to_path(0.1);
                    path.extend(rounded(*rect, *radius, scale));
                    self.context.set_paint(convert(shadow.color));
                    self.context.set_fill_rule(Fill::EvenOdd);
                    self.context.fill_blurred_rounded_rect_in(
                        &path,
                        &physical(outer, scale),
                        radius * scale,
                        sigma,
                        false,
                    );
                    self.context.set_fill_rule(Fill::NonZero);
                }
                Command::Backdrop { rect, radius, blur } => {
                    self.flush(&mut target)?;
                    let Some(area) = Area::covering(*rect, scale, target.area()) else {
                        continue;
                    };
                    let started = now();
                    let data = target.blurred(area, blur * scale);
                    timing.blur += now().saturating_sub(started);
                    let Area {
                        x,
                        y,
                        width,
                        height,
                    } = area;
                    let path = rounded(*rect, *radius, scale);
                    self.draw_image(data, width as u16, height as u16, x as f32, y as f32, &path);
                }
                Command::Fill {
                    rect,
                    radius,
                    paint,
                } => {
                    match paint {
                        Paint::Solid(color) => self.context.set_paint(convert(*color)),
                        Paint::Horizontal(left, right) => {
                            let area = physical(*rect, scale);
                            let gradient =
                                Gradient::new_linear((area.x0, area.y0), (area.x1, area.y0))
                                    .with_stops([convert(*left), convert(*right)]);
                            self.context.set_paint(gradient);
                        }
                        Paint::Vertical(top, bottom) => {
                            let area = physical(*rect, scale);
                            let gradient =
                                Gradient::new_linear((area.x0, area.y0), (area.x0, area.y1))
                                    .with_stops([convert(*top), convert(*bottom)]);
                            self.context.set_paint(gradient);
                        }
                    }
                    if *radius > 0.0 {
                        self.context.fill_path(&rounded(*rect, *radius, scale));
                    } else {
                        self.context.fill_rect(&physical(*rect, scale));
                    }
                }
                Command::Stroke {
                    rect,
                    radius,
                    width,
                    color,
                } => {
                    self.context.set_paint(convert(*color));
                    self.context
                        .set_stroke(Stroke::new(f64::from(width * scale)));
                    let half = width / 2.0;
                    let path = rounded(rect.inset(half), (radius - half).max(0.0), scale);
                    self.context.stroke_path(&path);
                }
                Command::Icon { name, rect, color } => {
                    let (x, y, size) = icon_place(*rect, scale);
                    let icon = icons.get(name, size, *color)?;
                    let area = vello_cpu::kurbo::Rect::from_origin_size(
                        (f64::from(x), f64::from(y)),
                        (f64::from(size), f64::from(size)),
                    );
                    self.draw_image(icon, size as u16, size as u16, x, y, &area.to_path(0.1));
                }
                Command::ScaledIcon { name, rect, side } => {
                    let size = libm::roundf(side * scale).max(1.0) as u16;
                    let icon = icons.get(name, size.into(), None)?;
                    self.draw_bitmap(icon, (size, size), *rect, scale);
                }
                Command::Image { bitmap, rect } => {
                    let size = (bitmap.width(), bitmap.height());
                    self.draw_bitmap(bitmap.pixels().to_vec(), size, *rect, scale);
                }
                Command::Ring {
                    rect,
                    share,
                    width,
                    color,
                } => {
                    let area = physical(rect.inset(width / 2.0), scale);
                    let radii = (area.width() / 2.0, area.height() / 2.0);
                    let sweep = f64::from(share.clamp(0.0, 1.0)) * TAU;
                    let arc = Curve::new(area.center(), radii, -TAU / 4.0, sweep, 0.0);
                    self.context.set_paint(convert(*color));
                    self.context
                        .set_stroke(Stroke::new(f64::from(width * scale)));
                    self.context.stroke_path(&arc.to_path(0.05));
                }
                Command::Line {
                    from,
                    to,
                    width,
                    color,
                } => {
                    let point = |point: Point| {
                        vello_cpu::kurbo::Point::new(
                            f64::from(point.x * scale),
                            f64::from(point.y * scale),
                        )
                    };
                    self.context.set_paint(convert(*color));
                    self.context
                        .set_stroke(Stroke::new(f64::from(width * scale)).with_caps(Cap::Round));
                    let line = Line::new(point(*from), point(*to));
                    self.context.stroke_path(&line.to_path(0.05));
                }
                Command::Polygon { points, color } => {
                    let mut path = BezPath::new();
                    for (index, point) in points.iter().enumerate() {
                        let point = (f64::from(point.x * scale), f64::from(point.y * scale));
                        if index == 0 {
                            path.move_to(point);
                        } else {
                            path.line_to(point);
                        }
                    }
                    if !points.is_empty() {
                        path.close_path();
                        self.context.set_paint(convert(*color));
                        self.context.fill_path(&path);
                    }
                }
                Command::Text {
                    text,
                    x,
                    y,
                    style,
                    color,
                } => self.draw_text(text, *x, *y, (*style).into(), *color, scale)?,
                Command::CenteredText {
                    text,
                    rect,
                    style,
                    color,
                } => {
                    let x = rect.x + (rect.width - self.width(text, *style)) / 2.0;
                    self.draw_text(text, x, rect.y, (*style).into(), *color, scale)?;
                }
                Command::Cells {
                    text,
                    rect,
                    cell,
                    is_bold,
                    wide,
                    color,
                } => {
                    let style = TextStyle {
                        // Lo sostituisce il carattere delle griglie.
                        family: nova_theme::base::FONT_UI,
                        size: cell.font_size(),
                        line_height: cell.height,
                        weight: if *is_bold { 700 } else { 400 },
                    };
                    let face = Face {
                        style,
                        is_grid: true,
                        writing: *wide,
                    };
                    let (x, y) = if wide.is_some() {
                        self.place_wide(text, *rect, face, scale)
                    } else {
                        (rect.x, rect.y)
                    };
                    self.draw_text(text, x, y, face, *color, scale)?;
                }
                Command::PushClip { rect, radius } => {
                    if *radius > 0.0 {
                        self.context.push_clip_path(&rounded(*rect, *radius, scale));
                    } else {
                        self.context.push_clip_rect(&physical(*rect, scale));
                    }
                }
                Command::PopClip => self.context.pop_clip(),
            }
        }
        self.flush(&mut target)?;
        Ok(timing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: TextStyle = TextStyle {
        family: nova_theme::base::FONT_UI,
        size: 14.0,
        line_height: 20.0,
        weight: 400,
    };

    /// Glifi mancanti in un testo.
    fn missing(text: &str) -> usize {
        let face = Face {
            style: STYLE,
            is_grid: false,
            writing: None,
        };
        let layout = VelloEngine::new(true).layout(text, face, 1.0);
        let mut missing = 0;
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    missing += run.glyphs().filter(|glyph| glyph.id == 0).count();
                }
            }
        }
        missing
    }

    #[test]
    fn languages_have_their_letters() {
        for text in [
            "Perché città È €",
            "Zażółć gęślą jaźń",
            "Příliš žluťoučký kůň",
            "Árvíztűrő tükörfúrógép",
            "Mulțumesc, șapte țări",
            "Pijamalı hasta yağız şoföre",
            "Ξεσκεπάζω την ψυχοφθόρα βδελυγμία",
            "Съешь же ещё этих мягких булок",
            "Чуєш їх, доцю, ґанок",
            "Љубичица и њен џак",
            "דג סקרן שט בים מאוכזב ולפתע מצא חברה",
            "שָׁלוֹם ₪",
            "صِف خَلقَ خَودٍ كَمِثلِ الشَمسِ إِذ بَزَغَت",
            "پنجره ژاله گچ چای",
            "٠١٢٣٤٥٦٧٨٩ ؟ ، ؛",
        ] {
            assert_eq!(missing(text), 0, "{text}");
        }
        // Ciò che manca davvero si vede.
        assert!(missing("漢字") > 0);
    }

    #[test]
    fn right_to_left_text_is_edited_where_it_is_seen() {
        let engine = VelloEngine::new(true);
        let caret = |text: &str, index| engine.caret(text, index, STYLE);
        let close = |a: f32, b: f32| (a - b).abs() < 0.1;

        // Si comincia da destra e ogni lettera porta il cursore a sinistra.
        let word = "שלום";
        let width = engine.width(word, STYLE);
        let places: Vec<f32> = (0..=4).map(|letter| caret(word, letter * 2)).collect();
        assert!(
            close(places[0], width) && close(places[4], 0.0),
            "{places:?}"
        );
        assert!(
            places.windows(2).all(|pair| pair[0] > pair[1]),
            "{places:?}"
        );
        for (letter, place) in places.iter().enumerate() {
            assert_eq!(engine.position(word, *place, STYLE), letter * 2);
        }

        // In un testo misto le parole latine e i numeri restano da sinistra a destra.
        let mixed = "file שלום 12";
        let start = "file ".len();
        assert!(close(caret(mixed, 4), engine.width("file", STYLE)));
        let word = engine.spans(mixed, start..start + 4, STYLE);
        let rest = engine.spans(mixed, start + 4..start + 8, STYLE);
        assert_eq!((word.len(), rest.len()), (1, 1), "{word:?} {rest:?}");
        assert!(rest[0].end <= word[0].start + 0.1, "{word:?} {rest:?}");
        // Una selezione che attraversa le due direzioni può avere più tratti.
        assert!(engine.spans(mixed, 2..start + 4, STYLE).len() > 1);

        // Senza lettere da destra a sinistra non cambia niente.
        assert_eq!(caret("città", 4), engine.width("citt", STYLE));
        assert_eq!(engine.spans("ab", 1..1, STYLE), []);
    }

    #[test]
    fn arabic_letters_join() {
        let engine = VelloEngine::new(true);
        let separate: f32 = "سلام"
            .chars()
            .map(|letter| engine.width(&String::from(letter), STYLE))
            .sum();
        assert!(engine.width("سلام", STYLE) < separate - 4.0);
    }
}
