//! Disegna su Linux le immagini attese dallo scenario `finestre`, con lo stesso codice del servizio
//! grafico. Finestre e colori sono anche in `userland/nova-windows-test/src/application.rs`: vanno
//! cambiati insieme.
//!
//! Ogni file contiene i soli pixel, nell'ordine dello schermo: blu, verde, rosso e un byte ignorato.

use std::collections::HashMap;
use std::error::Error;
use std::path::Path;
use std::time::Duration;

use nova_compositor::{Canvas, Contents, Output, Wallpaper, arrange, style};
use nova_display_protocol::{
    Area, Damage, EventKind, Image, Layout, Request, Size, Title, WindowId,
};
use nova_renderer::VelloEngine;
use nova_theme::{MinuteOfDay, Preferences, themes};
use nova_window_manager::{ClientId, MemoryId, WindowManager};

type Outcome<T = ()> = Result<T, Box<dyn Error>>;

const SCREEN: (u32, u32) = (1280, 800);
const WINDOW: WindowId = WindowId(1);

struct Memories(HashMap<MemoryId, Vec<u8>>);

impl Contents for Memories {
    fn read(&self, memory: MemoryId, offset: usize, target: &mut [u8]) {
        if let Some(memory) = self.0.get(&memory) {
            target.copy_from_slice(&memory[offset..offset + target.len()]);
        }
    }
}

struct Memory(Vec<u8>);

impl Output for Memory {
    fn write(&mut self, offset: usize, pixels: &[u8]) {
        self.0[offset..offset + pixels.len()].copy_from_slice(pixels);
    }
}

fn notes(_: u32, y: u32) -> [u8; 4] {
    [250 - (y / 4) as u8, 250, 245, 255]
}

fn updated_notes(x: u32, y: u32) -> [u8; 4] {
    if (40..160).contains(&x) && (60..140).contains(&y) {
        [20, 120, 220, 255]
    } else {
        notes(x, y)
    }
}

fn colors(x: u32, y: u32) -> [u8; 4] {
    let alpha = 255 - (x / 2) as u8;
    let blue = (y % 100) * u32::from(alpha) / 255;
    [alpha, alpha / 2, blue as u8, alpha]
}

struct Desk {
    windows: WindowManager,
    memories: Memories,
    painter: VelloEngine,
    canvas: Canvas,
    memory: Memory,
}

impl Desk {
    fn new() -> Outcome<Self> {
        let noon = MinuteOfDay::new(12, 0).ok_or("ora")?;
        let theme = Preferences::default()
            .resolve(themes::ALL, noon)
            .map_err(|error| error.to_string())?;
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/design/wallpapers");
        let data = std::fs::read(format!("{folder}/{}.jpg", theme.theme.id.0))?;
        let wallpaper = Wallpaper::decode(&data)?;
        let screen = arrange(None, SCREEN.0, SCREEN.1, 0);
        Ok(Self {
            windows: WindowManager::new(style(&theme), vec![screen]),
            memories: Memories(HashMap::new()),
            painter: VelloEngine::new(true),
            canvas: Canvas::new(screen, SCREEN, theme, Some(&wallpaper)),
            memory: Memory(vec![0; (SCREEN.0 * SCREEN.1 * 4) as usize]),
        })
    }

    fn open(
        &mut self,
        size: (u32, u32),
        title: &str,
        pixel: fn(u32, u32) -> [u8; 4],
    ) -> Outcome<ClientId> {
        let client = self.windows.connect().ok_or("troppi programmi")?;
        let size = Size::new(size.0, size.1).ok_or("dimensioni")?;
        let open = Request::Open {
            window: WINDOW,
            size,
            minimum: Size::new(100, 100).ok_or("dimensioni")?,
            title: Title::new(title),
        };
        self.request(client, &open)?;
        let events = self.windows.events(client);
        let configuration = events.iter().find_map(|event| match event.kind {
            EventKind::Configured(configuration) => Some(configuration),
            _ => None,
        });
        let configuration = configuration.ok_or("dimensioni assenti")?;
        let layout = Layout::new(configuration.size);
        let mut data = vec![0; layout.length()];
        let images = [(Image::First, pixel), (Image::Second, updated_notes as _)];
        for (image, pixel) in images {
            let start = layout.offset(image);
            let pixels = data[start..start + layout.image_length()].as_chunks_mut().0;
            for (index, target) in (0..).zip(pixels) {
                *target = pixel(index % size.width(), index / size.width());
            }
        }
        let memory = self
            .windows
            .attach(client, WINDOW, configuration.number, data.len())
            .map_err(|_| "memoria rifiutata")?;
        self.memories.0.insert(memory.ok_or("finestra")?, data);
        self.present(client, Image::First, size)?;
        Ok(client)
    }

    fn present(&mut self, client: ClientId, image: Image, size: Size) -> Outcome {
        let damage = Damage::new(&[Area::whole(size)], size);
        self.request(client, &Request::Present(WINDOW, image, damage))
    }

    fn request(&mut self, client: ClientId, request: &Request) -> Outcome {
        self.windows
            .request(client, request)
            .map_err(|_| "richiesta rifiutata".into())
    }

    fn save(&mut self, path: &Path) -> Outcome {
        let changed = self.windows.compose(Duration::ZERO);
        self.canvas.update(
            &self.windows,
            &changed,
            &mut self.painter,
            &self.memories,
            &mut self.memory,
        )?;
        Ok(std::fs::write(path, &self.memory.0)?)
    }
}

fn main() -> Outcome {
    let output = std::env::args_os().nth(1).ok_or("manca la cartella")?;
    let output = Path::new(&output);
    let mut desk = Desk::new()?;
    desk.save(&output.join("vuoto.bgrx"))?;
    let size = (480, 320);
    let first = desk.open(size, "Appunti", notes)?;
    desk.save(&output.join("prima.bgrx"))?;
    let second = desk.open((360, 240), "Colori e trasparenze", colors)?;
    desk.save(&output.join("due.bgrx"))?;
    let size = Size::new(size.0, size.1).ok_or("dimensioni")?;
    desk.present(first, Image::Second, size)?;
    desk.save(&output.join("modificata.bgrx"))?;
    for client in [first, second] {
        desk.request(client, &Request::Close(WINDOW))?;
    }
    Ok(())
}
