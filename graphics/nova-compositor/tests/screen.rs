//! Lo schermo composto a pezzi deve essere uguale a quello ridisegnato per intero.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use nova_compositor::{
    Canvas, Contents, CursorImage, Damage, Output, Wallpaper, Zone, draw_cursor, style,
};
use nova_display_protocol::control::{Program, Rights};
use nova_display_protocol::{
    Appearance, Area, Button, Cursor, Damage as Changes, EventKind, Image, Layout, Motion, News,
    Panel, Place, Point, Previews, Request, Scale, Size, Slot, ThemeName, Title, WindowId,
};
use nova_renderer::VelloEngine;
use nova_theme::{
    Appearance as LookOf, MinuteOfDay, Preferences, ResolvedTheme, TextScale, themes,
};
use nova_window_manager::{Bounds, ClientId, MemoryId, Screen, Style, WindowKey, WindowManager};

const NOW: Duration = Duration::from_secs(1);

fn theme() -> ResolvedTheme {
    resolve(&Preferences::default())
}

fn resolve(preferences: &Preferences) -> ResolvedTheme {
    let noon = MinuteOfDay::new(12, 0).unwrap();
    preferences.resolve(themes::ALL, noon).unwrap()
}

fn size(width: u32, height: u32) -> Size {
    Size::new(width, height).unwrap()
}

/// Memorie dei programmi.
#[derive(Default)]
struct Memories {
    data: RefCell<HashMap<MemoryId, Vec<u8>>>,
    /// Byte letti da chi compone.
    read: Cell<usize>,
}

impl Contents for Memories {
    fn read(&self, memory: MemoryId, offset: usize, target: &mut [u8]) {
        let data = self.data.borrow();
        target.copy_from_slice(&data[&memory][offset..offset + target.len()]);
        self.read.set(self.read.get() + target.len());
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

fn appearance() -> Appearance {
    Appearance {
        theme: ThemeName::new("pure").unwrap(),
        is_dark: false,
        accent: None,
        increased_contrast: false,
        motion: Motion::Full,
        text_percent: 100,
        is_transparent: false,
        is_read_aloud: false,
        utc_quarters: 0,
        has_side_dock: false,
        dock_percent: 100,
    }
}

struct Computer {
    manager: WindowManager,
    client: ClientId,
    memories: Memories,
    windows: HashMap<u32, (MemoryId, Layout, Image)>,
    painter: VelloEngine,
    canvas: Canvas,
    theme: ResolvedTheme,
    memory: Memory,
    screen: Screen,
    pixels: (u32, u32),
    cursor: Option<(CursorImage, (i32, i32))>,
    notice: Option<&'static str>,
}

impl Computer {
    fn new(points: (i32, i32), percent: u16) -> Self {
        let scale = Scale::new(percent).unwrap();
        let screen = Screen {
            area: Bounds::new(0, 0, points.0, points.1),
            scale,
        };
        let pixels = size(points.0 as u32, points.1 as u32)
            .scaled(scale)
            .unwrap();
        let pixels = (pixels.width(), pixels.height());
        let mut manager = WindowManager::new(style(&theme()), vec![screen]);
        Self {
            client: manager.connect(Program::new("Prova")).unwrap(),
            manager,
            memories: Memories::default(),
            windows: HashMap::new(),
            painter: VelloEngine::new(true),
            canvas: Canvas::new(screen, pixels, theme(), None),
            theme: theme(),
            memory: Memory(vec![0; (pixels.0 * pixels.1 * 4) as usize]),
            screen,
            pixels,
            cursor: None,
            notice: None,
        }
    }

    fn key(&self, window: u32) -> WindowKey {
        WindowKey {
            client: self.client,
            window: WindowId(window),
        }
    }

    fn request(&mut self, request: &Request) {
        self.manager.request(self.client, request).unwrap();
    }

    fn open(&mut self, window: u32, wanted: Size, title: &str) {
        self.request(&Request::Open {
            window: WindowId(window),
            size: wanted,
            minimum: size(50, 50),
            title: Title::new(title),
        });
        self.answer(|x, y| [(x * 3) as u8, (y * 5) as u8, window as u8 * 40, 255]);
    }

    /// Risponde a ogni configurazione con una memoria e la prima immagine.
    fn answer(&mut self, color: impl Fn(u32, u32) -> [u8; 4]) {
        loop {
            let events = self.manager.events(self.client);
            if events.is_empty() {
                return;
            }
            self.manager.sent(self.client, events.len());
            for event in events {
                let EventKind::Configured(configuration) = event.kind else {
                    continue;
                };
                let pixels = configuration.size.scaled(configuration.scale).unwrap();
                let layout = Layout::new(pixels);
                let memory = self.manager.attach(
                    self.client,
                    event.window,
                    configuration.number,
                    layout.length(),
                );
                let Some(memory) = memory.unwrap() else {
                    continue;
                };
                let mut data = vec![0; layout.length()];
                for (index, pixel) in data[..layout.image_length()]
                    .as_chunks_mut()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    *pixel = color(index as u32 % pixels.width(), index as u32 / pixels.width());
                }
                self.memories.data.borrow_mut().insert(memory, data);
                self.windows
                    .insert(event.window.0, (memory, layout, Image::First));
                let whole = Changes::new(&[Area::whole(pixels)], pixels);
                self.request(&Request::Present(event.window, Image::First, whole));
            }
        }
    }

    /// Disegna un rettangolo sull'altra immagine, uguale per il resto a quella visibile.
    fn paint(&mut self, window: u32, area: Area, color: [u8; 4]) {
        let Some((memory, layout, image)) = self.windows.get_mut(&window) else {
            return;
        };
        let Some(area) = area.within(layout.size()) else {
            return;
        };
        let next = image.other();
        if let Some(data) = self.memories.data.borrow_mut().get_mut(memory) {
            let start = layout.offset(*image);
            data.copy_within(start..start + layout.image_length(), layout.offset(next));
            for y in area.y..area.y + area.size.height() {
                let start = layout.offset(next) + y as usize * layout.stride();
                for x in area.x..area.x + area.size.width() {
                    let start = start + x as usize * 4;
                    data[start..start + 4].copy_from_slice(&color);
                }
            }
        }
        *image = next;
        let changes = Changes::new(&[area], layout.size());
        self.request(&Request::Present(WindowId(window), next, changes));
    }

    /// Come fa il servizio grafico quando l'utente cambia aspetto.
    fn restyle(&mut self, preferences: &Preferences) {
        self.theme = resolve(preferences);
        self.canvas.set_theme(self.theme, Some(None));
        self.canvas
            .set_notice(self.notice, &mut self.painter)
            .unwrap();
        let appearance = Appearance {
            theme: ThemeName::new(self.theme.theme.id.0).unwrap(),
            increased_contrast: preferences.increased_contrast,
            text_percent: preferences.text_scale.percent(),
            is_transparent: preferences.transparency,
            has_side_dock: self.theme.dock == nova_theme::DockPlacement::Side,
            dock_percent: self.theme.dock_size.percent(),
            ..appearance()
        };
        self.manager.set_style(style(&self.theme), appearance);
    }

    fn update(&mut self) -> Damage {
        let cursor = self.cursor.as_ref();
        self.canvas
            .set_cursor(cursor.map(|(image, place)| (image, *place)));
        let changed = self.manager.compose(NOW);
        let damage = self
            .canvas
            .update(
                &self.manager,
                &changed,
                &mut self.painter,
                &self.memories,
                &mut self.memory,
            )
            .unwrap();
        self.manager.shown(NOW);
        self.manager.events(self.client);
        damage
    }

    /// Lo schermo, disegnato da zero.
    fn redrawn(&mut self) -> Vec<u8> {
        let mut canvas = Canvas::new(self.screen, self.pixels, self.theme, None);
        let cursor = self.cursor.as_ref();
        canvas.set_cursor(cursor.map(|(image, place)| (image, *place)));
        canvas.set_notice(self.notice, &mut self.painter).unwrap();
        let mut memory = Memory(vec![0; self.memory.0.len()]);
        canvas
            .update(
                &self.manager,
                &[],
                &mut self.painter,
                &self.memories,
                &mut memory,
            )
            .unwrap();
        memory.0
    }

    /// Rosso, verde e blu di un punto dello schermo.
    fn pixel(&self, x: i32, y: i32) -> [u8; 3] {
        let start = (y as usize * self.pixels.0 as usize + x as usize) * 4;
        let [b, g, r, _] = *self.memory.0[start..].first_chunk().unwrap();
        [r, g, b]
    }

    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) {
        let at = |(x, y): (i32, i32)| Point {
            x: x * Point::UNIT,
            y: y * Point::UNIT,
        };
        self.manager.pointer_moved(at(from), NOW);
        self.manager.pointer_button(Button::Primary, true, NOW);
        self.manager.pointer_moved(at(to), NOW);
        self.manager.pointer_button(Button::Primary, false, NOW);
    }
}

#[test]
fn partial_updates_match_a_full_redraw() {
    for percent in [100, 150] {
        let mut computer = Computer::new((640, 400), percent);
        let mut state = 11_u32;
        let mut next = |limit: u32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) % limit
        };
        for step in 0..250_u32 {
            let window = next(5);
            let is_open = computer.manager.window(computer.key(window)).is_some();
            if next(3) == 0 {
                let kind = [Cursor::Arrow, Cursor::Hidden, Cursor::Hand][next(3) as usize];
                let scale = computer.screen.scale;
                let image = draw_cursor(kind, scale, &mut computer.painter).unwrap();
                // Anche ai bordi, dove se ne vede solo una parte.
                let place = (
                    next(computer.pixels.0) as i32,
                    next(computer.pixels.1) as i32,
                );
                computer.cursor = image.map(|image| (image, place));
                // I pulsanti dei titoli seguono il puntatore.
                let point = Point {
                    x: place.0 * 100 / i32::from(percent) * Point::UNIT,
                    y: place.1 * 100 / i32::from(percent) * Point::UNIT,
                };
                computer.manager.pointer_moved(point, NOW);
            }
            if next(12) == 0 {
                computer.restyle(&Preferences {
                    appearance: [LookOf::Light, LookOf::Dark][next(2) as usize],
                    increased_contrast: next(3) == 0,
                    transparency: next(2) == 0,
                    text_scale: TextScale::from_percent(100 + 50 * next(3) as u16).unwrap(),
                    ..Preferences::default()
                });
            }
            if next(6) == 0 {
                let text = [None, Some("Un programma"), Some("Due")][next(3) as usize];
                let painter = &mut computer.painter;
                computer.canvas.set_notice(text, painter).unwrap();
                computer.notice = text;
            }
            match next(9) {
                _ if !is_open => {
                    let wanted = size(60 + next(300), 60 + next(200));
                    computer.open(window, wanted, "Finestra di prova");
                }
                0 => {
                    computer.request(&Request::Close(WindowId(window)));
                    computer.windows.remove(&window);
                }
                1 => {
                    let title = Title::new(
                        ["Appunti", "", "Un titolo molto lungo che non entra"][next(3) as usize],
                    );
                    computer.request(&Request::SetTitle(WindowId(window), title));
                }
                2 => computer.manager.focus(computer.key(window)),
                3 => computer.manager.toggle_maximized(computer.key(window)),
                4 | 5 => {
                    let from = (next(640) as i32, next(400) as i32);
                    computer.drag(from, (next(640) as i32, next(400) as i32));
                }
                _ => {
                    let area = Area {
                        x: next(200),
                        y: next(200),
                        size: size(1 + next(80), 1 + next(80)),
                    };
                    // Anche trasparente, e con colori che superano l'opacità.
                    computer.paint(window, area, [next(256) as u8, 200, 90, next(256) as u8]);
                }
            }
            computer.answer(|x, y| [x as u8, y as u8, 200, (x + y) as u8]);
            computer.update();
            let expected = computer.redrawn();
            assert!(
                computer.memory.0 == expected,
                "passo {step}, ingrandimento {percent}%"
            );
        }
        let opaque = |pixel: &[u8; 4]| pixel[3] == 255;
        assert!(computer.memory.0.as_chunks().0.iter().all(opaque));
    }
}

#[test]
fn only_what_changed_is_drawn() {
    let mut computer = Computer::new((1280, 800), 100);
    let whole = Zone::new(0, 0, 1280, 800);
    assert_eq!(computer.update().zones(), [whole]);
    computer.open(1, size(600, 400), "Prova");
    computer.update();
    assert!(computer.update().is_empty());

    let content = computer
        .manager
        .window(computer.key(1))
        .unwrap()
        .content_bounds();
    let area = Area {
        x: 10,
        y: 20,
        size: size(30, 40),
    };
    computer.paint(1, area, [255, 0, 0, 255]);
    computer.memories.read.set(0);
    let zone = Zone::new(10, 20, 40, 60).moved(content.x, content.y);
    assert_eq!(computer.update().zones(), [zone]);
    // Si legge solo la zona cambiata.
    assert_eq!(computer.memories.read.get(), 30 * 40 * 4);
    assert_eq!(computer.pixel(zone.left, zone.top), [255, 0, 0]);

    // Il titolo e i bordi, non il contenuto.
    computer.memories.read.set(0);
    let title = Title::new("Altro");
    computer.request(&Request::SetTitle(WindowId(1), title));
    assert!(!computer.update().is_empty());
    assert!(computer.memories.read.get() < 600 * 40 * 4);
}

#[test]
fn cursors_point_where_they_should() {
    let mut painter = VelloEngine::new(true);
    let all = [
        Cursor::Arrow,
        Cursor::Text,
        Cursor::Hand,
        Cursor::Wait,
        Cursor::Forbidden,
        Cursor::ResizeHorizontal,
        Cursor::ResizeVertical,
        Cursor::ResizeFalling,
        Cursor::ResizeRising,
    ];
    for percent in [100, 150, 250, 400] {
        let scale = Scale::new(percent).unwrap();
        let mut images = Vec::new();
        for cursor in all {
            let image = draw_cursor(cursor, scale, &mut painter).unwrap().unwrap();
            let (x, y) = image.spot;
            assert!(x < 64 && y < 64);
            // La punta di freccia e mano tocca il disegno.
            if matches!(cursor, Cursor::Arrow | Cursor::Hand) {
                let start = (y * 64 + x) as usize * 4;
                assert!(image.pixels[start + 3] > 100, "{cursor:?} {percent}%");
            }
            assert!(!images.contains(&image));
            images.push(image);
        }
        assert_eq!(draw_cursor(Cursor::Hidden, scale, &mut painter), Ok(None));
    }
}

#[test]
fn a_pointed_button_redraws_only_the_buttons() {
    for has_buttons_on_right in [false, true] {
        let mut computer = Computer::new((800, 600), 150);
        computer.open(1, size(300, 200), "Prova");
        let style = Style {
            has_buttons_on_right,
            ..style(&theme())
        };
        computer.manager.set_style(style, appearance());
        computer.update();
        let still = computer.memory.0.clone();
        let bounds = computer.manager.window(computer.key(1)).unwrap();
        let bounds = bounds.bounds(style);
        let start = if has_buttons_on_right {
            bounds.right() - style.buttons_width()
        } else {
            bounds.x
        };
        let point = |computer: &mut Computer, x| {
            let position = Point {
                x: x * Point::UNIT,
                y: (bounds.y + 19) * Point::UNIT,
            };
            computer.manager.pointer_moved(position, NOW);
            let damage = computer.update();
            let whole = computer.redrawn();
            assert!(computer.memory.0 == whole, "{x}");
            damage
                .zones()
                .iter()
                .map(|zone| zone.width() * zone.height())
                .sum::<i32>()
        };
        let most = (style.buttons_width() + 1) * (style.title_height + 1) * 9 / 4;
        for index in 0..3 {
            let x = start + style.button_margin + style.button_width * index + 14;
            let area = point(&mut computer, x);
            assert!(area > 0 && area <= most, "{area} su {most}");
            assert!(computer.memory.0 != still);
        }
        point(&mut computer, bounds.x + 150);
        assert!(computer.memory.0 == still);
    }
}

#[test]
fn hidden_windows_are_not_read() {
    let mut computer = Computer::new((800, 600), 100);
    for window in 1..=4 {
        computer.open(window, size(400, 300), "Prova");
        computer.update();
    }
    computer.manager.toggle_maximized(computer.key(4));
    computer.answer(|_, _| [1, 2, 3, 255]);
    computer.memories.read.set(0);
    computer.update();
    let title = style(&theme()).title_height as usize;
    assert_eq!(computer.memories.read.get(), 800 * (600 - title) * 4);
    assert_eq!(computer.pixel(799, 599), [1, 2, 3]);
}

#[test]
fn a_program_only_decides_its_own_pixels() {
    let mut computer = Computer::new((800, 600), 100);
    computer.update();
    let background = computer.pixel(400, 300);
    // Del tutto trasparente: non si vede ciò che sta sotto, ma il colore del tema.
    computer.request(&Request::Open {
        window: WindowId(1),
        size: size(300, 200),
        minimum: size(50, 50),
        title: Title::new("Invisibile"),
    });
    computer.answer(|_, _| [0; 4]);
    computer.update();
    let surface = theme().theme.colors.surface;
    assert_eq!(computer.pixel(400, 300), [surface.r, surface.g, surface.b]);
    assert_ne!(computer.pixel(400, 300), background);
    let bounds = computer
        .manager
        .window(computer.key(1))
        .unwrap()
        .content_bounds();
    // L'angolo resta arrotondato qualunque cosa contenga.
    computer.answer(|_, _| [255; 4]);
    computer.update();
    assert_ne!(
        computer.pixel(bounds.x, bounds.bottom() - 1),
        [surface.r, surface.g, surface.b]
    );
}

#[test]
fn glass_shows_the_wallpaper_and_never_another_window() {
    let mut computer = Computer::new((800, 600), 100);
    computer.restyle(&Preferences {
        transparency: true,
        ..Preferences::default()
    });
    computer.update();
    let background = computer.pixel(400, 300);
    computer.open(1, size(300, 200), "Dietro");
    computer.answer(|_, _| [255, 0, 0, 255]);
    computer.request(&Request::Open {
        window: WindowId(2),
        size: size(300, 200),
        minimum: size(50, 50),
        title: Title::new("Davanti"),
    });
    computer.answer(|_, _| [0; 4]);
    computer.update();
    let front = computer.manager.window(computer.key(2)).unwrap();
    let bounds = front.content_bounds();
    let behind = computer.manager.window(computer.key(1)).unwrap();
    let area = behind.content_bounds();
    // Un punto in cui le due finestre si sovrappongono.
    let (x, y) = (bounds.x.max(area.x) + 50, bounds.y.max(area.y) + 50);
    assert!(x < bounds.right().min(area.right()) && y < bounds.bottom().min(area.bottom()));
    assert_eq!(computer.pixel(x, y), background);

    // La barra del titolo è una velatura: né lo sfondo né il colore pieno.
    let title = computer.pixel(bounds.x + bounds.width / 2, bounds.y - 3);
    let solid = Computer::new((800, 600), 100);
    assert_ne!(title, background);
    assert_ne!(solid.theme.theme.materials, computer.theme.theme.materials);
}

#[test]
fn images_for_another_scale_fill_the_window() {
    let mut computer = Computer::new((640, 400), 100);
    computer.open(1, size(200, 100), "Prova");
    computer.update();
    // Lo schermo cambia ingrandimento: finché il programma non risponde, l'immagine si adatta.
    let screen = Screen {
        area: computer.screen.area,
        scale: Scale::new(200).unwrap(),
    };
    computer.screen = screen;
    computer.pixels = (1280, 800);
    computer.manager.set_screens(vec![screen]);
    computer.canvas = Canvas::new(screen, computer.pixels, theme(), None);
    computer.memory = Memory(vec![0; 1280 * 800 * 4]);
    computer.update();
    let content = computer
        .manager
        .window(computer.key(1))
        .unwrap()
        .content_bounds();
    for (x, y) in [(20, 10), (100, 50), (199, 60)] {
        let expected = [(x * 3) as u8, (y * 5) as u8, 40];
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let place = ((content.x + x) * 2 + dx, (content.y + y) * 2 + dy);
            let is_border = x == 199;
            assert!(is_border || computer.pixel(place.0, place.1) == expected);
        }
    }
    let area = Area {
        x: 10,
        y: 10,
        size: size(5, 5),
    };
    computer.paint(1, area, [9, 9, 9, 255]);
    computer.update();
    let expected = computer.redrawn();
    assert!(computer.memory.0 == expected);
}

/// Una finestra e la panoramica che la copre, con la sua anteprima.
#[test]
fn previews_replace_the_windows_they_show() {
    let mut computer = Computer::new((800, 600), 100);
    let rights = Rights {
        is_desktop: true,
        ..Rights::default()
    };
    let desktop = Program {
        rights,
        ..Program::new("Scrivania")
    };
    computer.client = computer.manager.connect(desktop).unwrap();
    computer.open(1, size(400, 200), "Prova");
    let half = Area {
        x: 200,
        y: 0,
        size: size(200, 200),
    };
    computer.paint(1, half, [200, 100, 0, 255]);
    let left = Area { x: 0, ..half };
    computer.update();
    computer.paint(1, left, [10, 20, 30, 255]);
    computer.update();
    let content = computer
        .manager
        .window(computer.key(1))
        .unwrap()
        .content_bounds();
    assert_eq!(computer.pixel(content.x + 5, content.y + 5), [10, 20, 30]);

    let window = WindowId(2);
    computer.request(&Request::OpenPanel {
        window,
        panel: Panel {
            place: Place::Free,
            border: 10,
            gap: 10,
            radius: 0,
        },
        size: size(1, 1),
    });
    computer.answer(|_, _| [90, 90, 90, 255]);
    computer.update();
    assert_eq!(computer.pixel(content.x + 5, content.y + 5), [90; 3]);

    let mut number = None;
    while let Some(news) = computer.manager.news(computer.client) {
        computer.manager.news_sent(computer.client, &news);
        if let News::Open(open) = news {
            number = Some(open.number);
        }
    }
    let slot = Slot {
        number: number.unwrap(),
        x: 100,
        y: 100,
        width: 100,
        height: 100,
        corner: 0,
    };
    // Una finestra che non c'è e un riquadro fuori dalla superficie non si vedono.
    let wrong = [
        Slot {
            number: 999,
            ..slot
        },
        Slot { x: 750, ..slot },
        Slot { width: 0, ..slot },
    ];
    let previews = Previews::new(wrong.into_iter().chain([slot]));
    computer.request(&Request::ShowPreviews(window, previews));
    computer.update();
    // Larga il doppio che alta: resta al centro del riquadro.
    assert_eq!(computer.pixel(150, 120), [90; 3]);
    assert_eq!(computer.pixel(120, 150), [10, 20, 30]);
    assert_eq!(computer.pixel(180, 150), [200, 100, 0]);
    // L'anteprima segue la finestra anche mentre è coperta.
    computer.paint(1, left, [60, 70, 80, 255]);
    computer.update();
    assert_eq!(computer.pixel(120, 150), [60, 70, 80]);
    let expected = computer.redrawn();
    assert!(computer.memory.0 == expected);

    // Nel dock la stessa finestra lascia libero un angolo, e le due anteprime non si confondono.
    let dock = WindowId(3);
    computer.request(&Request::OpenPanel {
        window: dock,
        panel: Panel {
            place: Place::Left,
            border: 0,
            gap: 0,
            radius: 0,
        },
        size: size(80, 60),
    });
    computer.answer(|_, _| [30, 30, 30, 255]);
    let small = Slot {
        x: 10,
        y: 10,
        width: 60,
        height: 40,
        corner: 16,
        ..slot
    };
    computer.request(&Request::ShowPreviews(dock, Previews::new([small])));
    computer.update();
    let bounds = computer.manager.window(computer.key(3)).unwrap();
    let Bounds { x, y, .. } = bounds.content_bounds();
    // L'anteprima è larga 60 e alta 30, al centro del riquadro.
    assert_eq!(computer.pixel(x + 20, y + 20), [60, 70, 80]);
    assert_eq!(computer.pixel(x + 60, y + 20), [200, 100, 0]);
    assert_eq!(computer.pixel(x + 60, y + 42), [30; 3]);
    assert_eq!(computer.pixel(120, 150), [60, 70, 80]);
    computer.paint(1, left, [1, 2, 3, 255]);
    computer.update();
    assert_eq!(computer.pixel(x + 20, y + 20), [1, 2, 3]);
    assert_eq!(computer.pixel(120, 150), [1, 2, 3]);
    let expected = computer.redrawn();
    assert!(computer.memory.0 == expected);
    computer.paint(1, left, [60, 70, 80, 255]);
    computer.request(&Request::Close(dock));

    computer.request(&Request::Close(window));
    computer.update();
    assert_eq!(computer.pixel(content.x + 5, content.y + 5), [60, 70, 80]);
    let expected = computer.redrawn();
    assert!(computer.memory.0 == expected);
}

/// Mentre compare, l'anteprima già calcolata si riusa e segue comunque la finestra.
#[test]
fn a_preview_reads_the_window_only_where_it_changes() {
    let mut computer = Computer::new((800, 600), 200);
    let rights = Rights {
        is_desktop: true,
        ..Rights::default()
    };
    let desktop = Program {
        rights,
        ..Program::new("Scrivania")
    };
    computer.client = computer.manager.connect(desktop).unwrap();
    computer.open(1, size(600, 400), "Prova");
    computer.answer(|x, y| [(x * 7) as u8, (y * 3) as u8, x as u8, 255]);
    computer.update();
    let Some(News::Open(open)) = computer.manager.news(computer.client) else {
        panic!("manca la finestra")
    };
    let window = WindowId(2);
    computer.request(&Request::OpenPanel {
        window,
        panel: Panel {
            place: Place::PreviewsAbove { x: 400, y: 20 },
            border: 8,
            gap: 0,
            radius: 8,
        },
        size: size(340, 240),
    });
    computer.answer(|_, _| [90, 90, 90, 200]);
    let slot = Slot {
        number: open.number,
        x: 20,
        y: 20,
        width: 300,
        height: 200,
        corner: 24,
    };
    computer.request(&Request::ShowPreviews(window, Previews::new([slot])));

    let start = Duration::from_secs(5);
    let mut read = Vec::new();
    let mut show = |computer: &mut Computer, time| {
        computer.canvas.set_clock(start + time);
        let before = computer.memories.read.get();
        computer.update();
        read.push(computer.memories.read.get() - before);
    };
    for time in [0, 40, 80] {
        show(&mut computer, Duration::from_millis(time));
    }
    let part = Area {
        x: 101,
        y: 203,
        size: size(333, 51),
    };
    computer.paint(1, part, [200, 100, 0, 255]);
    for time in [120, 160, 400] {
        show(&mut computer, Duration::from_millis(time));
    }
    let expected = computer.redrawn();
    assert!(computer.memory.0 == expected);
    // La finestra è 1200 per 800 pixel, l'anteprima 600 per 400: alla prima immagine si legge tutta.
    let whole = 1200 * 800 * 4;
    assert!(read[0] >= whole, "{read:?}");
    assert!(read[1] < whole && read[2] == read[1], "{read:?}");
    // Poi solo la parte cambiata, che è alta un ottavo.
    assert!(
        read[3] > read[4] && read[3] < read[4] + whole / 2,
        "{read:?}"
    );
    assert_eq!(read[4], read[1]);
}

/// Con `NOVA_IMMAGINI` salva le schermate da guardare.
#[test]
fn the_wallpaper_is_decoded_and_shown() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/design/wallpapers");
    for theme in themes::ALL {
        let path = format!("{folder}/{}.jpg", theme.id.0);
        let wallpaper = Wallpaper::decode(&std::fs::read(path).unwrap()).unwrap();
        let mut computer = Computer::new((1280, 800), 100);
        let resolved = ResolvedTheme {
            theme: *theme,
            ..self::theme()
        };
        computer.canvas = Canvas::new(computer.screen, (1280, 800), resolved, Some(&wallpaper));
        computer.open(1, size(640, 400), "Appunti");
        computer.update();
        computer.open(2, size(480, 300), "Finestra attiva");
        computer.manager.focus(computer.key(2));
        computer.update();
        if let Some(output) = std::env::var_os("NOVA_IMMAGINI") {
            let mut data = b"P6 1280 800 255\n".to_vec();
            let pixels = computer.memory.0.as_chunks::<4>().0;
            data.extend(pixels.iter().flat_map(|[b, g, r, _]| [*r, *g, *b]));
            let name = format!("{}.ppm", theme.id.0);
            std::fs::write(std::path::Path::new(&output).join(name), data).unwrap();
        }
        let first = computer.pixel(3, 3);
        assert!(
            computer
                .memory
                .0
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] != first[2])
        );
    }
}

/// Ciò che riceve un programma che legge lo schermo, nell'ordine dei colori dello schermo.
fn captured(computer: &mut Computer) -> Vec<u8> {
    let mut captured = Vec::new();
    computer.canvas.capture(&computer.memories, |row| {
        for [red, green, blue, alpha] in row.as_chunks().0 {
            captured.extend([*blue, *green, *red, *alpha]);
        }
    });
    captured
}

#[test]
fn a_captured_screen_has_no_cursor_and_no_notice() {
    let mut computer = Computer::new((640, 400), 150);
    computer.open(1, size(300, 200), "Prova");
    computer.update();
    let clean = computer.memory.0.clone();
    let image = draw_cursor(Cursor::Arrow, computer.screen.scale, &mut computer.painter);
    computer.cursor = image.unwrap().map(|image| (image, (300, 300)));
    let text =
        "Un nome troppo lungo per stare tutto dentro a un avviso, quindi va accorciato dal sistema";
    let painter = &mut computer.painter;
    assert_eq!(computer.canvas.set_notice(Some(text), painter), Ok(true));
    assert_eq!(computer.canvas.set_notice(Some(text), painter), Ok(false));
    computer.notice = Some(text);
    computer.update();
    assert_ne!(computer.memory.0, clean);
    let expected = computer.redrawn();
    assert!(computer.memory.0 == expected);
    let surface = theme().theme.colors.surface;
    let middle = computer.pixels.0 as i32 / 2;
    // Sopra al testo, vicino al bordo dell'avviso.
    assert_eq!(
        computer.pixel(middle, 18),
        [surface.r, surface.g, surface.b]
    );

    assert!(captured(&mut computer) == clean);

    // Tolti entrambi, lo schermo torna com'era.
    computer.cursor = None;
    computer.notice = None;
    let painter = &mut computer.painter;
    assert_eq!(computer.canvas.set_notice(None, painter), Ok(true));
    computer.update();
    assert!(computer.memory.0 == clean);
}

#[test]
fn a_new_window_appears_gradually_and_ends_in_its_place() {
    let mut computer = Computer::new((800, 600), 100);
    computer.update();
    let before = computer.memory.0.clone();
    let start = Duration::from_secs(5);
    computer.open(1, size(300, 200), "Prova");
    let mut images = Vec::new();
    let mut captures = Vec::new();
    for time in [0, 40, 80, 400] {
        computer
            .canvas
            .set_clock(start + Duration::from_millis(time));
        computer.update();
        images.push(computer.memory.0.clone());
        captures.push(captured(&mut computer));
        assert_eq!(computer.canvas.is_animating(), time < 400);
    }
    // All'inizio non si vede ancora, alla fine è come se fosse comparsa subito.
    assert_eq!(images[0], before);
    assert_ne!(images[1], images[2]);
    assert_eq!(images[3], computer.redrawn());
    // Chi legge lo schermo trova la finestra già al suo posto.
    assert!(captures.iter().all(|capture| *capture == images[3]));
    computer.canvas.set_clock(start + Duration::from_secs(1));
    assert!(computer.update().is_empty());
}

#[test]
fn a_closed_window_disappears_gradually() {
    let mut computer = Computer::new((800, 600), 100);
    computer.open(1, size(400, 300), "Resta");
    computer.update();
    let without = computer.memory.0.clone();
    computer.open(2, size(300, 200), "Si chiude");
    computer.update();
    let with = computer.memory.0.clone();
    let start = Duration::from_secs(5);
    computer.request(&Request::Close(WindowId(2)));
    let mut images = Vec::new();
    for time in [0, 60, 90, 200] {
        let now = start + Duration::from_millis(time);
        computer.canvas.set_clock(now);
        computer.update();
        images.push(computer.memory.0.clone());
        assert_eq!(computer.canvas.is_animating(), time < 200);
        // Chi legge lo schermo non la trova già più.
        assert!(captured(&mut computer) == without);
    }
    // Il titolo dell'altra, che ora è in uso, cambia subito.
    let middle = (300 * 800 + 400) * 4;
    let color = |image: &[u8]| image[middle..middle + 4].to_vec();
    assert_eq!(color(&images[0]), color(&with));
    assert_ne!(color(&with), color(&without));
    assert!(images[1] != with && images[1] != images[2] && images[2] != without);
    assert!(images[3] == without);
}

#[test]
fn a_locked_screen_shows_nothing_of_what_was_closing() {
    let mut computer = Computer::new((800, 600), 100);
    computer.update();
    let empty = computer.memory.0.clone();
    computer.open(1, size(300, 200), "Riservata");
    computer.open(2, size(300, 200), "Si chiude");
    computer.update();
    computer.canvas.set_clock(Duration::from_secs(5));
    computer.request(&Request::Close(WindowId(2)));
    computer.update();
    assert!(computer.canvas.is_animating());
    computer.manager.lock();
    computer.update();
    assert!(computer.memory.0 == empty);
    assert!(!computer.canvas.is_animating());
}

#[test]
fn without_motion_a_window_closes_at_once() {
    let mut computer = Computer::new((800, 600), 100);
    computer.theme.motion = nova_theme::Motion::Off;
    computer.canvas.set_theme(computer.theme, None);
    computer.update();
    let empty = computer.memory.0.clone();
    computer.open(1, size(300, 200), "Prova");
    computer.update();
    computer.canvas.set_clock(Duration::from_secs(5));
    computer.request(&Request::Close(WindowId(1)));
    computer.update();
    assert!(computer.memory.0 == empty);
}
