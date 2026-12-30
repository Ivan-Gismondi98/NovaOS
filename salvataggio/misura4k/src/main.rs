//! Misura locale, fuori dal progetto: dock e anteprime in 4K con lo stesso codice di NOVA OS.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use nova_compositor::{Canvas, Contents, Output, Wallpaper, style};
use nova_desktop::{Installed, Part, State};
use nova_display_protocol::control::{Program, Rights};
use nova_display_protocol::*;
use nova_preferences::{Applications, Preferences};
use nova_renderer::VelloEngine;
use nova_ui::View;
use nova_ui::theme::MinuteOfDay;
use nova_window_manager::{Bounds, ClientId, MemoryId, Screen, WindowManager};

struct Memories(HashMap<MemoryId, Vec<u8>>);
impl Contents for Memories {
    fn read(&self, memory: MemoryId, offset: usize, target: &mut [u8]) {
        if let Some(data) = self.0.get(&memory) {
            target.copy_from_slice(&data[offset..offset + target.len()]);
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

struct Shown {
    id: WindowId,
    panel: Panel,
    size: Size,
    view: View,
    memory: Option<(MemoryId, Layout, Image)>,
    old: Vec<Area>,
    previews: Previews,
}

struct Pc {
    manager: WindowManager,
    canvas: Canvas,
    painter: VelloEngine,
    memories: Memories,
    screen: Memory,
    state: State,
    desktop: ClientId,
    parts: Vec<Option<Shown>>,
    style: EventKind,
    last: u32,
    now: Duration,
    apps: ClientId,
    big: Vec<(WindowId, MemoryId, Layout, Image)>,
}

const FRAME: Duration = Duration::from_nanos(6_944_444);

impl Pc {
    fn new(preferences: &str, windows: u32) -> Self {
        let preferences = Preferences::default().changed(preferences).unwrap();
        let noon = MinuteOfDay::new(12, 0).unwrap();
        let (theme, appearance) = preferences.at(noon, true).unwrap();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../novaos-prove/docs/design/wallpapers");
        let file = std::fs::read(format!("{root}/{}.jpg", theme.theme.id.0)).unwrap();
        let wallpaper = Wallpaper::decode(&file).unwrap();
        let screen = Screen { area: Bounds::new(0, 0, 1920, 1080), scale: Scale::new(200).unwrap() };
        let mut manager = WindowManager::new(style(&theme), vec![screen]);
        manager.set_style(style(&theme), appearance);
        let rights = Rights { is_desktop: true, ..Rights::default() };
        let desktop = manager.connect(Program { rights, ..Program::new("Scrivania") }).unwrap();
        let apps = manager.connect(Program { number: 1, ..Program::new("Agenda") }).unwrap();
        let mut state = State::new("mario");
        state.set_time(20_818 * 24 * 60 + 605);
        let names = ["Agenda", "Banca", "Conti", "Diario", "Elenco", "Foto", "Giochi", "Hotel", "Indici", "Libri"];
        state.set_installed(names.iter().map(|name| Installed {
            name: name.to_lowercase(), title: (*name).into(), description: String::new(), icon: None, permissions: Vec::new(),
        }).collect());
        let mut favorites = Applications::default();
        for name in names { favorites.toggle_favorite(&name.to_lowercase()); }
        state.set_applications(favorites);
        state.set_width(1920.0);
        state.started(1, "agenda");
        let mut pc = Self {
            canvas: Canvas::new(screen, (3840, 2160), theme, Some(&wallpaper)),
            manager, painter: VelloEngine::new(true), memories: Memories(HashMap::new()),
            screen: Memory(vec![0; 3840 * 2160 * 4]), state, desktop,
            parts: (0..Part::COUNT).map(|_| None).collect(),
            style: EventKind::Styled(appearance), last: 0, now: Duration::from_secs(1), apps, big: Vec::new(),
        };
        for id in 1..=windows {
            pc.manager.request(apps, &Request::Open {
                window: WindowId(id), size: Size::new(1600, 900).unwrap(),
                minimum: Size::new(100, 100).unwrap(), title: Title::new(&format!("Finestra {id}")),
            }).unwrap();
            pc.answer_apps();
        }
        for _ in 0..200 { pc.step(); }
        assert_eq!(pc.big.len() as u32, windows);
        for (_, _, layout, _) in &pc.big { assert_eq!((layout.size().width(), layout.size().height()), (3200, 1800)); }
        pc
    }

    fn answer_apps(&mut self) {
        loop {
            let events = self.manager.events(self.apps);
            if events.is_empty() { return; }
            self.manager.sent(self.apps, events.len());
            for event in events {
                let EventKind::Configured(c) = event.kind else { continue };
                let size = c.size.scaled(c.scale).unwrap();
                let layout = Layout::new(size);
                let Some(memory) = self.manager.attach(self.apps, event.window, c.number, layout.length()).unwrap() else { continue };
                let mut data = vec![255u8; layout.length()];
                for (i, p) in data.chunks_exact_mut(4).enumerate() {
                    p[0] = (i / 7) as u8; p[1] = (i / 3201) as u8; p[2] = (event.window.0 * 40) as u8;
                }
                self.memories.0.insert(memory, data);
                self.big.retain(|b| b.0 != event.window);
                self.big.push((event.window, memory, layout, Image::First));
                let damage = Damage::new(&[Area::whole(size)], size);
                self.manager.request(self.apps, &Request::Present(event.window, Image::First, damage)).unwrap();
            }
        }
    }

    /// Un giro della scrivania (come `program.rs`) e uno del servizio grafico. Tempi dei due.
    fn step(&mut self) -> (Duration, Duration) {
        self.now += FRAME;
        self.state.set_now(self.now);
        while let Some(news) = self.manager.news(self.desktop) {
            self.manager.news_sent(self.desktop, &news);
            self.state.apply(news);
        }
        let mut desk = Duration::ZERO;
        let begin = Instant::now();
        // La barra dà il tema alle altre parti.
        for part in Part::ALL {
            let mut other;
            let bar = match &mut self.parts[Part::Bar as usize] {
                Some(bar) => &mut bar.view,
                None => { other = View::clear(false).unwrap(); other.handle(&mut self.state.face(Part::Bar), self.style); &mut other }
            };
            let wanted = self.state.place(part, bar);
            let slot = &mut self.parts[part as usize];
            if let Some(shown) = slot && wanted.is_none_or(|(panel, _)| panel != shown.panel) {
                self.manager.request(self.desktop, &Request::Close(shown.id)).unwrap();
                *slot = None;
            }
            let Some((panel, size)) = wanted else { continue };
            if let Some(shown) = slot {
                let same = if part == Part::Bar { size.height() == shown.size.height() } else { size == shown.size };
                if !same {
                    shown.size = size;
                    self.manager.request(self.desktop, &Request::Resize(shown.id, size)).unwrap();
                }
                continue;
            }
            self.last += 1;
            let id = WindowId(self.last);
            self.manager.request(self.desktop, &Request::OpenPanel { window: id, panel, size }).unwrap();
            let mut view = View::clear(false).unwrap();
            view.handle(&mut self.state.face(part), self.style);
            *slot = Some(Shown { id, panel, size, view, memory: None, old: Vec::new(), previews: Previews::default() });
        }
        desk += begin.elapsed();
        loop {
            let events = self.manager.events(self.desktop);
            if events.is_empty() { break; }
            self.manager.sent(self.desktop, events.len());
            for event in events {
                let Some(part) = Part::ALL.iter().copied().find(|p| self.parts[*p as usize].as_ref().is_some_and(|s| s.id == event.window)) else { continue };
                if let EventKind::Refused(_) = event.kind { panic!("rifiutata") }
                let shown = self.parts[part as usize].as_mut().unwrap();
                shown.view.handle(&mut self.state.face(part), event.kind);
                if let EventKind::Configured(c) = event.kind {
                    if part == Part::Bar { self.state.set_width(c.size.width() as f32); }
                    let layout = Layout::new(c.size.scaled(c.scale).unwrap());
                    if let Some(memory) = self.manager.attach(self.desktop, shown.id, c.number, layout.length()).unwrap() {
                        self.memories.0.insert(memory, vec![0; layout.length()]);
                        shown.memory = Some((memory, layout, Image::Second));
                        shown.old = vec![Area::whole(layout.size())];
                    }
                }
                self.state.observe(part, &mut shown.view);
            }
        }
        for part in Part::ALL {
            let Some(shown) = &mut self.parts[part as usize] else { continue };
            let begin = Instant::now();
            shown.view.invalidate();
            let areas = shown.view.draw(&self.state.face(part)).unwrap();
            if let Some((memory, layout, image)) = &mut shown.memory && !areas.is_empty() {
                let fresh: Vec<Area> = areas.iter().filter_map(|a| Some(Area { x: a.x, y: a.y, size: Size::new(a.width, a.height)? })).collect();
                let next = image.other();
                let data = self.memories.0.get_mut(memory).unwrap();
                let picture = shown.view.image().unwrap();
                for area in fresh.iter().chain(&shown.old) {
                    for y in area.y..area.y + area.size.height() {
                        let row = picture.row(area.x, y, area.size.width());
                        let at = layout.offset(next) + y as usize * layout.stride() + area.x as usize * 4;
                        data[at..at + row.len()].copy_from_slice(row);
                    }
                }
                *image = next;
                let damage = Damage::new(&fresh, layout.size());
                shown.old = fresh;
                self.manager.request(self.desktop, &Request::Present(shown.id, next, damage)).unwrap();
            }
            if let Some(previews) = self.state.previews(part, &mut shown.view) && previews != shown.previews {
                shown.previews = previews;
                self.manager.request(self.desktop, &Request::ShowPreviews(shown.id, previews)).unwrap();
            }
            desk += begin.elapsed();
        }
        self.answer_apps();
        let begin = Instant::now();
        let changed = self.manager.compose(self.now);
        self.canvas.set_clock(self.now);
        self.canvas.update(&self.manager, &changed, &mut self.painter, &self.memories, &mut self.screen).unwrap();
        self.manager.shown(self.now);
        (desk, begin.elapsed())
    }

    /// Porta il puntatore su un punto del dock, in punti.
    fn point(&mut self, x: f32) {
        let shown = self.parts[Part::Dock as usize].as_mut().unwrap();
        let event = EventKind::PointerMoved { time: self.now, position: Point { x: (x * Point::UNIT as f32) as i32, y: 55 * Point::UNIT } };
        self.state.pressed(Part::Dock, event);
        shown.view.handle(&mut self.state.face(Part::Dock), event);
        self.state.observe(Part::Dock, &mut shown.view);
    }
    fn leave(&mut self) {
        let shown = self.parts[Part::Dock as usize].as_mut().unwrap();
        self.state.pressed(Part::Dock, EventKind::PointerLeft);
        shown.view.handle(&mut self.state.face(Part::Dock), EventKind::PointerLeft);
        self.state.observe(Part::Dock, &mut shown.view);
    }
    /// Un'intera finestra cambia, come un video a schermo quasi pieno.
    fn repaint(&mut self) {
        let (window, _, layout, image) = self.big.last_mut().unwrap();
        *image = image.other();
        let damage = Damage::new(&[Area::whole(layout.size())], layout.size());
        self.manager.request(self.apps, &Request::Present(*window, *image, damage)).unwrap();
    }
    fn save(&self, path: &str) {
        let mut out = b"P6\n3840 2160\n255\n".to_vec();
        for p in self.screen.0.chunks_exact(4) { out.extend([p[2], p[1], p[0]]); }
        std::fs::write(path, out).unwrap();
    }
}

fn report(name: &str, times: &[(Duration, Duration)]) {
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let line = |mut v: Vec<f64>| { v.sort_by(f64::total_cmp); (v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1]) };
    let a = line(times.iter().map(|t| ms(t.0)).collect());
    let b = line(times.iter().map(|t| ms(t.1)).collect());
    let total: Vec<f64> = times.iter().map(|t| ms(t.0 + t.1)).collect();
    let over = total.iter().filter(|t| **t > 16.7).count();
    let c = line(total);
    println!("{name:<44} n={:<4} scrivania {:.1}/{:.1}/{:.1}  servizio {:.1}/{:.1}/{:.1}  SOMMA {:.1}/{:.1}/{:.1}  oltre 16,7: {over}",
        times.len(), a.0, a.1, a.2, b.0, b.1, b.2, c.0, c.1, c.2);
}

fn main() {
    println!("mediana/95%/massimo in ms per immagine, 3840x2160 al 200%, un solo filo");
    for transparency in std::env::args().skip(1) {
        let preferences = format!("dock = basso\ntrasparenza = {transparency}");
        println!("--- trasparenza {transparency}");
        for windows in [1, 2, 6] {
            let mut pc = Pc::new(&preferences, windows);
            // Il puntatore attraversa le icone avanti e indietro.
            let mut dock = Vec::new();
            let width = pc.parts[Part::Dock as usize].as_ref().unwrap().size.width() as f32;
            for lap in 0..4 {
                for i in 0..144 {
                    let f = i as f32 / 143.0;
                    let f = if lap % 2 == 0 { f } else { 1.0 - f };
                    pc.point(30.0 + f * (width - 60.0));
                    dock.push(pc.step());
                }
                pc.leave();
                for _ in 0..36 { dock.push(pc.step()); }
            }
            report(&format!("dock, {windows} finestre 3200x1800"), &dock);
            for _ in 0..200 { pc.step(); }
            // Agenda è la prima dopo il launcher.
            let (mut enter, mut still, mut video) = (Vec::new(), Vec::new(), Vec::new());
            for lap in 0..5 {
                pc.point(28.0 + 1.5 * 60.0);
                let mut frames = 0;
                while pc.parts[Part::Peek as usize].is_none() {
                    pc.step();
                    frames += 1;
                    assert!(frames < 200, "anteprime mai comparse");
                }
                assert_eq!(pc.parts[Part::Peek as usize].as_ref().unwrap().previews.slots().count(), windows as usize);
                for _ in 0..30 { enter.push(pc.step()); }
                for _ in 0..30 { still.push(pc.step()); }
                if lap == 0 && windows == 6 { pc.save("/dev/shm/misura4k.ppm"); }
                for _ in 0..20 { pc.repaint(); video.push(pc.step()); }
                pc.leave();
                for _ in 0..150 { pc.step(); }
                assert!(pc.parts[Part::Peek as usize].is_none());
            }
            report(&format!("comparsa di {windows} anteprime"), &enter);
            report(&format!("{windows} anteprime ferme"), &still);
            report(&format!("{windows} anteprime, finestra che cambia tutta"), &video);
        }
    }
}
