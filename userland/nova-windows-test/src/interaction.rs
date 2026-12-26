//! Programma avviato come sessione, che apre due finestre e scrive ciò che ricevono dall'utente. Le azioni
//! sono in `tools/nova-dev`, `interaction.rs`; le immagini attese in
//! `graphics/nova-compositor/examples/interazione.rs`. Vanno cambiati insieme.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    program::run();
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

#[cfg(target_os = "nova")]
mod program {
    use std::os::nova::take_service;
    use std::sync::mpsc::{Sender, channel};
    use std::thread;
    use std::time::Duration;

    use nova_display_client::{
        Access, Area, Control, Display, Door, EVENTS_LENGTH, EventKind, Program, SERVICE, Size,
        Window, WindowId,
    };
    use nova_display_protocol::{Button, Cursor, Phase, Point, Request};
    use nova_rt::ipc::{Channel, Handle};

    const TIMEOUT: Option<Duration> = Some(Duration::from_secs(50));

    struct Content {
        title: &'static str,
        size: (u32, u32),
        cursor: Option<Cursor>,
        pixel: fn(u32, u32) -> [u8; 4],
        /// Tasti che deve ricevere, e nessun altro: le scorciatoie del sistema non arrivano ai programmi.
        keys: &'static [u16],
        text: &'static str,
    }

    const TEXT: Content = Content {
        title: "Testo",
        size: (480, 320),
        cursor: Some(Cursor::Text),
        pixel: |_, y| [250 - (y / 4) as u8, 250, 245, 255],
        // È, Maiusc, A, AltGr, @, B e Alt.
        keys: &[0x2f, 0xe1, 0x04, 0xe6, 0x33, 0x05, 0xe2],
        text: "èA@b",
    };
    const COLORS: Content = Content {
        title: "Colori",
        size: (360, 240),
        cursor: None,
        pixel: |x, y| {
            let alpha = 255 - (x / 2) as u8;
            let blue = (y % 100) * u32::from(alpha) / 255;
            [alpha, alpha / 2, blue as u8, alpha]
        },
        // Sistema due volte, poi Alt tre volte.
        keys: &[0xe3, 0xe3, 0xe2, 0xe2, 0xe2],
        text: "",
    };

    pub(crate) fn run() {
        let service = take_service(SERVICE).and_then(Handle::from_raw);
        let door = Door(Channel(service.expect("servizio grafico assente")));
        let control = Control(door.open().unwrap());
        let (sender, shown) = channel();
        let programs = [TEXT, COLORS].map(|content| {
            let access = Access::Windows(Program::new(content.title));
            let display = Display(control.share(access).unwrap());
            let sender = sender.clone();
            let program = thread::spawn(move || show(&display, &content, &sender));
            // La seconda finestra si apre sopra alla prima.
            shown.recv().unwrap();
            program
        });
        println!("Finestre pronte");
        for program in programs {
            program.join().unwrap();
        }
        println!("Interazione provata");
    }

    /// Posizione in punti interi.
    fn whole(point: Point) -> (i32, i32) {
        (point.x / Point::UNIT, point.y / Point::UNIT)
    }

    fn show(display: &Display, content: &Content, shown: &Sender<()>) {
        let title = content.title;
        let size = |(width, height)| Size::new(width, height).unwrap();
        let wanted = size(content.size);
        let mut window =
            Window::open(display, WindowId(1), wanted, size((100, 100)), title).unwrap();
        let mut is_new = true;
        let mut needs_drawing = false;
        let mut pointer = (0, 0);
        let mut pressed: Vec<u16> = Vec::new();
        let mut keys = Vec::new();
        let mut text = String::new();
        let mut is_repeated = false;
        let mut has_repeated = false;
        let mut buffer = [0; EVENTS_LENGTH];
        loop {
            let events: Vec<_> = display.receive(&mut buffer, TIMEOUT).unwrap().collect();
            for event in events {
                window.handle(display, event.kind).unwrap();
                match event.kind {
                    EventKind::Configured(configuration) => {
                        needs_drawing = true;
                        let size = configuration.size;
                        println!("{title}: {}x{}", size.width(), size.height());
                    }
                    EventKind::Shown(_) if is_new => {
                        is_new = false;
                        if let Some(cursor) = content.cursor {
                            let request = Request::SetCursor(window.id(), cursor);
                            display.send(&request, None).unwrap();
                        }
                        shown.send(()).unwrap();
                    }
                    EventKind::Focused(is_focused) => {
                        println!(
                            "{title}: {}",
                            if is_focused { "attiva" } else { "inattiva" }
                        );
                        // Il rilascio dei tasti premuti non arriva.
                        pressed.clear();
                    }
                    EventKind::PointerMoved { position, .. } => pointer = whole(position),
                    EventKind::PointerButton {
                        button: Button::Primary,
                        is_pressed: true,
                        ..
                    } => println!("{title}: clic in {},{}", pointer.0, pointer.1),
                    EventKind::Scrolled { amount, .. } => {
                        let (x, y) = whole(amount);
                        println!("{title}: scorrimento di {x},{y}");
                    }
                    EventKind::Touch {
                        phase, position, ..
                    } => {
                        let (x, y) = whole(position);
                        match phase {
                            Phase::Down => println!("{title}: tocco in {x},{y}"),
                            Phase::Moved => {}
                            Phase::Up => println!("{title}: tocco finito"),
                            Phase::Cancelled => println!("{title}: tocco annullato"),
                        }
                    }
                    EventKind::Key {
                        code,
                        is_pressed,
                        is_repeated: again,
                        ..
                    } => {
                        is_repeated = again;
                        let known = pressed.iter().position(|key| *key == code);
                        if !is_pressed {
                            let known = known.expect("rilascio di un tasto non premuto");
                            pressed.swap_remove(known);
                        } else if again {
                            assert!(known.is_some());
                            if !has_repeated {
                                println!("{title}: tasto ripetuto");
                            }
                            has_repeated = true;
                        } else {
                            assert!(known.is_none());
                            pressed.push(code);
                            keys.push(code);
                        }
                    }
                    EventKind::Text(character) if !is_repeated => {
                        text.push(character);
                        println!("{title}: scritto {text}");
                    }
                    EventKind::CloseRequested => {
                        assert_eq!(keys, content.keys);
                        assert_eq!(text, content.text);
                        window.close(display).unwrap();
                        println!("{title}: chiusa");
                        return;
                    }
                    _ => {}
                }
            }
            if needs_drawing && window.drawable().is_some() {
                needs_drawing = false;
                draw(display, &mut window, content.pixel);
            }
        }
    }

    fn draw(display: &Display, window: &mut Window, pixel: fn(u32, u32) -> [u8; 4]) {
        let (Some(image), Some((size, _))) = (window.drawable(), window.size()) else {
            return;
        };
        for y in 0..size.height() {
            let row: Vec<u8> = (0..size.width()).flat_map(|x| pixel(x, y)).collect();
            window.write(image, 0, y, &row);
        }
        window
            .present(display, image, &[Area::whole(size)])
            .unwrap();
    }
}
