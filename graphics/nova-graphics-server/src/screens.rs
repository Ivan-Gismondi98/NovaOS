//! Schermi di una scheda grafica e ciò che mostrano.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_compositor::{Canvas, Contents, Output, Wallpaper, arrange};
use nova_program::files::{Folder, Options};
use nova_renderer::VelloEngine;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_screen::{Area, Description, Size};
use nova_screen_client::{Card, ScreenError};
use nova_theme::ResolvedTheme;
use nova_window_manager::{Changed, Screen, WindowManager};

use crate::server::Problem;

const PAGE: usize = 4096;
/// Byte letti dal disco con ogni richiesta.
const TRANSFER: usize = 256 << 10;
/// Byte di uno sfondo.
const MAX_WALLPAPER: u64 = 16 << 20;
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
}

struct Memory(Mapping);

impl Output for Memory {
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

pub(crate) struct Screens {
    driver: Option<Driver>,
    surfaces: Vec<Surface>,
    wallpapers: Folder,
    theme: ResolvedTheme,
}

impl Screens {
    pub(crate) fn new(wallpapers: Channel, theme: ResolvedTheme) -> Result<Self, Problem> {
        Ok(Self {
            driver: None,
            surfaces: Vec::new(),
            wallpapers: Folder::new(wallpapers, TRANSFER).map_err(|_| Problem::Files)?,
            theme,
        })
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
        self.refresh(windows)
    }

    /// Il driver si è interrotto. Le finestre restano, in attesa di uno nuovo.
    fn lose(&mut self) {
        log!("Driver degli schermi perso");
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
            self.lose();
        }
    }

    /// Legge di nuovo quali schermi sono collegati e affida a ciascuno la propria immagine.
    pub(crate) fn refresh(&mut self, windows: &mut WindowManager) -> Result<(), Problem> {
        let Some(driver) = &self.driver else {
            return Ok(());
        };
        let descriptions = match describe(&driver.card) {
            Ok(descriptions) => descriptions,
            Err(_) => {
                self.lose();
                return Ok(());
            }
        };
        let mut previous = core::mem::take(&mut self.surfaces);
        let mut wallpaper = None;
        let mut screens: Vec<Screen> = Vec::new();
        for (number, description) in descriptions {
            let Description {
                width,
                height,
                width_mm,
                ..
            } = description;
            let screen = arrange(screens.last().copied(), width, height, width_mm);
            let known = previous.iter().position(|surface| {
                surface.canvas.screen() == screen
                    && (surface.description.width, surface.description.height) == (width, height)
            });
            let mut surface = match known {
                // Non serve ripetere la lettura dello sfondo.
                Some(index) => previous.swap_remove(index),
                None => {
                    // Prima si libera la memoria di quello che cambia.
                    previous.retain(|surface| surface.number != number);
                    let image = wallpaper
                        .get_or_insert_with(|| read_wallpaper(&mut self.wallpapers, &self.theme));
                    let surface =
                        Surface::new(number, description, screen, self.theme, image.as_ref())?;
                    log!(
                        "Schermo {}: {width}x{height} a {} Hz, ingrandimento {}%",
                        number + 1,
                        description.refresh.div_ceil(1000),
                        screen.scale.percent()
                    );
                    surface
                }
            };
            surface.number = number;
            surface.description = description;
            surface.canvas.invalidate();
            screens.push(screen);
            self.surfaces.push(surface);
        }
        let size = |surface: &Surface| Size {
            width: surface.description.width,
            height: surface.description.height,
        };
        // Attaccare la memoria mostra subito l'ultima immagine che contiene.
        let is_attached = self.surfaces.iter().all(|surface| {
            let result = driver
                .card
                .attach(surface.number, size(surface), &surface.memory);
            result.is_ok()
        });
        if !is_attached {
            self.lose();
        }
        if screens != windows.screens() {
            windows.set_screens(screens);
        }
        Ok(())
    }

    /// Porta ogni schermo allo stato delle finestre.
    pub(crate) fn draw(
        &mut self,
        windows: &WindowManager,
        changed: &[Changed],
        painter: &mut VelloEngine,
        contents: &dyn Contents,
    ) -> Result<(), Problem> {
        for index in 0..self.surfaces.len() {
            let Surface {
                number,
                canvas,
                mapping,
                ..
            } = &mut self.surfaces[index];
            let damage = canvas
                .update(windows, changed, painter, contents, mapping)
                .map_err(Problem::Drawing)?;
            let Some(driver) = &self.driver else {
                continue;
            };
            let is_shown = damage.zones().iter().all(|zone| {
                let area = Area {
                    x: zone.left.cast_unsigned(),
                    y: zone.top.cast_unsigned(),
                    width: zone.width().cast_unsigned(),
                    height: zone.height().cast_unsigned(),
                };
                driver.card.show(*number, area).is_ok()
            });
            if !is_shown {
                self.lose();
            }
        }
        Ok(())
    }
}

impl Surface {
    fn new(
        number: u32,
        description: Description,
        screen: Screen,
        theme: ResolvedTheme,
        wallpaper: Option<&Wallpaper>,
    ) -> Result<Self, Problem> {
        let Description { width, height, .. } = description;
        let length = Size { width, height }.length().ok_or(Problem::Screen)?;
        let memory = SharedMemory::new(length.next_multiple_of(PAGE))?;
        Ok(Self {
            number,
            description,
            canvas: Canvas::new(screen, (width, height), theme, wallpaper),
            mapping: Memory(memory.map(true)?),
            memory,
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
fn read_wallpaper(folder: &mut Folder, theme: &ResolvedTheme) -> Option<Wallpaper> {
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
