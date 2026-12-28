//! Schermi di una scheda grafica e ciò che mostrano.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_compositor::{Canvas, Contents, CursorImage, Output, Wallpaper, arrange, draw_cursor};
use nova_display_protocol::{Cursor, Point, Scale, ScreenInfo, TransparencyCost};
use nova_program::files::{Folder, Options};
use nova_renderer::VelloEngine;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_screen::{Area, CURSOR_LENGTH, Description, Size};
use nova_screen_client::{Card, ScreenError};
use nova_theme::ResolvedTheme;
use nova_window_manager::{Changed, Screen, WindowManager};

use crate::server::Problem;

/// Per misurare la trasparenza basta una riga ogni tanto, più di una volta.
const INTERVAL: u32 = 4;
const REHEARSALS: usize = 3;
const PAGE: usize = 4096;
/// Byte letti dal disco con ogni richiesta.
const TRANSFER: usize = 256 << 10;
/// Byte di uno sfondo.
const MAX_WALLPAPER: u64 = 16 << 20;
/// Byte che uno schermo in più deve lasciare liberi: cornici, testi e immagini in preparazione.
const WORKING_MEMORY: usize = 16 << 20;
/// Immagini al secondo se lo schermo non le indica, in millesimi.
const DEFAULT_REFRESH: u32 = 60_000;
/// Chi possedeva gli schermi può averli appena lasciati.
const BUSY_LIMIT: Duration = Duration::from_secs(5);
const BUSY_DELAY: Duration = Duration::from_millis(10);

/// Uno schermo collegato.
struct Surface {
    /// Numero per la scheda.
    number: u32,
    description: Description,
    canvas: Canvas,
    memory: SharedMemory,
    mapping: Memory,
    /// La scheda in uso ha già questa memoria, e non la accetta una seconda volta.
    is_attached: bool,
}

struct Memory(Mapping);

impl Output for Memory {
    fn read(&self, offset: usize, target: &mut [u8]) {
        self.0.read(offset, target);
    }

    fn write(&mut self, offset: usize, pixels: &[u8]) {
        self.0.write(offset, pixels);
    }
}

/// Scheda grafica in uso.
struct Driver {
    card: Card,
    /// Segnalato quando cambia uno schermo.
    changes: Event,
}

/// Puntatore del mouse.
struct Pointer {
    /// Immagine disegnata, con la forma e l'ingrandimento a cui corrisponde.
    image: Option<(Cursor, Scale, CursorImage)>,
    /// Consegnata alla scheda per i puntatori che mostra da sola.
    memory: SharedMemory,
    mapping: Mapping,
    /// La scheda ha l'immagine attuale.
    is_given: bool,
    /// Schermo e pixel in cui la scheda lo mostra.
    place: Option<(u32, u32, u32)>,
}

/// Esito di [`Screens::draw`].
#[derive(Default)]
pub(crate) struct Drawn {
    /// Una superficie sta ancora comparendo.
    pub(crate) is_animating: bool,
    /// Tempo trascorso prima di comporre i pixel.
    pub(crate) preparation: Duration,
    /// Tempo trascorso in attesa della scheda.
    pub(crate) delivery: Duration,
    pub(crate) pixels: u64,
}

pub(crate) struct Screens {
    driver: Option<Driver>,
    surfaces: Vec<Surface>,
    pointer: Pointer,
    /// Assente se il sistema parte dal supporto di installazione: resta il colore del tema.
    wallpapers: Option<Folder>,
    theme: ResolvedTheme,
    /// Percentuale con cui l'utente ingrandisce tutto.
    zoom: u16,
    is_asleep: bool,
    /// Assente finché nessuno la chiede, e dopo ogni cambiamento degli schermi.
    cost: Option<TransparencyCost>,
}

impl Screens {
    pub(crate) fn new(wallpapers: Option<Channel>, theme: ResolvedTheme) -> Result<Self, Problem> {
        let memory = SharedMemory::new(CURSOR_LENGTH.next_multiple_of(PAGE))?;
        Ok(Self {
            driver: None,
            surfaces: Vec::new(),
            pointer: Pointer {
                image: None,
                mapping: memory.map(true)?,
                memory,
                is_given: false,
                place: None,
            },
            wallpapers: wallpapers
                .map(|folder| Folder::new(folder, TRANSFER))
                .transpose()
                .map_err(|_| Problem::Files)?,
            theme,
            zoom: 100,
            is_asleep: false,
            cost: None,
        })
    }

    /// Vero se dopo serve [`Self::refresh`].
    pub(crate) fn set_zoom(&mut self, zoom: u16) -> bool {
        core::mem::replace(&mut self.zoom, zoom) != zoom
    }

    /// Cambia tema, e con esso lo sfondo.
    pub(crate) fn set_theme(&mut self, theme: ResolvedTheme) {
        if theme == self.theme {
            return;
        }
        let has_new_wallpaper = theme.theme.id != self.theme.theme.id;
        self.theme = theme;
        // Senza schermi non serve ancora.
        let wallpaper = (has_new_wallpaper && !self.surfaces.is_empty())
            .then(|| read_wallpaper(&mut self.wallpapers, &self.theme));
        for surface in &mut self.surfaces {
            let wallpaper = wallpaper.as_ref().map(Option::as_ref);
            surface.canvas.set_theme(theme, wallpaper);
        }
    }

    pub(crate) fn has_driver(&self) -> bool {
        self.driver.is_some()
    }

    /// Oggetti da attendere: il primo è l'avviso di un cambiamento, vedere [`Self::refresh`].
    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        let driver = self.driver.as_ref();
        driver
            .into_iter()
            .flat_map(|driver| [&driver.changes.0, &driver.card.channel().0])
    }

    /// Tempo tra due immagini: quello dello schermo più veloce.
    pub(crate) fn period(&self) -> Duration {
        let refresh = |surface: &Surface| match surface.description.refresh {
            0 => DEFAULT_REFRESH,
            refresh => refresh,
        };
        let refresh = self.surfaces.iter().map(refresh).max();
        Duration::from_micros(1_000_000_000 / u64::from(refresh.unwrap_or(DEFAULT_REFRESH)))
    }

    /// Prende gli schermi di una scheda.
    pub(crate) fn connect(
        &mut self,
        channel: Channel,
        windows: &mut WindowManager,
    ) -> Result<(), Problem> {
        let card = Card::new(channel);
        let end = nova_rt::now() + BUSY_LIMIT;
        let changes = loop {
            match card.open() {
                Err(ScreenError::Busy) if nova_rt::now() < end => nova_rt::sleep(BUSY_DELAY)?,
                Ok(changes) => break changes,
                Err(error) => {
                    log!("Schermi non disponibili: {error:?}");
                    return Ok(());
                }
            }
        };
        self.driver = Some(Driver { card, changes });
        for surface in &mut self.surfaces {
            surface.is_attached = false;
        }
        self.pointer.is_given = false;
        self.pointer.place = None;
        self.refresh(windows)
    }

    /// Il driver si è interrotto o non risponde come dovrebbe. Le finestre restano, in attesa di un nuovo collegamento.
    /// `cause` dice durante quale richiesta.
    fn lose(&mut self, cause: &str) {
        log!("Driver degli schermi perso: {cause}");
        self.driver = None;
    }

    /// Vero se la scheda ha chiuso il canale: non invia mai messaggi di propria iniziativa.
    pub(crate) fn check(&mut self) {
        if let Some(driver) = &self.driver
            && !matches!(
                driver.card.channel().receive(&mut [], Some(Duration::ZERO)),
                Err(CallError::TimedOut)
            )
        {
            self.lose("canale chiuso");
        }
    }

    /// Legge di nuovo quali schermi sono collegati e affida a ciascuno la propria immagine.
    pub(crate) fn refresh(&mut self, windows: &mut WindowManager) -> Result<(), Problem> {
        let Some(driver) = &self.driver else {
            return Ok(());
        };
        self.cost = None;
        let descriptions = match describe(&driver.card) {
            Ok(descriptions) => descriptions,
            Err(error) => {
                self.lose(&alloc::format!("descrizione, {error:?}"));
                return Ok(());
            }
        };
        let is_connected = !descriptions.is_empty();
        let mut previous = core::mem::take(&mut self.surfaces);
        // Prima di chiedere memoria si libera quella degli schermi scollegati o cambiati, anche nel driver.
        previous.retain(|surface| {
            let is_same = |(number, description): &(u32, Description)| {
                let Description {
                    width,
                    height,
                    width_mm,
                    ..
                } = *description;
                let scale = arrange(None, width, height, width_mm, self.zoom).scale;
                *number == surface.number
                    && (width, height) == (surface.description.width, surface.description.height)
                    && scale == surface.canvas.screen().scale
            };
            let is_kept = descriptions.iter().any(is_same);
            if !is_kept {
                // Per uno schermo scollegato il driver può averlo già fatto.
                let _ = driver.card.detach(surface.number);
            }
            is_kept
        });
        let mut wallpaper = None;
        let mut screens: Vec<Screen> = Vec::new();
        for (number, description) in descriptions {
            let Description {
                width,
                height,
                width_mm,
                ..
            } = description;
            let screen = arrange(screens.last().copied(), width, height, width_mm, self.zoom);
            let known = previous.iter().position(|surface| surface.number == number);
            let mut surface = match known {
                // Non serve ripetere la lettura dello sfondo.
                Some(index) => {
                    let mut surface = previous.swap_remove(index);
                    surface.canvas.move_to(screen.area.x, screen.area.y);
                    surface
                }
                None => {
                    let image = wallpaper
                        .get_or_insert_with(|| read_wallpaper(&mut self.wallpapers, &self.theme));
                    let surface =
                        Surface::new(number, description, screen, self.theme, image.as_ref());
                    // Gli altri schermi devono restare utilizzabili.
                    let Some(surface) = surface else {
                        log!(
                            "Schermo {} non usato: troppo grande per la memoria",
                            number + 1
                        );
                        continue;
                    };
                    log!(
                        "Schermo {}: {width}x{height} a {} Hz, ingrandimento {}%",
                        number + 1,
                        description.refresh.div_ceil(1000),
                        screen.scale.percent()
                    );
                    surface
                }
            };
            surface.description = description;
            surface.canvas.invalidate();
            screens.push(screen);
            self.surfaces.push(surface);
        }
        if self.surfaces.is_empty() && is_connected {
            return Err(Problem::Screen);
        }
        self.is_asleep = false;
        self.attach();
        if screens != windows.screens() {
            log!("Schermi in uso: {}", screens.len());
            windows.set_screens(screens);
        }
        Ok(())
    }

    /// Consegna alla scheda la memoria degli schermi che non l'hanno ancora: mostrano subito l'ultima immagine che
    /// contiene. Un avviso può arrivare anche senza che le dimensioni siano cambiate.
    fn attach(&mut self) {
        let Some(driver) = &self.driver else {
            return;
        };
        let mut missing = self.surfaces.iter_mut();
        let result = missing.try_for_each(|surface| {
            if !surface.is_attached {
                let Description { width, height, .. } = surface.description;
                let size = Size { width, height };
                driver.card.attach(surface.number, size, &surface.memory)?;
                surface.is_attached = true;
            }
            Ok(())
        });
        if let Err::<(), ScreenError>(error) = result {
            self.lose(&alloc::format!("consegna dell'immagine, {error:?}"));
        }
    }

    /// Spegne o riaccende gli schermi. Da spenti le immagini si preparano lo stesso, così al ritorno sono già giuste.
    /// Vero se è cambiato qualcosa.
    pub(crate) fn set_asleep(&mut self, is_asleep: bool) -> bool {
        if self.is_asleep == is_asleep {
            return false;
        }
        let Some(driver) = &self.driver else {
            return false;
        };
        self.is_asleep = is_asleep;
        log!("Schermi {}", if is_asleep { "spenti" } else { "riaccesi" });
        if is_asleep {
            // La scheda toglie anche il puntatore.
            self.pointer.is_given = false;
            self.pointer.place = None;
            let mut surfaces = self.surfaces.iter_mut();
            let result = surfaces.try_for_each(|surface| {
                surface.is_attached = false;
                driver.card.detach(surface.number)
            });
            if let Err(error) = result {
                self.lose(&alloc::format!("spegnimento, {error:?}"));
            }
        } else {
            self.attach();
        }
        true
    }

    /// Mostra il puntatore in una posizione, o lo nasconde. Restituisce vero se per vederlo va ridisegnato lo
    /// schermo, perché la scheda non ne ha uno proprio.
    pub(crate) fn point(
        &mut self,
        cursor: Option<Cursor>,
        position: Point,
        painter: &mut VelloEngine,
    ) -> Result<bool, Problem> {
        let Self {
            driver: Some(driver),
            surfaces,
            pointer,
            ..
        } = self
        else {
            return Ok(false);
        };
        let place = |value: i32, start: i32, scale: Scale| {
            let points = i64::from(value) - i64::from(start) * i64::from(Point::UNIT);
            let pixels = points * i64::from(scale.percent());
            pixels.div_euclid(100 * i64::from(Point::UNIT)) as i32
        };
        let target = surfaces.iter().position(|surface| {
            let area = surface.canvas.screen().area;
            (area.x..area.right()).contains(&position.x.div_euclid(Point::UNIT))
                && (area.y..area.bottom()).contains(&position.y.div_euclid(Point::UNIT))
        });
        let mut is_stale = false;
        let mut shown = None;
        if let (Some(cursor), Some(index)) = (cursor, target) {
            let surface = &mut surfaces[index];
            let Screen { area, scale } = surface.canvas.screen();
            let is_same =
                |(kind, size, _): &(Cursor, Scale, CursorImage)| (*kind, *size) == (cursor, scale);
            if !pointer.image.as_ref().is_some_and(is_same) {
                let image = draw_cursor(cursor, scale, painter).map_err(Problem::Drawing)?;
                pointer.image = image.map(|image| (cursor, scale, image));
                pointer.is_given = false;
            }
            let (x, y) = (
                place(position.x, area.x, scale),
                place(position.y, area.y, scale),
            );
            if let Some((_, _, image)) = &pointer.image {
                if surface.description.has_cursor {
                    shown = Some((surface.number, x.cast_unsigned(), y.cast_unsigned()));
                } else {
                    is_stale |= surface.canvas.set_cursor(Some((image, (x, y))));
                }
            }
        }
        for (index, surface) in surfaces.iter_mut().enumerate() {
            if cursor.is_none() || target != Some(index) {
                is_stale |= surface.canvas.set_cursor(None);
            }
        }
        if pointer.place == shown && (pointer.is_given || shown.is_none()) {
            return Ok(is_stale);
        }
        let is_done = match (shown, &pointer.image) {
            (Some((screen, x, y)), Some((_, _, image))) => {
                let is_given = pointer.is_given || {
                    let mut pixels = image.pixels.clone();
                    for pixel in pixels.as_chunks_mut::<4>().0 {
                        pixel.swap(0, 2);
                    }
                    pointer.mapping.write(0, &pixels);
                    let (x, y) = image.spot;
                    driver.card.set_cursor(&pointer.memory, x, y).is_ok()
                };
                is_given && driver.card.move_cursor(screen, x, y).is_ok()
            }
            _ => driver.card.hide_cursor().is_ok(),
        };
        // Un errore del solo puntatore non toglie lo schermo: la prossima richiesta dirà se il driver c'è.
        pointer.is_given = is_done && shown.is_some();
        pointer.place = shown;
        Ok(is_stale)
    }

    /// Dimensioni di uno schermo, nell'ordine di [`WindowManager::screens`].
    pub(crate) fn pixels(&self, index: usize) -> Option<nova_display_protocol::Size> {
        let Description { width, height, .. } = self.surfaces.get(index)?.description;
        nova_display_protocol::Size::new(width, height)
    }

    /// Schermi in uso, per chi li mostra all'utente.
    pub(crate) fn infos(&self) -> impl Iterator<Item = ScreenInfo> {
        (0..ScreenInfo::MAX)
            .zip(&self.surfaces)
            .filter_map(|(index, surface)| {
                let Description {
                    width,
                    height,
                    refresh,
                    ..
                } = surface.description;
                Some(ScreenInfo {
                    index,
                    size: nova_display_protocol::Size::new(width, height)?,
                    refresh,
                    scale: surface.canvas.screen().scale,
                })
            })
    }

    /// Consegna le righe dell'ultima immagine di uno schermo, subito dopo [`Self::draw`].
    pub(crate) fn capture(
        &mut self,
        index: usize,
        contents: &dyn Contents,
        write: impl FnMut(&[u8]),
    ) {
        if let Some(surface) = self.surfaces.get_mut(index) {
            surface.canvas.capture(contents, write);
        }
    }

    /// Mostra o toglie l'avviso che un programma sta leggendo lo schermo. Vero se è cambiato.
    pub(crate) fn set_notice(
        &mut self,
        text: Option<&str>,
        painter: &mut VelloEngine,
    ) -> Result<bool, Problem> {
        let mut is_changed = false;
        for surface in &mut self.surfaces {
            let result = surface.canvas.set_notice(text, painter);
            is_changed |= result.map_err(Problem::Drawing)?;
        }
        Ok(is_changed)
    }

    /// Quanto costa la trasparenza su questi schermi. La prima volta la misura, e lo schermo resta fermo per il tempo
    /// di qualche immagine.
    pub(crate) fn transparency_cost(&mut self) -> TransparencyCost {
        if let Some(cost) = self.cost {
            return cost;
        }
        let mut best = [Duration::MAX; 2];
        // I due casi si alternano, e di ognuno conta la volta in cui il computer era meno occupato.
        for _ in 0..REHEARSALS {
            for (best, is_transparent) in best.iter_mut().zip([false, true]) {
                let started = nova_rt::now();
                for surface in &mut self.surfaces {
                    surface.canvas.rehearse(is_transparent, INTERVAL as usize);
                }
                *best = nova_rt::now().saturating_sub(started).min(*best);
            }
        }
        let [without, with] = best.map(|time| time * INTERVAL);
        // Il resto del tempo tra due immagini serve ai programmi.
        let limit = self.period() / 2;
        log!("Trasparenza: {with:?} invece di {without:?} per immagine, limite {limit:?}");
        let cost = TransparencyCost {
            without,
            with,
            limit,
        };
        self.cost = Some(cost);
        cost
    }

    /// Porta ogni schermo allo stato delle finestre.
    pub(crate) fn draw(
        &mut self,
        now: Duration,
        windows: &WindowManager,
        changed: &[Changed],
        painter: &mut VelloEngine,
        contents: &dyn Contents,
    ) -> Result<Drawn, Problem> {
        let mut drawn = Drawn::default();
        for index in 0..self.surfaces.len() {
            let Surface {
                number,
                canvas,
                mapping,
                ..
            } = &mut self.surfaces[index];
            canvas.set_clock(now);
            let started = nova_rt::now();
            let damage = canvas
                .prepare(windows, changed, painter, mapping)
                .map_err(Problem::Drawing)?;
            drawn.preparation += nova_rt::now().saturating_sub(started);
            canvas.compose(&damage, contents, mapping);
            drawn.is_animating |= canvas.is_animating();
            let Some(driver) = self.driver.as_ref().filter(|_| !self.is_asleep) else {
                continue;
            };
            let started = nova_rt::now();
            let result = damage.zones().iter().try_for_each(|zone| {
                let area = Area {
                    x: zone.left.cast_unsigned(),
                    y: zone.top.cast_unsigned(),
                    width: zone.width().cast_unsigned(),
                    height: zone.height().cast_unsigned(),
                };
                drawn.pixels += u64::from(area.width) * u64::from(area.height);
                driver.card.show(*number, area)
            });
            drawn.delivery += nova_rt::now().saturating_sub(started);
            if let Err(error) = result {
                self.lose(&alloc::format!("aggiornamento, {error:?}"));
            }
        }
        Ok(drawn)
    }
}

impl Surface {
    /// `None` se manca la memoria.
    fn new(
        number: u32,
        description: Description,
        screen: Screen,
        theme: ResolvedTheme,
        wallpaper: Option<&Wallpaper>,
    ) -> Option<Self> {
        let Description { width, height, .. } = description;
        let length = Size { width, height }.length()?;
        let memory = SharedMemory::new(length.next_multiple_of(PAGE)).ok()?;
        let mapping = Memory(memory.map(true).ok()?);
        // Lo sfondo occupa quanto l'immagine. Se non ci sta, o se non resta posto per il lavoro ordinario, il
        // programma si interromperebbe.
        Vec::<u8>::new()
            .try_reserve_exact(length.checked_add(WORKING_MEMORY)?)
            .ok()?;
        Some(Self {
            number,
            description,
            canvas: Canvas::new(screen, (width, height), theme, wallpaper),
            mapping,
            memory,
            is_attached: false,
        })
    }
}

/// Numero e descrizione degli schermi collegati.
fn describe(card: &Card) -> Result<Vec<(u32, Description)>, ScreenError> {
    let first = card.describe(0)?;
    let mut found = vec![(0, first)];
    for number in 1..first.screens {
        found.push((number, card.describe(number)?));
    }
    found.retain(|(_, description)| description.is_connected());
    Ok(found)
}

/// Senza sfondo gli schermi restano di un solo colore, ma le finestre funzionano.
fn read_wallpaper(folder: &mut Option<Folder>, theme: &ResolvedTheme) -> Option<Wallpaper> {
    let folder = folder.as_mut()?;
    let name = alloc::format!("{}.jpg", theme.theme.id.0);
    let result = read(folder, &name).and_then(|data| Wallpaper::decode(&data));
    if let Err(error) = &result {
        log!("Sfondo {name} non usato: {error}");
    }
    result.ok()
}

fn read(folder: &mut Folder, name: &str) -> Result<Vec<u8>, String> {
    let fail = |error| alloc::format!("{error:?}");
    let (file, info) = folder.open(Options::READ, name.as_bytes()).map_err(fail)?;
    if info.length > MAX_WALLPAPER {
        return Err("file troppo grande".into());
    }
    let mut data = vec![0; info.length as usize];
    let mut done = 0;
    while done < data.len() {
        match folder
            .read(file, done as u64, &mut data[done..])
            .map_err(fail)?
        {
            0 => return Err("file incompleto".into()),
            count => done += count,
        }
    }
    folder.close(file).map_err(fail)?;
    Ok(data)
}
