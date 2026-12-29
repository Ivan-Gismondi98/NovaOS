#![allow(dead_code, reason = "ogni esempio ne usa una parte")]
//! Scrivania ricostruita su Linux con lo stesso codice del servizio grafico.
//!
//! Ogni file contiene i soli pixel, nell'ordine dello schermo: blu, verde, rosso e un byte ignorato.

use std::collections::HashMap;
use std::error::Error;
use std::path::Path;
use std::time::Duration;

use nova_compositor::{Canvas, Contents, Output, Wallpaper, arrange, draw_cursor, style};
use nova_display_protocol::control::Program;
use nova_display_protocol::{
    Appearance, Area, Configuration, Cursor, Damage, EventKind, Image, Layout, Request, Scale,
    Size, Title, WindowId,
};
use nova_renderer::VelloEngine;
use nova_theme::{MinuteOfDay, Preferences, ResolvedTheme, themes};
use nova_window_manager::{Changed, ClientId, MemoryId, WindowKey, WindowManager};

pub(crate) type Outcome<T = ()> = Result<T, Box<dyn Error>>;
pub(crate) type Pixel = fn(u32, u32) -> [u8; 4];

pub(crate) const SCREEN: (u32, u32) = (1280, 800);
pub(crate) const WINDOW: WindowId = WindowId(1);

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
    fn read(&self, offset: usize, target: &mut [u8]) {
        target.copy_from_slice(&self.0[offset..offset + target.len()]);
    }

    fn write(&mut self, offset: usize, pixels: &[u8]) {
        self.0[offset..offset + pixels.len()].copy_from_slice(pixels);
    }
}

pub(crate) fn notes(_: u32, y: u32) -> [u8; 4] {
    [250 - (y / 4) as u8, 250, 245, 255]
}

pub(crate) fn colors(x: u32, y: u32) -> [u8; 4] {
    let alpha = 255 - (x / 2) as u8;
    let blue = (y % 100) * u32::from(alpha) / 255;
    [alpha, alpha / 2, blue as u8, alpha]
}

fn read_wallpaper(theme: &ResolvedTheme) -> Outcome<Wallpaper> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/design/wallpapers");
    let data = std::fs::read(format!("{folder}/{}.jpg", theme.theme.id.0))?;
    Ok(Wallpaper::decode(&data)?)
}

fn theme(transparency: bool) -> Outcome<ResolvedTheme> {
    let noon = MinuteOfDay::new(12, 0).ok_or("ora")?;
    let preferences = Preferences {
        transparency,
        ..Preferences::default()
    };
    let theme = preferences.resolve(themes::ALL, noon);
    Ok(theme.map_err(|error| error.to_string())?)
}

pub(crate) struct Desk {
    pub(crate) windows: WindowManager,
    memories: Memories,
    pub(crate) painter: VelloEngine,
    /// Schermi e ciò che mostrano, da sinistra a destra.
    canvases: Vec<(Canvas, Memory)>,
    theme: ResolvedTheme,
    /// Manca quando il computer parte dal supporto di installazione.
    wallpaper: Option<Wallpaper>,
    /// Quanto l'utente ingrandisce tutto.
    zoom: u16,
    /// Cambiamenti che gli schermi non hanno ancora disegnato.
    changed: Vec<Changed>,
}

impl Desk {
    pub(crate) fn new() -> Outcome<Self> {
        let mut desk = Self::without_wallpaper()?;
        desk.wallpaper = Some(read_wallpaper(&desk.theme)?);
        desk.set_screens(&[]);
        Ok(desk)
    }

    /// Con una sessione aperta: il servizio grafico ha ricevuto le preferenze iniziali, e sceglie da solo la trasparenza.
    pub(crate) fn in_session() -> Outcome<Self> {
        let mut desk = Self::new()?;
        // Lo indica `nova-dev` quando la macchina virtuale usa il processore reale.
        let transparency = std::env::var_os("NOVA_TRASPARENZA").is_some();
        desk.theme = theme(transparency)?;
        desk.wallpaper = Some(read_wallpaper(&desk.theme)?);
        desk.windows = WindowManager::new(style(&desk.theme), Vec::new());
        desk.set_screens(&[]);
        Ok(desk)
    }

    pub(crate) fn without_wallpaper() -> Outcome<Self> {
        let theme = theme(false)?;
        let mut desk = Self {
            windows: WindowManager::new(style(&theme), Vec::new()),
            memories: Memories(HashMap::new()),
            painter: VelloEngine::new(true),
            canvases: Vec::new(),
            theme,
            wallpaper: None,
            zoom: 100,
            changed: Vec::new(),
        };
        desk.set_screens(&[]);
        Ok(desk)
    }

    /// L'utente ha scelto un altro aspetto.
    pub(crate) fn restyle(&mut self, theme: ResolvedTheme, appearance: Appearance) -> Outcome {
        self.theme = theme;
        // Chi è partito senza sfondo resta senza.
        if self.wallpaper.is_some() {
            self.wallpaper = Some(read_wallpaper(&theme)?);
        }
        for (canvas, _) in &mut self.canvases {
            canvas.set_theme(theme, Some(self.wallpaper.as_ref()));
        }
        self.windows.set_style(style(&theme), appearance);
        Ok(())
    }

    /// L'utente ha scelto un ingrandimento. Falso se è già quello. Restano gli schermi iniziali.
    pub(crate) fn enlarge(&mut self, zoom: u16) -> bool {
        let is_new = zoom != self.zoom;
        if is_new {
            self.zoom = zoom;
            self.set_screens(&[]);
        }
        is_new
    }

    /// Collega altri schermi alla destra del primo, o li scollega. Hanno il doppio della sua densità.
    pub(crate) fn set_screens(&mut self, others: &[(u32, u32)]) {
        self.canvases.clear();
        let mut screens = Vec::new();
        for (index, size) in [&SCREEN].into_iter().chain(others).enumerate() {
            let width_mm = if index == 0 { 0 } else { size.0 * 254 / 2000 };
            let screen = arrange(screens.last().copied(), size.0, size.1, width_mm, self.zoom);
            screens.push(screen);
            let canvas = Canvas::new(screen, *size, self.theme, self.wallpaper.as_ref());
            let memory = Memory(vec![0; (size.0 * size.1 * 4) as usize]);
            self.canvases.push((canvas, memory));
        }
        self.windows.set_screens(screens);
    }

    /// Apre una finestra che mostra la prima delle due immagini.
    pub(crate) fn open(
        &mut self,
        size: (u32, u32),
        title: &str,
        images: [Pixel; 2],
    ) -> Outcome<ClientId> {
        let client = self.ask(size, title)?;
        self.answer(client, images)?;
        Ok(client)
    }

    /// Chiede una finestra, che compare solo dopo [`Self::answer`].
    pub(crate) fn ask(&mut self, size: (u32, u32), title: &str) -> Outcome<ClientId> {
        let client = self
            .windows
            .connect(Program::new(title))
            .ok_or("troppi programmi")?;
        let open = Request::Open {
            window: WINDOW,
            size: Size::new(size.0, size.1).ok_or("dimensioni")?,
            minimum: Size::new(100, 100).ok_or("dimensioni")?,
            title: Title::new(title),
        };
        self.request(client, &open)?;
        Ok(client)
    }

    pub(crate) fn close(&mut self, client: ClientId) {
        self.windows.disconnect(client);
    }

    /// Mostra il puntatore in una posizione, o lo toglie.
    pub(crate) fn set_pointer(&mut self, position: Option<(i32, i32)>) -> Outcome {
        let scale = Scale::new(100).ok_or("ingrandimento")?;
        let image = draw_cursor(Cursor::Arrow, scale, &mut self.painter)?.ok_or("puntatore")?;
        self.canvases[0]
            .0
            .set_cursor(position.map(|position| (&image, position)));
        Ok(())
    }

    pub(crate) fn set_notice(&mut self, text: Option<&str>) -> Outcome {
        self.canvases[0].0.set_notice(text, &mut self.painter)?;
        Ok(())
    }

    /// Risponde alle dimensioni assegnate a una finestra.
    pub(crate) fn answer(&mut self, client: ClientId, images: [Pixel; 2]) -> Outcome {
        let configuration = self.take_configuration(client);
        let configuration = configuration.ok_or("dimensioni assenti")?;
        self.attach(client, configuration, images)
    }

    /// Ultime dimensioni assegnate, se sono cambiate.
    fn take_configuration(&mut self, client: ClientId) -> Option<Configuration> {
        let mut configuration = None;
        loop {
            let events = self.windows.events(client);
            if events.is_empty() {
                return configuration;
            }
            self.windows.sent(client, events.len());
            for event in events {
                if let EventKind::Configured(new) = event.kind {
                    configuration = Some(new);
                }
            }
        }
    }

    /// Come [`Self::answer`], se le dimensioni sono cambiate.
    pub(crate) fn settle(&mut self, client: ClientId, images: [Pixel; 2]) -> Outcome {
        match self.take_configuration(client) {
            Some(configuration) => self.attach(client, configuration, images),
            None => Ok(()),
        }
    }

    fn attach(
        &mut self,
        client: ClientId,
        configuration: Configuration,
        images: [Pixel; 2],
    ) -> Outcome {
        let size = configuration.size.scaled(configuration.scale);
        let size = size.ok_or("dimensioni")?;
        let layout = Layout::new(size);
        let mut data = vec![0; layout.length()];
        for (image, pixel) in [Image::First, Image::Second].into_iter().zip(images) {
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
        self.present(client, Image::First, size)
    }

    /// Eventi per un programma che disegna da sé.
    pub(crate) fn events(&mut self, client: ClientId) -> Vec<EventKind> {
        let mut received = Vec::new();
        loop {
            let events = self.windows.events(client);
            if events.is_empty() {
                return received;
            }
            self.windows.sent(client, events.len());
            received.extend(events.iter().map(|event| event.kind));
        }
    }

    /// Consegna un'immagine per la configurazione indicata.
    pub(crate) fn show(
        &mut self,
        client: ClientId,
        configuration: Configuration,
        pixels: &[u8],
    ) -> Outcome<MemoryId> {
        self.show_in(client, WINDOW, configuration, pixels)
    }

    /// Come [`Self::show`], per un programma con più finestre.
    pub(crate) fn show_in(
        &mut self,
        client: ClientId,
        window: WindowId,
        configuration: Configuration,
        pixels: &[u8],
    ) -> Outcome<MemoryId> {
        let size = configuration.size.scaled(configuration.scale);
        let size = size.ok_or("dimensioni")?;
        let layout = Layout::new(size);
        let mut data = vec![0; layout.length()];
        data[..pixels.len()].copy_from_slice(pixels);
        let memory = self
            .windows
            .attach(client, window, configuration.number, data.len())
            .map_err(|_| "memoria rifiutata")?
            .ok_or("finestra")?;
        self.memories.0.insert(memory, data);
        let damage = Damage::new(&[Area::whole(size)], size);
        self.request(client, &Request::Present(window, Image::First, damage))?;
        Ok(memory)
    }

    /// Cambia ciò che un programma ha già consegnato. Si vede quando lo schermo si ridisegna per intero.
    pub(crate) fn repaint(&mut self, memory: MemoryId, pixels: &[u8]) {
        if let Some(data) = self.memories.0.get_mut(&memory) {
            data[..pixels.len()].copy_from_slice(pixels);
        }
    }

    /// Consegna un'altra immagine, nel posto indicato della stessa memoria.
    pub(crate) fn show_again(
        &mut self,
        client: ClientId,
        window: WindowId,
        memory: MemoryId,
        image: Image,
        pixels: &[u8],
        size: Size,
    ) -> Outcome {
        let data = self.memories.0.get_mut(&memory).ok_or("memoria")?;
        let start = Layout::new(size).offset(image);
        data[start..start + pixels.len()].copy_from_slice(pixels);
        let damage = Damage::new(&[Area::whole(size)], size);
        self.request(client, &Request::Present(window, image, damage))
    }

    pub(crate) fn present(&mut self, client: ClientId, image: Image, size: Size) -> Outcome {
        let damage = Damage::new(&[Area::whole(size)], size);
        self.request(client, &Request::Present(WINDOW, image, damage))
    }

    pub(crate) fn request(&mut self, client: ClientId, request: &Request) -> Outcome {
        self.windows
            .request(client, request)
            .map_err(|_| "richiesta rifiutata".into())
    }

    pub(crate) fn key(client: ClientId) -> WindowKey {
        WindowKey {
            client,
            window: WINDOW,
        }
    }

    /// Un giro del servizio grafico, senza disegnare gli schermi.
    pub(crate) fn advance(&mut self) {
        let changed = self.windows.compose(Duration::ZERO);
        self.changed.extend(changed);
        self.windows.shown(Duration::ZERO);
    }

    pub(crate) fn save(&mut self, path: &Path) -> Outcome {
        self.changed.extend(self.windows.compose(Duration::ZERO));
        let changed = std::mem::take(&mut self.changed);
        for (canvas, memory) in &mut self.canvases {
            canvas.update(
                &self.windows,
                &changed,
                &mut self.painter,
                &self.memories,
                memory,
            )?;
        }
        self.write(0, path)
    }

    /// Salva ciò che mostra uno schermo dopo l'ultimo [`Self::save`].
    pub(crate) fn write(&self, index: usize, path: &Path) -> Outcome {
        let (_, memory) = self.canvases.get(index).ok_or("schermo")?;
        Ok(std::fs::write(path, &memory.0)?)
    }
}
