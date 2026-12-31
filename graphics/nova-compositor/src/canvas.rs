use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{Area, PIXEL_LENGTH};
use nova_renderer::VelloEngine;
use nova_theme::{Color, ResolvedTheme, base};
use nova_window_manager::{
    Bounds, Changed, Content, DrawnTitle, MemoryId, Screen, Window, WindowKey, WindowManager,
};

use crate::blend::{PIXEL, fade, make_opaque, mask, swap_red_and_blue, under};
use crate::departure::Departure;
use crate::entrance::Entrance;
use crate::frame::{Frame, Look, Metrics, style};
use crate::glass::{Glass, Shape};
use crate::notice::Notice;
use crate::spans::{Span, Spans};
use crate::thumbnail::{Origin, Thumbnail};
use crate::{CURSOR_SIDE, CursorImage, Damage, Wallpaper, Zone};

const _: () = assert!(PIXEL == PIXEL_LENGTH);

/// Memorie consegnate dai programmi, che possono cambiarle in ogni momento.
pub trait Contents {
    /// Copia una parte della memoria, che è lunga almeno quanto dichiarato a
    /// [`WindowManager::attach`].
    fn read(&self, memory: MemoryId, offset: usize, target: &mut [u8]);
}

/// Memoria dello schermo: 32 bit per pixel, in ordine blu, verde e rosso. Le righe sono contigue.
pub trait Output {
    /// Rilegge ciò che è stato scritto.
    fn read(&self, offset: usize, target: &mut [u8]);

    fn write(&mut self, offset: usize, pixels: &[u8]);
}

/// Finestra nell'ultima immagine dello schermo.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    key: WindowKey,
    /// Finestra intera e suo contenuto, in pixel dello schermo.
    outer: Zone,
    content: Zone,
    /// Comprende l'ombra.
    reach: Zone,
    source: Content,
    /// Un pixel del programma è un pixel dello schermo.
    is_exact: bool,
    /// Superficie della scrivania: niente cornice, e lascia vedere ciò che ha dietro. Vale la sua parte utile.
    panel: Option<Shape>,
    /// Finestra rimpicciolita nella panoramica: solo il contenuto, con gli angoli arrotondati.
    preview: Option<Preview>,
    /// Sta comparendo.
    entrance: Option<Entrance>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Preview {
    /// Superficie che la contiene.
    panel: WindowKey,
    shape: Shape,
    /// Parte dell'anteprima che lascia vedere la superficie sotto.
    hole: Option<Shape>,
    /// Pixel della finestra, per lato, letti al massimo per ogni pixel.
    samples: i32,
}

/// Una finestra, e la superficie che ne contiene l'anteprima.
type Identity = (WindowKey, Option<WindowKey>);

/// Parti di [`Canvas`] che servono a disegnare la riga `y` delle superfici, a partire dalla colonna `start`.
struct Row<'a> {
    contents: &'a dyn Contents,
    frames: &'a BTreeMap<WindowKey, Frame>,
    thumbnails: &'a mut BTreeMap<Identity, Thumbnail>,
    glass: Option<&'a Glass>,
    theme: &'a ResolvedTheme,
    line: &'a mut [u8],
    wide: &'a mut Vec<u8>,
    sums: &'a mut Vec<u16>,
    start: i32,
}

/// Raggio degli angoli di un'anteprima, in punti.
const PREVIEW_RADIUS: i32 = 6;
/// Raggio, bordo in punti e opacità del posto in cui si lascia una finestra trascinata.
const LANDING_RADIUS: i32 = 12;
const LANDING_BORDER: i32 = 2;
const LANDING_OPACITY: u16 = 64;
/// Pixel della finestra letti in ogni punto di un'anteprima, per lato: su uno schermo denso bastano meno per pixel.
const MAX_SAMPLES: i32 = 4;

/// Punti distribuiti in modo uniforme su un lato: il numero `index` di `count` sta nel pixel
/// `(2 * index + 1) * limit / (2 * count)`.
#[derive(Clone, Copy)]
struct Samples {
    limit: u64,
    count: u64,
}

impl Samples {
    fn new(limit: u32, count: i32) -> Self {
        Self {
            limit: limit.into(),
            count: count.max(1).cast_unsigned().into(),
        }
    }

    fn position(self, index: i32) -> usize {
        (self.numerator(index) / (2 * self.count)) as usize
    }

    fn numerator(self, index: i32) -> u64 {
        (2 * u64::from(index.cast_unsigned()) + 1) * self.limit
    }

    /// Le posizioni da `index` in poi, senza una divisione per ciascuna: un'anteprima ne legge milioni.
    fn from(self, index: i32) -> impl Iterator<Item = usize> {
        let whole = 2 * self.count;
        let (step, part) = (2 * self.limit / whole, 2 * self.limit % whole);
        let numerator = self.numerator(index);
        let (mut position, mut rest) = (numerator / whole, numerator % whole);
        core::iter::repeat_with(move || {
            let current = position as usize;
            position += step;
            rest += part;
            if rest >= whole {
                rest -= whole;
                position += 1;
            }
            current
        })
    }
}

/// Sfondo di uno schermo, in pixel.
fn background(
    columns: usize,
    rows: usize,
    theme: &ResolvedTheme,
    wallpaper: Option<&Wallpaper>,
) -> Vec<u8> {
    match wallpaper {
        Some(wallpaper) => wallpaper.covering(columns, rows),
        None => {
            let Color { r, g, b, .. } = theme.theme.contrast_backdrop;
            [r, g, b, 255].repeat(columns * rows)
        }
    }
}

fn blurred(background: &[u8], screen: Screen, width: i32, theme: &ResolvedTheme) -> Option<Glass> {
    let materials = theme.theme.materials;
    let height = background.len() / PIXEL / width as usize;
    let sigma = base::BLUR_WINDOW * f32::from(screen.scale.percent()) / 100.0;
    (materials != materials.solid())
        .then(|| Glass::new(background, width.cast_unsigned(), height as u32, sigma))
}

/// Uno schermo e ciò che mostra.
pub struct Canvas {
    screen: Screen,
    width: i32,
    height: i32,
    theme: ResolvedTheme,
    background: Vec<u8>,
    /// Sfondo sfocato, se il tema ha superfici trasparenti.
    glass: Option<Glass>,
    /// Dalla più lontana alla più vicina.
    shown: Vec<Shown>,
    frames: BTreeMap<WindowKey, Frame>,
    thumbnails: BTreeMap<Identity, Thumbnail>,
    /// Puntatore richiesto e zona che occupa.
    cursor: Option<(CursorImage, Zone)>,
    /// Avviso richiesto.
    notice: Option<Notice>,
    /// Posto che prenderà la finestra trascinata, se viene lasciata adesso, e il suo interno.
    landing: Option<[Shape; 2]>,
    /// Ora dell'immagine. Senza, ogni cosa compare subito.
    clock: Option<Duration>,
    /// Superfici che stanno comparendo, e da quando.
    entrances: Vec<(Identity, Duration)>,
    /// Ciò che si è chiuso e sta scomparendo.
    departure: Option<Departure>,
    /// Zone in cui puntatore, avviso o posto sono cambiati dall'ultima immagine.
    overlay_damage: Vec<Zone>,
    /// Tutto lo schermo è da ridisegnare.
    is_stale: bool,
    spans: Spans,
    row: Vec<u8>,
    line: Vec<u8>,
    wide: Vec<u8>,
    /// Somme dei colori per le anteprime.
    sums: Vec<u16>,
    /// Superficie che sta comparendo, prima di unirla alla riga.
    layer: Vec<u8>,
    layer_spans: Spans,
}

impl Canvas {
    /// `width` e `height` sono i pixel dello schermo. Senza `wallpaper` lo sfondo ha un colore solo.
    pub fn new(
        screen: Screen,
        (width, height): (u32, u32),
        theme: ResolvedTheme,
        wallpaper: Option<&Wallpaper>,
    ) -> Self {
        let (columns, rows) = (width as usize, height as usize);
        let background = background(columns, rows, &theme, wallpaper);
        Self {
            screen,
            width: width.cast_signed(),
            height: height.cast_signed(),
            theme,
            glass: blurred(&background, screen, width.cast_signed(), &theme),
            background,
            shown: Vec::new(),
            frames: BTreeMap::new(),
            thumbnails: BTreeMap::new(),
            cursor: None,
            notice: None,
            landing: None,
            clock: None,
            entrances: Vec::new(),
            departure: None,
            overlay_damage: Vec::new(),
            is_stale: true,
            spans: Spans::default(),
            row: vec![0; columns * PIXEL],
            line: vec![0; columns * PIXEL],
            wide: Vec::new(),
            sums: Vec::new(),
            layer: Vec::new(),
            layer_spans: Spans::default(),
        }
    }

    /// Ora della prossima immagine: da qui in poi finestre, menu e notifiche compaiono e scompaiono gradualmente, secondo il
    /// movimento scelto dall'utente.
    pub fn set_clock(&mut self, now: Duration) {
        self.clock = Some(now);
    }

    /// Vero se la prossima immagine sarà diversa anche senza altri cambiamenti.
    pub fn is_animating(&self) -> bool {
        !self.entrances.is_empty() || self.departure.is_some()
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// Sposta lo schermo rispetto agli altri. Pixel e ingrandimento restano gli stessi, e con loro lo sfondo.
    pub fn move_to(&mut self, x: i32, y: i32) {
        let area = &mut self.screen.area;
        (area.x, area.y) = (x, y);
        self.is_stale = true;
    }

    fn area(&self) -> Zone {
        Zone::new(0, 0, self.width, self.height)
    }

    /// Usa un altro tema. `wallpaper` manca se lo sfondo è quello di prima, e vale `Some(None)` se non si può
    /// leggere.
    pub fn set_theme(&mut self, theme: ResolvedTheme, wallpaper: Option<Option<&Wallpaper>>) {
        let was_transparent = self.glass.is_some() && wallpaper.is_none();
        self.theme = theme;
        self.frames.clear();
        // L'avviso si disegna di nuovo quando viene richiesto.
        self.notice = None;
        if let Some(wallpaper) = wallpaper {
            // Prima si libera quello di prima: due insieme possono non stare in memoria.
            self.background = Vec::new();
            let (columns, rows) = (self.width as usize, self.height as usize);
            self.background = background(columns, rows, &self.theme, wallpaper);
        }
        let is_solid = theme.theme.materials == theme.theme.materials.solid();
        if is_solid || !was_transparent {
            self.glass = blurred(&self.background, self.screen, self.width, &self.theme);
        }
        self.is_stale = true;
    }

    /// Ridisegna tutto alla prossima occasione, per esempio dopo aver cambiato memoria.
    pub fn invalidate(&mut self) {
        self.is_stale = true;
    }

    /// Mostra un puntatore sopra a tutto, con il punto che indica in `(x, y)`, in pixel. Serve agli schermi
    /// che non ne hanno uno proprio. Vero se è cambiato.
    pub fn set_cursor(&mut self, cursor: Option<(&CursorImage, (i32, i32))>) -> bool {
        let cursor = cursor.map(|(image, (x, y))| {
            let (left, top) = (
                x - image.spot.0.cast_signed(),
                y - image.spot.1.cast_signed(),
            );
            let side = CURSOR_SIDE.cast_signed();
            (image, Zone::new(left, top, left + side, top + side))
        });
        let current = self.cursor.as_ref().map(|(image, zone)| (image, *zone));
        if cursor == current {
            return false;
        }
        let zones = [current, cursor].into_iter().flatten();
        self.overlay_damage.extend(zones.map(|(_, zone)| zone));
        self.cursor = cursor.map(|(image, zone)| (image.clone(), zone));
        true
    }

    /// Mostra un avviso sopra alle finestre, in alto al centro, o lo toglie. Vero se è cambiato.
    pub fn set_notice(
        &mut self,
        text: Option<&str>,
        painter: &mut VelloEngine,
    ) -> Result<bool, String> {
        if self.notice.as_ref().map(|notice| notice.text.as_str()) == text {
            return Ok(false);
        }
        let scale = self.metrics().scale;
        let notice = text.map(|text| Notice::new(text, self.width, scale, &self.theme, painter));
        let notice = notice.transpose()?;
        let zones = [&self.notice, &notice].into_iter().flatten();
        self.overlay_damage.extend(zones.map(|notice| notice.zone));
        self.notice = notice;
        Ok(true)
    }

    /// Consegna a `write` ogni riga dell'ultima immagine, dall'alto: rosso, verde, blu e opacità. Va chiamata
    /// subito dopo [`Self::update`], finché le memorie dei programmi sono quelle.
    ///
    /// Puntatore, avviso e posto di una finestra trascinata non ne fanno parte: chi cattura vuole il contenuto dello schermo.
    /// Ciò che sta comparendo è già al suo posto.
    pub fn capture(&mut self, contents: &dyn Contents, mut write: impl FnMut(&[u8])) {
        let hidden = (self.cursor.take(), self.notice.take(), self.landing.take());
        let entrances: Vec<_> = self
            .shown
            .iter_mut()
            .map(|shown| shown.entrance.take())
            .collect();
        for y in 0..self.height {
            self.compose_row(contents, y, 0, self.width);
            write(&self.row);
        }
        (self.cursor, self.notice, self.landing) = hidden;
        for (shown, entrance) in self.shown.iter_mut().zip(entrances) {
            shown.entrance = entrance;
        }
    }

    /// Ripete, senza mostrarlo, il lavoro per comporre una riga ogni `interval` di uno schermo coperto da una finestra:
    /// serve a chi vuole misurarne il tempo.
    pub fn rehearse(&mut self, is_transparent: bool, interval: usize) {
        let glass = is_transparent.then(|| {
            let (width, height) = (self.width as usize, self.height as usize);
            Glass::plain(width, height)
        });
        // Lo sfondo fa le veci del contenuto, che in una finestra trasparente non è opaco.
        let opacity = if is_transparent { 230 } else { 255 };
        self.wide.resize(self.row.len(), 0);
        for y in (0..self.height).step_by(interval) {
            let start = (y * self.width) as usize * PIXEL;
            let row = &mut self.row;
            let length = row.len();
            row.copy_from_slice(&self.background[start..start + length]);
            for pixel in row.as_chunks_mut::<PIXEL>().0 {
                pixel[3] = opacity;
            }
            match &glass {
                Some(glass) => glass.fill(row, y, 0),
                None => make_opaque(row, [0; 3]),
            }
            swap_red_and_blue(row);
            self.wide.copy_from_slice(row);
        }
    }

    /// Porta lo schermo allo stato delle finestre. `changed` viene da [`WindowManager::compose`]. Le zone
    /// restituite sono quelle scritte in `output`.
    pub fn update(
        &mut self,
        manager: &WindowManager,
        changed: &[Changed],
        painter: &mut VelloEngine,
        contents: &dyn Contents,
        output: &mut dyn Output,
    ) -> Result<Damage, String> {
        let damage = self.prepare(manager, changed, painter, output)?;
        self.compose(&damage, contents, output);
        Ok(damage)
    }

    /// Prima metà di [`Self::update`]: posto delle finestre e cornici. Restituisce le zone da comporre, che
    /// [`Self::compose`] deve ricevere subito.
    pub fn prepare(
        &mut self,
        manager: &WindowManager,
        changed: &[Changed],
        painter: &mut VelloEngine,
        output: &dyn Output,
    ) -> Result<Damage, String> {
        let mut damage = Damage::default();
        self.refresh(manager, changed, painter, output, &mut damage)?;
        self.set_landing(manager.landing());
        for zone in self.overlay_damage.drain(..) {
            damage.add(zone, Zone::new(0, 0, self.width, self.height));
        }
        if core::mem::take(&mut self.is_stale) {
            damage.add(self.area(), self.area());
        }
        Ok(damage)
    }

    /// Scrive in `output` i pixel delle zone preparate.
    pub fn compose(&mut self, damage: &Damage, contents: &dyn Contents, output: &mut dyn Output) {
        for zone in damage.zones() {
            for y in zone.top..zone.bottom {
                self.compose_row(contents, y, zone.left, zone.right);
                let row = &mut self.row[..zone.width() as usize * PIXEL];
                swap_red_and_blue(row);
                if let Some(departure) = &self.departure {
                    departure.cover(row, y, zone.left);
                }
                let offset = (y * self.width + zone.left) as usize * PIXEL;
                output.write(offset, row);
            }
        }
    }

    fn set_landing(&mut self, bounds: Option<Bounds>) {
        let landing = bounds.and_then(|bounds| {
            let (x, y) = (self.screen.area.x, self.screen.area.y);
            Zone::new(
                self.pixels(bounds.x - x),
                self.pixels(bounds.y - y),
                self.pixels(bounds.right() - x),
                self.pixels(bounds.bottom() - y),
            )
            .intersection(self.area())
        });
        let [radius, border] =
            [LANDING_RADIUS, LANDING_BORDER].map(|side| self.pixels(side).max(1));
        let landing = landing.map(|zone| {
            let inner = Shape {
                zone: zone.grown(-border),
                radius: radius - border,
            };
            [Shape { zone, radius }, inner]
        });
        if self.landing != landing {
            let zones = [self.landing, landing].into_iter().flatten();
            self.overlay_damage
                .extend(zones.map(|[outer, _]| outer.zone));
            self.landing = landing;
        }
    }

    /// Confronta le finestre con quelle dell'ultima immagine e aggiorna le cornici.
    fn refresh(
        &mut self,
        manager: &WindowManager,
        changed: &[Changed],
        painter: &mut VelloEngine,
        output: &dyn Output,
        damage: &mut Damage,
    ) -> Result<(), String> {
        let area = self.area();
        let mut next: Vec<Shown> = Vec::new();
        let is_covered = manager.is_covered(self.screen);
        for window in manager.windows() {
            if is_covered && !window.is_panel() {
                continue;
            }
            let Some((shown, look)) = self.place(manager, window) else {
                continue;
            };
            let is_same_frame = shown.panel.is_some()
                || self
                    .frames
                    .get(&shown.key)
                    .is_some_and(|frame| frame.look == look);
            if !is_same_frame {
                let mut previous = self.frames.remove(&shown.key);
                let metrics = self.metrics();
                let (left, top) = (shown.outer.left, shown.outer.top);
                // Il puntatore passa spesso sui pulsanti: il resto della cornice non si ridisegna.
                let repainted = previous
                    .as_mut()
                    .and_then(|frame| metrics.repaint_buttons(frame, &look, painter).ok()?);
                let frame = if let (Some(zone), Some(frame)) = (repainted, previous) {
                    damage.add(zone.moved(left, top), area);
                    frame
                } else {
                    for zone in metrics.zones(&look) {
                        damage.add(zone.moved(left, top), area);
                    }
                    metrics.paint(look.clone(), painter).or_else(|_| {
                        // Un titolo che non si può disegnare riguarda solo chi l'ha scelto.
                        let title = String::new();
                        let mut frame = metrics.paint(
                            Look {
                                title,
                                drawn: None,
                                ..look.clone()
                            },
                            painter,
                        )?;
                        frame.look = look;
                        Ok::<_, String>(frame)
                    })?
                };
                self.frames.insert(shown.key, frame);
            }
            let panel = shown.key;
            let previews = manager.previews(panel);
            next.push(shown);
            next.extend(previews.filter_map(|(window, bounds, corner)| {
                self.preview(panel, window, bounds, self.hole(corner))
            }));
        }

        self.enter(&mut next, damage);
        self.leave(&next, manager.is_locked(), output, damage);

        // La stessa finestra può comparire intera e come anteprima, su schermi diversi o in momenti diversi.
        let find = |list: &[Shown], identity| {
            let mut list = list.iter();
            list.find(|shown| shown.identity() == identity).cloned()
        };
        for previous in &self.shown {
            if find(&next, previous.identity()).is_none_or(|shown| shown.reach != previous.reach) {
                damage.add(previous.reach, area);
            }
        }
        for shown in next.iter().filter(|shown| shown.entrance.is_some()) {
            damage.add(shown.whole(), area);
        }
        for shown in &next {
            match find(&self.shown, shown.identity()) {
                Some(previous)
                    if (previous.outer, previous.content, previous.preview)
                        == (shown.outer, shown.content, shown.preview) =>
                {
                    let areas = changed
                        .iter()
                        .filter(|changed| changed.window == shown.key)
                        .flat_map(|changed| &changed.areas);
                    for part in areas {
                        damage.add(shown.on_screen(*part), area);
                    }
                }
                _ => damage.add(shown.reach, area),
            }
        }
        // Dalla prima finestra che ha cambiato posto in poi può cambiare chi copre chi.
        let is_common =
            |list: &[Shown], identity| list.iter().any(|shown| shown.identity() == identity);
        let before = self
            .shown
            .iter()
            .filter(|shown| is_common(&next, shown.identity()));
        let after = next
            .iter()
            .filter(|shown| is_common(&self.shown, shown.identity()));
        let moved = before
            .zip(after)
            .skip_while(|(before, after)| before.identity() == after.identity());
        for (_, shown) in moved {
            damage.add(shown.reach, area);
        }

        self.frames
            .retain(|key, _| next.iter().any(|shown| shown.key == *key));
        self.shown = next;
        self.follow_previews(changed);
        Ok(())
    }

    /// Tiene i pixel delle anteprime che si vedono ancora, tranne dove le finestre sono cambiate.
    fn follow_previews(&mut self, changed: &[Changed]) {
        let mut previous = core::mem::take(&mut self.thumbnails);
        if self.is_stale {
            previous.clear();
        }
        let mut used = 0;
        for shown in &self.shown {
            let Some(preview) = &shown.preview else {
                continue;
            };
            let origin = Origin {
                source: shown.source,
                width: shown.content.width(),
                height: shown.content.height(),
                samples: preview.samples,
            };
            let kept = previous.remove(&shown.identity());
            let kept = kept.and_then(|mut kept| kept.follow(origin).then_some(kept));
            let thumbnail = if let Some(mut kept) = kept {
                let changed = changed.iter().filter(|changed| changed.window == shown.key);
                for part in changed.flat_map(|changed| &changed.areas) {
                    kept.forget(shown.on_screen(*part).moved(0, -shown.content.top));
                }
                kept
            } else if let Some(new) = Thumbnail::new(origin, used) {
                new
            } else {
                continue;
            };
            used += thumbnail.length();
            self.thumbnails.insert(shown.identity(), thumbnail);
        }
    }

    /// Fa comparire gradualmente le superfici che nell'ultima immagine non c'erano.
    fn enter(&mut self, next: &mut [Shown], damage: &mut Damage) {
        let Some(now) = self.clock else {
            return;
        };
        let scale = self.metrics().scale;
        let previous = core::mem::take(&mut self.entrances);
        for shown in next {
            let identity = shown.identity();
            let started = previous.iter().find(|(entering, _)| *entering == identity);
            let is_new = !self.shown.iter().any(|old| old.identity() == identity);
            let started = match started {
                Some((_, started)) => *started,
                None if is_new => now,
                None => continue,
            };
            let elapsed = now.saturating_sub(started);
            // Un'anteprima compare insieme alla superficie che la contiene.
            let duration = if shown.panel.is_some() || shown.preview.is_some() {
                base::MOTION_BASE
            } else {
                base::MOTION_SLOW
            };
            shown.entrance = Entrance::after(elapsed, duration, self.theme.motion, scale);
            if shown.entrance.is_some() {
                self.entrances.push((identity, started));
            }
        }
        // Ciò che si muoveva va ridisegnato, dov'era e dove arriva.
        let was_moving = self.shown.iter().filter(|shown| shown.entrance.is_some());
        for zone in was_moving.map(Shown::whole) {
            damage.add(zone, self.area());
        }
    }

    /// Fa scomparire gradualmente ciò che era nell'ultima immagine e in `next` non c'è più. Quando lo schermo si blocca
    /// non deve restare visibile nulla, nemmeno per un istante.
    fn leave(&mut self, next: &[Shown], is_locked: bool, output: &dyn Output, damage: &mut Damage) {
        let area = self.area();
        let last = self.departure.take();
        for zone in last.iter().flat_map(Departure::zones) {
            damage.add(zone, area);
        }
        let Some(now) = self.clock.filter(|_| !is_locked && !self.is_stale) else {
            return;
        };
        let is_gone = |old: &&Shown| next.iter().all(|shown| shown.identity() != old.identity());
        let gone = self.shown.iter().filter(is_gone).map(Shown::whole);
        let mut gone = gone.filter_map(|zone| zone.intersection(area)).peekable();
        if gone.peek().is_none() {
            let motion = self.theme.motion;
            self.departure = last.and_then(|mut last| last.advance(now, motion).then_some(last));
            return;
        }
        // Se qualcosa stava già scomparendo si prosegue da come si vede adesso.
        let zones = last.iter().flat_map(Departure::zones).chain(gone);
        self.departure = Departure::new(zones, self.width, output, now, self.theme.motion);
        for zone in self.departure.iter().flat_map(Departure::zones) {
            damage.add(zone, area);
        }
    }

    fn metrics(&self) -> Metrics<'_> {
        Metrics {
            theme: &self.theme,
            scale: f32::from(self.screen.scale.percent()) / 100.0,
        }
    }

    /// Pixel più vicino a una posizione in punti, rispetto all'inizio dello schermo.
    fn pixels(&self, points: i32) -> i32 {
        let scaled = i64::from(points) * i64::from(self.screen.scale.percent());
        (scaled + 50).div_euclid(100) as i32
    }

    /// Finestra rimpicciolita in `bounds`. `None` se non è visibile su questo schermo.
    fn preview(
        &self,
        panel: WindowKey,
        window: &Window,
        bounds: Bounds,
        hole: Option<Shape>,
    ) -> Option<Shown> {
        let source = window.content()?;
        let left = self.pixels(bounds.x - self.screen.area.x);
        let top = self.pixels(bounds.y - self.screen.area.y);
        let right = self.pixels(bounds.right() - self.screen.area.x);
        let bottom = self.pixels(bounds.bottom() - self.screen.area.y);
        let zone = Zone::new(left, top, right.max(left + 1), bottom.max(top + 1));
        zone.intersection(self.area())?;
        let shortest = zone.width().min(zone.height());
        Some(Shown {
            key: window.key(),
            outer: zone,
            content: zone,
            reach: zone,
            source,
            is_exact: false,
            panel: None,
            preview: Some(Preview {
                shape: Shape {
                    zone,
                    radius: self.pixels(PREVIEW_RADIUS).min(shortest / 2),
                },
                panel,
                hole,
                samples: (MAX_SAMPLES * 100 / i32::from(self.screen.scale.percent())).max(2),
            }),
            entrance: None,
        })
    }

    /// Angolo che un'anteprima lascia libero. Soltanto il suo vertice interno è arrotondato: gli altri stanno fuori
    /// dall'anteprima.
    fn hole(&self, corner: Bounds) -> Option<Shape> {
        if corner.width == 0 {
            return None;
        }
        let zone = Zone::new(
            self.pixels(corner.x - self.screen.area.x),
            self.pixels(corner.y - self.screen.area.y),
            self.pixels(corner.right() + PREVIEW_RADIUS - self.screen.area.x),
            self.pixels(corner.bottom() + PREVIEW_RADIUS - self.screen.area.y),
        );
        let radius = self.pixels(PREVIEW_RADIUS);
        Some(Shape { zone, radius })
    }

    /// Titolo disegnato dalla scrivania, se è adatto a questo schermo e alla dimensione dei testi.
    fn drawn_title(&self, window: &Window) -> Option<Arc<DrawnTitle>> {
        let height = self.metrics().title_line();
        let drawn = window.drawn_title()?;
        let is_right = drawn.scale == self.screen.scale && i32::from(drawn.height) == height;
        is_right.then(|| drawn.clone())
    }

    /// `None` se non è visibile su questo schermo.
    fn place(&self, manager: &WindowManager, window: &Window) -> Option<(Shown, Look)> {
        let source = window.content()?;
        let bounds = window.content_bounds();
        let size = source.layout.size();
        let left = self.pixels(bounds.x - self.screen.area.x);
        let top = self.pixels(bounds.y - self.screen.area.y);
        let title = window.title_bounds(style(&self.theme));
        let is_exact = source.scale == self.screen.scale;
        let (width, height) = if is_exact {
            (size.width().cast_signed(), size.height().cast_signed())
        } else {
            (
                self.pixels(bounds.right() - self.screen.area.x) - left,
                self.pixels(bounds.bottom() - self.screen.area.y) - top,
            )
        };
        let content = Zone::new(left, top, left + width.max(1), top + height.max(1));
        // A schermo intero il titolo sta davanti al contenuto, e la cornice comincia da lì.
        let outer = Zone {
            top: self.pixels(title.y - self.screen.area.y),
            ..content
        };
        let look = Look {
            title: window.title().into(),
            drawn: self.drawn_title(window),
            width: outer.width(),
            height: outer.height(),
            title_height: self.pixels(title.bottom() - self.screen.area.y) - outer.top,
            is_focused: manager.focused() == Some(window.key()),
            is_maximized: window.is_maximized(),
            is_full_screen: window.is_full_screen(),
            buttons: manager.title_buttons(window.key()),
            has_buttons_on_right: manager.style().has_buttons_on_right,
        };
        let panel = window.panel().map(|panel| {
            let (border, radius) = (panel.border.into(), panel.radius.into());
            let zone = content.grown(-self.pixels(border));
            Shape {
                zone,
                radius: self
                    .pixels(radius)
                    .min(zone.width() / 2)
                    .min(zone.height() / 2),
            }
        });
        let reach = if panel.is_some() {
            outer
        } else {
            let whole = Zone {
                top: outer.top.min(content.top),
                ..outer
            };
            whole.grown(self.metrics().margin(&look))
        };
        reach.intersection(self.area())?;
        let shown = Shown {
            key: window.key(),
            outer,
            content,
            reach,
            source,
            is_exact,
            panel,
            preview: None,
            entrance: None,
        };
        Some((shown, look))
    }

    /// Disegna in `self.row` i pixel della riga `y` da `start` a `end`.
    fn compose_row(&mut self, contents: &dyn Contents, y: i32, start: i32, end: i32) {
        let Self {
            shown,
            frames,
            thumbnails,
            spans,
            row,
            line,
            wide,
            sums,
            background,
            glass,
            theme,
            width,
            cursor,
            notice,
            landing,
            layer,
            layer_spans,
            ..
        } = self;
        let bytes =
            |span: Span| (span.start - start) as usize * PIXEL..(span.end - start) as usize * PIXEL;
        row[..(end - start) as usize * PIXEL].fill(0);
        spans.reset(start, end);
        if let Some((image, zone)) = cursor
            && (zone.top..zone.bottom).contains(&y)
        {
            let offset = |x: i32| ((y - zone.top) * zone.width() + x - zone.left) as usize * PIXEL;
            spans.cover(zone.left, zone.right, false, |span| {
                row[bytes(span)]
                    .copy_from_slice(&image.pixels[offset(span.start)..offset(span.end)]);
            });
        }
        if let Some(Notice { zone, pixels, .. }) = notice
            && (zone.top..zone.bottom).contains(&y)
        {
            let offset = |x: i32| ((y - zone.top) * zone.width() + x - zone.left) as usize * PIXEL;
            spans.cover(zone.left, zone.right, false, |span| {
                let source = &pixels[offset(span.start)..offset(span.end)];
                under(&mut row[bytes(span)], source);
            });
        }
        if let Some(shapes) = landing
            && let zone = shapes[0].zone
            && (zone.top..zone.bottom).contains(&y)
        {
            let Color { r, g, b, .. } = theme.theme.colors.accent;
            spans.cover(zone.left, zone.right, false, |span| {
                let source = &mut line[..(span.end - span.start) as usize * PIXEL];
                source.fill(0);
                make_opaque(source, [r, g, b]);
                mask(
                    source,
                    (span.start..span.end).map(|x| {
                        let [outer, inner] = shapes.map(|shape| shape.coverage(x, y));
                        let border = outer.saturating_sub(inner);
                        border + (u16::from(inner) * LANDING_OPACITY / 255) as u8
                    }),
                );
                under(&mut row[bytes(span)], source);
            });
        }
        let mut lines = Row {
            contents,
            frames,
            thumbnails,
            glass: glass.as_ref(),
            theme,
            line,
            wide,
            sums,
            start,
        };
        for window in shown.iter().rev() {
            if spans.is_done() {
                return;
            }
            let Some(Entrance { opacity, shift }) = window.entrance else {
                lines.draw(window, y, 255, spans, row);
                continue;
            };
            let zone = window.whole();
            let (left, right) = (zone.left.max(start), zone.right.min(end));
            if !(zone.top..zone.bottom).contains(&y) || y < shift || left >= right {
                continue;
            }
            if opacity == 0 {
                // Non si vede ancora: intanto si calcola l'anteprima, così la prossima immagine costa meno.
                lines.prepare(window, y - shift);
                continue;
            }
            if window.panel.is_some() || window.preview.is_some() {
                lines.draw(window, y - shift, opacity, spans, row);
                continue;
            }
            // Una finestra ha più parti: da sola in una riga a parte, che poi si unisce tutta con la stessa opacità.
            layer.resize(row.len(), 0);
            layer_spans.reset(left, right);
            let whole = Span {
                start: left,
                end: right,
                is_empty: true,
            };
            layer[bytes(whole)].fill(0);
            lines.draw(window, y - shift, 255, layer_spans, layer);
            fade(&mut layer[bytes(whole)], opacity);
            spans.cover(left, right, false, |span| {
                under(&mut row[bytes(span)], &layer[bytes(span)]);
            });
        }
        spans.cover(start, end, true, |span| {
            let offset = |x: i32| (y * *width + x) as usize * PIXEL;
            let source = &background[offset(span.start)..offset(span.end)];
            let target = &mut row[bytes(span)];
            if span.is_empty {
                target.copy_from_slice(source);
            } else {
                under(target, source);
            }
        });
    }
}

impl Row<'_> {
    /// Calcola la riga `y` di un'anteprima senza disegnarla.
    fn prepare(&mut self, window: &Shown, y: i32) {
        let Zone { top, bottom, .. } = window.content;
        if let Some(Preview { samples, .. }) = window.preview
            && let Some(thumbnail) = self.thumbnails.get_mut(&window.identity())
            && (top..bottom).contains(&y)
        {
            let (contents, wide, sums) = (self.contents, &mut *self.wide, &mut *self.sums);
            thumbnail.row(y - top, |row| {
                window.read_small(contents, (0, y - top), samples, row, wide, sums);
            });
        }
    }

    /// Disegna la riga `y` di una superficie in `row`, dove `spans` non è ancora completo. `opacity` vale per
    /// superfici della scrivania e anteprime.
    fn draw(&mut self, window: &Shown, y: i32, opacity: u8, spans: &mut Spans, row: &mut [u8]) {
        let Self {
            contents,
            frames,
            thumbnails,
            glass,
            theme,
            line,
            wide,
            sums,
            start,
        } = self;
        let (contents, start) = (*contents, *start);
        let bytes =
            |span: Span| (span.start - start) as usize * PIXEL..(span.end - start) as usize * PIXEL;
        if let Some(shape) = &window.panel {
            let Zone { left, top, .. } = window.content;
            if y < top || y >= window.content.bottom {
                return;
            }
            spans.cover(left, window.content.right, false, |span| {
                let source = &mut line[..(span.end - span.start) as usize * PIXEL];
                window.read(contents, y - top, span.start - left, source, wide);
                if let Some(glass) = glass {
                    glass.fill_shape(source, y, span.start, shape);
                }
                fade(source, opacity);
                under(&mut row[bytes(span)], source);
            });
            return;
        }
        if let Some(Preview {
            shape,
            hole,
            samples,
            ..
        }) = &window.preview
        {
            let Zone { left, top, .. } = window.content;
            if y < top || y >= window.content.bottom {
                return;
            }
            let Color { r, g, b, .. } = theme.theme.colors.surface;
            spans.cover(left, window.content.right, false, |span| {
                let source = &mut line[..(span.end - span.start) as usize * PIXEL];
                let start = span.start - left;
                if let Some(thumbnail) = thumbnails.get_mut(&window.identity()) {
                    let row = thumbnail.row(y - top, |row| {
                        window.read_small(contents, (0, y - top), *samples, row, wide, sums);
                    });
                    source.copy_from_slice(&row[start as usize * PIXEL..][..source.len()]);
                } else {
                    window.read_small(contents, (start, y - top), *samples, source, wide, sums);
                }
                make_opaque(source, [r, g, b]);
                // Lontano dagli angoli la riga è intera.
                if (y - shape.zone.top).min(shape.zone.bottom - 1 - y) < shape.radius {
                    mask(source, (span.start..span.end).map(|x| shape.coverage(x, y)));
                }
                if let Some(hole) = hole.filter(|hole| y >= hole.zone.top) {
                    mask(
                        source,
                        (span.start..span.end).map(|x| 255 - hole.coverage(x, y)),
                    );
                }
                fade(source, opacity);
                under(&mut row[bytes(span)], source);
            });
            return;
        }
        let Some(frame) = frames.get(&window.key) else {
            return;
        };
        let Zone { left, top, .. } = window.outer;
        let shape = Shape {
            zone: window.outer,
            radius: frame.radius,
        };
        // Il contenuto pensa a sé.
        let title_end = top + frame.look.title_height;
        let title_glass = glass.as_ref().filter(|_| y < title_end);
        for strip in &frame.strips {
            let zone = strip.zone.moved(left, top);
            if y < zone.top || y >= zone.bottom {
                continue;
            }
            let mut draw = |span: Span| {
                let target = &mut row[bytes(span)];
                let read = |target: &mut [u8]| {
                    strip.read(y - top, span.start - left, target);
                    if let Some(glass) = title_glass {
                        glass.fill_shape(target, y, span.start, &shape);
                    }
                };
                if span.is_empty {
                    read(target);
                } else {
                    let source = &mut line[..target.len()];
                    read(source);
                    under(target, source);
                }
            };
            let opaque = frame.opaque.moved(left, top);
            if y >= opaque.top && y < opaque.bottom && opaque.left < opaque.right {
                spans.cover(zone.left, opaque.left, false, &mut draw);
                spans.cover(opaque.left, opaque.right, true, &mut draw);
                spans.cover(opaque.right, zone.right, false, &mut draw);
            } else {
                spans.cover(zone.left, zone.right, false, &mut draw);
            }
        }
        let content = window.content;
        if y < content.top || y >= content.bottom {
            return;
        }
        let Color { r, g, b, .. } = theme.theme.colors.surface;
        let mut draw = |span: Span, coverage: Option<&dyn Fn(i32) -> u8>| {
            let source = &mut line[..(span.end - span.start) as usize * PIXEL];
            window.read(
                contents,
                y - content.top,
                span.start - content.left,
                source,
                wide,
            );
            match glass {
                Some(glass) => glass.fill(source, y, span.start),
                None => make_opaque(source, [r, g, b]),
            }
            if let Some(coverage) = coverage {
                mask(source, (span.start..span.end).map(coverage));
            }
            let target = &mut row[bytes(span)];
            if span.is_empty {
                target.copy_from_slice(source);
            } else {
                under(target, source);
            }
        };
        let radius = frame.radius;
        let corner = y - (content.bottom - radius);
        let round = if corner >= 0 { radius } else { 0 };
        let (first, last) = (content.left + round, content.right - round);
        spans.cover(content.left, first, false, |span| {
            draw(span, Some(&|x| frame.corner(x - content.left, corner)));
        });
        spans.cover(first, last, true, |span| draw(span, None));
        spans.cover(last, content.right, false, |span| {
            draw(span, Some(&|x| frame.corner(content.right - 1 - x, corner)));
        });
    }
}

impl Shown {
    /// Zona che occupa adesso, se si sta muovendo.
    fn whole(&self) -> Zone {
        let shift = self.entrance.map_or(0, |entrance| entrance.shift);
        Zone {
            bottom: self.reach.bottom + shift,
            ..self.reach
        }
    }

    /// Distingue una finestra dalle sue anteprime: la stessa può stare insieme nel dock e nella panoramica.
    fn identity(&self) -> Identity {
        (self.key, self.preview.map(|preview| preview.panel))
    }

    /// Posizione sullo schermo di una parte dell'immagine del programma.
    fn on_screen(&self, part: Area) -> Zone {
        let size = self.source.layout.size();
        let zone = Zone::new(
            part.x.cast_signed(),
            part.y.cast_signed(),
            (part.x + part.size.width()).cast_signed(),
            (part.y + part.size.height()).cast_signed(),
        );
        if self.is_exact {
            return zone.moved(self.content.left, self.content.top);
        }
        let scaled = |value: i32, to: i32, from: u32| {
            (i64::from(value) * i64::from(to) / i64::from(from)) as i32
        };
        let (width, height) = (self.content.width(), self.content.height());
        Zone::new(
            scaled(zone.left, width, size.width()),
            scaled(zone.top, height, size.height()),
            scaled(zone.right, width, size.width()),
            scaled(zone.bottom, height, size.height()),
        )
        // Ogni pixel dello schermo prende il colore del più vicino.
        .grown(1)
        .moved(self.content.left, self.content.top)
        .intersection(self.content)
        .unwrap_or_default()
    }

    /// Come [`Self::read`] per un'anteprima: ogni pixel è la media di quelli che rappresenta, così i testi restano
    /// riconoscibili.
    fn read_small(
        &self,
        contents: &dyn Contents,
        (x, y): (i32, i32),
        limit: i32,
        target: &mut [u8],
        wide: &mut Vec<u8>,
        sums: &mut Vec<u16>,
    ) {
        let Content {
            memory,
            image,
            layout,
            ..
        } = self.source;
        let size = layout.size();
        let (width, height) = (self.content.width(), self.content.height());
        let samples = |from: u32, to: i32| {
            let ratio = from.div_ceil(to.cast_unsigned()).cast_signed();
            ratio.clamp(1, limit)
        };
        let (across, down) = (samples(size.width(), width), samples(size.height(), height));
        let columns = Samples::new(size.width(), width * across);
        let rows = Samples::new(size.height(), height * down);
        let pixels = target.as_chunks_mut::<PIXEL>().0;
        let count = pixels.len() as i32;
        let first = columns.position(x * across);
        let last = columns.position((x + count) * across - 1);
        wide.resize((last - first + 1) * PIXEL, 0);
        sums.clear();
        sums.resize(pixels.len() * PIXEL, 0);
        for sample in 0..down {
            let row = rows.position(y * down + sample);
            let offset = layout.offset(image) + row * layout.stride() + first * PIXEL;
            contents.read(memory, offset, wide);
            let source = wide.as_chunks::<PIXEL>().0;
            let mut columns = columns.from(x * across);
            for sum in sums.as_chunks_mut::<PIXEL>().0 {
                for column in columns.by_ref().take(across as usize) {
                    let color = source[column - first];
                    for (sum, value) in sum.iter_mut().zip(color) {
                        *sum += u16::from(value);
                    }
                }
            }
        }
        // Divide senza divisioni: con somme sotto 4096 e fino a sedici campioni il risultato è esatto.
        let share = 65536 / (across * down).cast_unsigned() + 1;
        for (pixel, sum) in pixels.iter_mut().zip(sums.as_chunks::<PIXEL>().0) {
            *pixel = sum.map(|sum| ((u32::from(sum) * share) >> 16) as u8);
        }
    }

    /// Legge i pixel della riga `y` del contenuto a partire da `x`.
    fn read(&self, contents: &dyn Contents, y: i32, x: i32, target: &mut [u8], wide: &mut Vec<u8>) {
        let Content {
            memory,
            image,
            layout,
            ..
        } = self.source;
        let offset = |x: usize, y: usize| layout.offset(image) + y * layout.stride() + x * PIXEL;
        if self.is_exact {
            contents.read(memory, offset(x as usize, y as usize), target);
            return;
        }
        let nearest = |index: i32, count: i32, limit: u32| {
            let center = (2 * i64::from(index) + 1) * i64::from(limit) / (2 * i64::from(count));
            center as usize
        };
        let size = layout.size();
        let column = |x: i32| nearest(x, self.content.width(), size.width());
        let row = nearest(y, self.content.height(), size.height());
        let pixels = target.as_chunks_mut::<PIXEL>().0;
        let first = column(x);
        let last = column(x + pixels.len() as i32 - 1);
        wide.resize((last - first + 1) * PIXEL, 0);
        contents.read(memory, offset(first, row), wide);
        let source = wide.as_chunks::<PIXEL>().0;
        for (x, pixel) in (x..).zip(pixels) {
            *pixel = source[column(x) - first];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_the_same_with_and_without_divisions() {
        for (limit, count) in [(3200, 736), (400, 1600), (1, 1), (1367, 1366), (7680, 97)] {
            let samples = Samples::new(limit, count);
            for start in [0, count / 3] {
                let expected = (start..count).map(|index| samples.position(index));
                let found = samples.from(start).take((count - start) as usize);
                assert!(found.eq(expected), "{limit} {count}");
            }
            assert!(samples.position(count - 1) < limit as usize);
        }
    }
}
