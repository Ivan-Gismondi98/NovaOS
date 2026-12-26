//! Usa su Linux la stessa scrivania, con le stesse regole delle finestre, e scrive le azioni e le immagini attese dallo
//! scenario `scrivania`.

#[path = "../../nova-compositor/examples/comune/mod.rs"]
mod comune;

use std::fmt::Write;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use comune::{Desk, Outcome};
use nova_desktop::{Command, Installed, Part, State};
use nova_desktop_test::{FAULT, FAULTS, Notes, SIZE};
use nova_display_protocol::control::{Program, Rights};
use nova_display_protocol::{
    Button, Configuration, EventKind, Image, Modifiers, Panel, Phase, Point, Request, Shortcut,
    Size, Title, WindowId,
};
use nova_preferences::Preferences;
use nova_theme::MinuteOfDay;
use nova_ui::core::Rect;
use nova_ui::{Application, View};
use nova_window_manager::{ClientId, MemoryId, WindowKey};

const SCREEN: (u32, u32) = (1280, 800);
/// Ora in cui la macchina virtuale si accende, e minuti che la prova può durare.
const START: u64 = 10 * 60 + 30;
const MINUTES: u64 = 6;
/// Applicazioni installate, che sono lo stesso programma.
const APPLICATIONS: [&str; 2] = ["appunti", "ricette"];
const NOW: Duration = Duration::ZERO;

/// Ciò che un programma disegna in una finestra.
struct Picture {
    window: WindowId,
    view: View,
    memory: Option<MemoryId>,
    size: Option<Size>,
    /// Ultima immagine consegnata, e dove.
    last: (Image, Vec<u8>),
}

impl Picture {
    fn new(window: WindowId, view: View) -> Self {
        Self {
            window,
            view,
            memory: None,
            size: None,
            last: (Image::First, Vec::new()),
        }
    }

    /// Porta l'immagine all'ultimo stato.
    fn draw(
        &mut self,
        desk: &mut Desk,
        client: ClientId,
        configuration: Option<Configuration>,
        app: &dyn Application,
    ) -> Outcome {
        self.view.invalidate();
        self.view.draw(app)?;
        let pixels = self.view.image().ok_or("immagine assente")?.frame();
        match (configuration, self.memory) {
            (Some(configuration), _) => {
                self.size = configuration.size.scaled(configuration.scale);
                self.memory = Some(desk.show_in(client, self.window, configuration, pixels)?);
            }
            (None, Some(memory)) => {
                if self.last.1 == pixels {
                    return Ok(());
                }
                let image = match self.last.0 {
                    Image::First => Image::Second,
                    Image::Second => Image::First,
                };
                let size = self.size.ok_or("dimensioni")?;
                desk.show_again(client, self.window, memory, image, pixels, size)?;
                self.last = (image, pixels.to_vec());
                return Ok(());
            }
            (None, None) => return Err("finestra senza dimensioni".into()),
        }
        self.last = (Image::First, pixels.to_vec());
        Ok(())
    }
}

/// Applicazione aperta.
struct Running {
    client: ClientId,
    picture: Picture,
    app: Notes,
}

/// La scrivania collegata, come fa `program.rs` di `nova-desktop`.
struct Shell {
    client: ClientId,
    /// Nell'ordine di [`Part::ALL`].
    parts: [Option<(Picture, Panel, Size)>; 3],
    style: Option<EventKind>,
    last_window: u32,
}

/// Il computer di un utente.
struct Session {
    desk: Desk,
    state: State,
    shell: Option<Shell>,
    applications: Vec<Running>,
    pointer: (i32, i32),
    output: PathBuf,
    actions: String,
    name: &'static str,
}

fn point(x: i32, y: i32) -> Point {
    Point {
        x: x * Point::UNIT,
        y: y * Point::UNIT,
    }
}

fn state(name: &str) -> State {
    let mut state = State::new(name);
    state.set_time(START);
    state.set_installed(
        APPLICATIONS
            .map(|name| Installed {
                name: name.into(),
                title: format!("{}{}", name[..1].to_uppercase(), &name[1..]),
            })
            .into(),
    );
    state
}

impl Session {
    fn start(name: &'static str, preferences: &str, output: PathBuf) -> Outcome<Self> {
        let mut desk = Desk::new()?;
        let preferences = Preferences::default()
            .changed(preferences)
            .map_err(|error| format!("{error:?}"))?;
        let noon = MinuteOfDay::new(12, 0).ok_or("ora")?;
        let (theme, appearance) = preferences.at(noon).map_err(|error| format!("{error:?}"))?;
        desk.restyle(theme, appearance)?;
        let mut session = Self {
            desk,
            state: state(name),
            shell: None,
            applications: Vec::new(),
            pointer: (SCREEN.0 as i32 / 2, SCREEN.1 as i32 / 2),
            output,
            actions: String::new(),
            name,
        };
        session.line(&format!("attendi Scrivania di {name}"));
        session.connect()?;
        session.settle()?;
        session.write_clock()?;
        Ok(session)
    }

    fn line(&mut self, line: &str) {
        self.actions.push_str(line);
        self.actions.push('\n');
    }

    fn connect(&mut self) -> Outcome {
        let program = Program {
            rights: Rights {
                is_desktop: true,
                ..Rights::default()
            },
            ..Program::new("Scrivania")
        };
        let client = self
            .desk
            .windows
            .connect(program)
            .ok_or("troppi programmi")?;
        self.shell = Some(Shell {
            client,
            parts: [const { None }; 3],
            style: None,
            last_window: 0,
        });
        Ok(())
    }

    /// Fa avanzare tutti i programmi finché non cambia più nulla.
    fn settle(&mut self) -> Outcome {
        for _ in 0..8 {
            self.run_applications()?;
            self.run_shell()?;
            self.desk.advance();
        }
        Ok(())
    }

    fn run_applications(&mut self) -> Outcome {
        for running in &mut self.applications {
            let mut configuration = None;
            for event in self.desk.events(running.client) {
                if let EventKind::Configured(new) = event {
                    configuration = Some(new);
                }
                running.picture.view.handle(&mut running.app, event);
            }
            running
                .picture
                .draw(&mut self.desk, running.client, configuration, &running.app)?;
            if let Some(title) = running.app.title() {
                let request = Request::SetTitle(running.picture.window, Title::new(title));
                self.desk.request(running.client, &request)?;
            }
        }
        Ok(())
    }

    fn run_shell(&mut self) -> Outcome {
        let Some(shell) = &mut self.shell else {
            return Ok(());
        };
        let client = shell.client;
        let mut configurations = [None; 3];
        let events = self.desk.windows.events(client);
        self.desk.windows.sent(client, events.len());
        for event in events {
            if let EventKind::Called(shortcut) = event.kind {
                let part = self.state.called(shortcut);
                if let Some((picture, ..)) = &shell.parts[part as usize] {
                    let request = Request::TakeKeyboard(picture.window);
                    self.desk.request(client, &request)?;
                }
                continue;
            }
            let is_style = matches!(event.kind, EventKind::Styled(_));
            if is_style {
                shell.style = Some(event.kind);
            }
            for part in Part::ALL {
                let Some((picture, ..)) = &mut shell.parts[part as usize] else {
                    continue;
                };
                if !is_style && picture.window != event.window {
                    continue;
                }
                picture.view.handle(&mut self.state.face(part), event.kind);
                match event.kind {
                    EventKind::Configured(new) => {
                        configurations[part as usize] = Some(new);
                        if part == Part::Bar {
                            self.state.set_width(new.size.width() as f32);
                        }
                    }
                    EventKind::Focused(is_focused) if self.state.focused(part, is_focused) => {
                        picture.view.show_focus(&mut self.state.face(part));
                    }
                    _ => {}
                }
            }
        }
        while let Some(news) = self.desk.windows.news(client) {
            self.desk.windows.news_sent(client, &news);
            self.state.apply(news);
        }
        for command in self.state.take_commands() {
            match command {
                Command::Activate(number) => {
                    self.desk.request(client, &Request::Activate(number))?;
                }
                Command::ReturnKeyboard => self.desk.request(client, &Request::ReturnKeyboard)?,
                Command::Launch(name) => {
                    let number = self.applications.len() as u32 + 1;
                    let program = Program {
                        number,
                        ..Program::new("Appunti")
                    };
                    let client = self.desk.windows.connect(program).ok_or("programmi")?;
                    let size = Size::new(SIZE.0, SIZE.1).ok_or("dimensioni")?;
                    let request = Request::Open {
                        window: comune::WINDOW,
                        size,
                        minimum: size,
                        title: Title::new("Appunti"),
                    };
                    self.desk.request(client, &request)?;
                    self.applications.push(Running {
                        client,
                        picture: Picture::new(comune::WINDOW, View::new(true)?),
                        app: Notes::default(),
                    });
                    self.state.started(number, name);
                }
                Command::LogOut => {}
            }
        }
        self.arrange(&mut configurations)?;
        let Some(shell) = &mut self.shell else {
            return Ok(());
        };
        for part in Part::ALL {
            if let Some((picture, ..)) = &mut shell.parts[part as usize]
                && (picture.memory.is_some() || configurations[part as usize].is_some())
            {
                let face = self.state.face(part);
                picture.draw(&mut self.desk, client, configurations[part as usize], &face)?;
            }
        }
        Ok(())
    }

    fn arrange(&mut self, configurations: &mut [Option<Configuration>; 3]) -> Outcome {
        let Some(shell) = &mut self.shell else {
            return Ok(());
        };
        let client = shell.client;
        for part in Part::ALL {
            let wanted = match &mut shell.parts[0] {
                Some((bar, ..)) => self.state.place(part, &mut bar.view),
                None => self.state.place(part, &mut View::clear(true)?),
            };
            let slot = &mut shell.parts[part as usize];
            if let Some((picture, panel, size)) = slot {
                match wanted {
                    Some((new, wanted)) if new == *panel => {
                        let is_same = wanted.height() == size.height()
                            && (part == Part::Bar || wanted.width() == size.width());
                        if !is_same {
                            *size = wanted;
                            self.desk
                                .request(client, &Request::Resize(picture.window, wanted))?;
                        }
                        continue;
                    }
                    _ => {
                        self.desk.request(client, &Request::Close(picture.window))?;
                        *slot = None;
                        configurations[part as usize] = None;
                    }
                }
            }
            if let Some((panel, size)) = wanted {
                shell.last_window += 1;
                let window = WindowId(shell.last_window);
                self.desk.request(
                    client,
                    &Request::OpenPanel {
                        window,
                        panel,
                        size,
                    },
                )?;
                let mut view = View::clear(true)?;
                if let Some(style) = shell.style {
                    view.handle(&mut self.state.face(part), style);
                }
                *slot = Some((Picture::new(window, view), panel, size));
            }
        }
        if let Some((bar, ..)) = &shell.parts[0] {
            let margins = self.state.margins(bar.view.theme());
            self.desk.request(client, &Request::Reserve(margins))?;
        }
        Ok(())
    }

    /// Posto sullo schermo di un componente della scrivania.
    fn find(&mut self, part: Part, label: &str) -> Outcome<Rect> {
        let shell = self.shell.as_mut().ok_or("scrivania assente")?;
        let (picture, ..) = shell.parts[part as usize].as_mut().ok_or("parte assente")?;
        let nodes = picture.view.semantics(&self.state.face(part));
        let node = nodes.iter().find(|node| node.name == label);
        let bounds = node.ok_or_else(|| format!("{label} assente"))?.bounds;
        let key = WindowKey {
            client: shell.client,
            window: picture.window,
        };
        let window = self.desk.windows.window(key).ok_or("finestra")?;
        let place = window.content_bounds();
        Ok(Rect {
            x: bounds.x + place.x as f32,
            y: bounds.y + place.y as f32,
            ..bounds
        })
    }

    fn center(&mut self, part: Part, label: &str) -> Outcome<(i32, i32)> {
        let center = self.find(part, label)?.center();
        Ok((center.x as i32, center.y as i32))
    }

    fn point_at(&mut self, x: i32, y: i32) -> Outcome {
        self.pointer = (x, y);
        self.line(&format!("punta {x} {y}"));
        self.desk.windows.pointer_moved(point(x, y), NOW);
        self.settle()
    }

    fn click_at(&mut self, x: i32, y: i32) -> Outcome {
        self.point_at(x, y)?;
        for (is_pressed, line) in [(true, "premi"), (false, "rilascia")] {
            self.line(line);
            self.desk
                .windows
                .pointer_button(Button::Primary, is_pressed, NOW);
            self.settle()?;
        }
        Ok(())
    }

    fn click(&mut self, part: Part, label: &str) -> Outcome {
        let (x, y) = self.center(part, label)?;
        self.click_at(x, y)
    }

    fn touch(&mut self, part: Part, label: &str) -> Outcome {
        let (x, y) = self.center(part, label)?;
        self.line(&format!("dito-giu {x} {y}"));
        for phase in [Phase::Down, Phase::Up] {
            self.desk.windows.touch(1, phase, point(x, y));
            self.desk.windows.touch_frame(NOW);
            self.settle()?;
        }
        self.line("dito-su");
        Ok(())
    }

    /// Preme un tasto con questo codice e questo nome per QEMU.
    fn key(&mut self, code: u16, name: &str) -> Outcome {
        self.line(&format!("tasti {name}"));
        for is_pressed in [true, false] {
            self.desk
                .windows
                .key(code, is_pressed, false, Modifiers::default(), NOW);
        }
        self.settle()
    }

    fn write(&mut self, text: &str) -> Outcome {
        for letter in text.chars() {
            self.line(&format!("tasti {letter}"));
            self.desk.windows.text(letter);
            self.settle()?;
        }
        Ok(())
    }

    fn call(&mut self, shortcut: Shortcut, name: &str) -> Outcome {
        self.line(&format!("tasti meta_l {name}"));
        self.desk.windows.call_desktop(shortcut);
        self.settle()
    }

    fn maximize(&mut self) -> Outcome {
        self.line("tasti meta_l up");
        let key = self.desk.windows.active().ok_or("nessuna finestra")?;
        self.desk.windows.toggle_maximized(key);
        self.settle()
    }

    /// Salva lo schermo.
    fn look(&mut self, name: &str) -> Outcome {
        self.settle()?;
        let name = format!("{}-{name}", self.name);
        self.desk.save(&self.output.join(format!("{name}.bgrx")))?;
        let verb = match self.shell {
            Some(_) => "guarda",
            None => "guarda-senza-barra",
        };
        self.line(&format!("{verb} {name}"));
        Ok(())
    }

    /// La parte della barra con l'orologio, per ogni minuto in cui la prova può trovarsi.
    fn write_clock(&mut self) -> Outcome {
        // Il contorno di un pulsante con la tastiera ne esce di poco.
        let left = self.find(Part::Bar, "Finestre")?.right() as u32 + 8;
        let right = self.find(Part::Bar, self.name)?.x as u32 - 8;
        let height = self.find(Part::Bar, "Finestre")?.bottom() as u32;
        let path = self.output.join("orologio.tmp");
        for minute in 0..MINUTES {
            self.state.set_time(START + minute);
            self.settle()?;
            self.desk.save(&path)?;
            let pixels = fs::read(&path)?;
            let mut strip = Vec::new();
            for y in 0..height {
                let row = |x: u32| ((y * SCREEN.0 + x) * 4) as usize;
                strip.extend_from_slice(&pixels[row(left)..row(right)]);
            }
            let name = format!("orologio-{}-{minute}.bgrx", self.name);
            fs::write(self.output.join(name), strip)?;
        }
        fs::remove_file(path)?;
        self.state.set_time(START);
        let width = right - left;
        let mut line = String::new();
        write!(
            line,
            "orologio {} {MINUTES} {left} 0 {width} {height}",
            self.name
        )?;
        self.line(&line);
        self.settle()
    }

    fn end(self) -> String {
        self.actions
    }
}

const TAB: (u16, &str) = (0x2b, "tab");
const ENTER: (u16, &str) = (0x28, "ret");
const DOWN: (u16, &str) = (0x51, "down");
const ESCAPE: (u16, &str) = (0x29, "esc");

/// Mouse, tastiera e tocco, poi le interruzioni.
fn mario(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Bar, "Finestre")?;
    session.look("nessuna-finestra")?;
    session.key(ESCAPE.0, ESCAPE.1)?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.touch(Part::Dock, "Ricette")?;
    session.look("ricette")?;

    session.call(Shortcut::Bar, "b")?;
    session.look("barra-con-la-tastiera")?;
    session.key(ENTER.0, ENTER.1)?;
    session.look("finestre-con-la-tastiera")?;
    session.key(DOWN.0, DOWN.1)?;
    session.key(ENTER.0, ENTER.1)?;
    session.look("davanti")?;
    session.call(Shortcut::Dock, "t")?;
    session.key(DOWN.0, DOWN.1)?;
    session.look("dock-con-la-tastiera")?;
    session.key(ESCAPE.0, ESCAPE.1)?;
    session.maximize()?;
    session.look("ingrandita")?;

    // Un clic nel campo, poi il titolo che interrompe la scrivania.
    session.click_at(300, 130)?;
    session.write(FAULT)?;
    let shell = session.shell.take().ok_or("scrivania assente")?;
    session.desk.windows.disconnect(shell.client);
    let delay = 250 << (FAULTS - 1);
    session.line(&format!("attendi riparte tra {delay} ms"));
    session.write("i")?;
    session.look("senza-scrivania")?;
    let mut fresh = state(session.name);
    for (number, name) in (1..).zip(APPLICATIONS) {
        fresh.started(number, name);
    }
    session.state = fresh;
    session.connect()?;
    session.look("ripartita")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("ancora-ricette")?;

    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Il dock laterale di Cosmic, e l'uscita con la sola tastiera.
fn anna(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("aperta")?;
    session.maximize()?;
    session.look("ingrandita")?;
    session.call(Shortcut::Bar, "b")?;
    session.key(TAB.0, TAB.1)?;
    session.key(ENTER.0, ENTER.1)?;
    session.look("utente")?;
    session.key(ENTER.0, ENTER.1)
}

/// Testo grande in Deep Blue.
fn luca(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("aperta")?;
    session.click(Part::Bar, "Finestre")?;
    session.look("finestre")?;
    // Premere fuori chiude il menu.
    session.click_at(1000, 600)?;
    session.look("menu-chiuso")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

type Script = fn(&mut Session) -> Outcome;

/// Utenti con le loro preferenze, che `tools/nova-dev` scrive sul disco.
const USERS: [(&str, &str, Script); 3] = [
    ("mario", "", mario),
    ("anna", "aspetto = scuro\ntema-scuro = cosmic", anna),
    (
        "luca",
        "aspetto = scuro\ntema-scuro = deep-blue\ntesto = 150%",
        luca,
    ),
];

fn main() -> Outcome {
    let output = std::env::args_os().nth(1).ok_or("manca la cartella")?;
    let output = PathBuf::from(output);
    fs::create_dir_all(&output)?;
    let mut actions = String::new();
    for (name, preferences, script) in USERS {
        let mut session = Session::start(name, preferences, output.clone())?;
        script(&mut session)?;
        actions += &session.end();
    }
    fs::write(output.join("azioni.txt"), actions)?;
    Ok(())
}
