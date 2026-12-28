//! Pagine mostrate dal motore vero. Sono in `pagine`, e arrivano al motore come le darebbe il browser.

use std::time::{Duration, Instant};

use nova_engine_client::{Broken, Button, Command, Event, Key, MAX_PART, Point, Size};

const SITE: &str = "https://prova.invalid/";
const PAGES: [(&str, &str, &str); 4] = [
    ("", "text/html", include_str!("../pagine/prima.html")),
    (
        "seconda.html",
        "text/html",
        include_str!("../pagine/seconda.html"),
    ),
    ("stile.css", "text/css", include_str!("../pagine/stile.css")),
    (
        "programma.js",
        "text/javascript",
        include_str!("../pagine/programma.js"),
    ),
];
/// Pagina a cui il browser non risponde.
const SLOW: &str = "lenta.html";
const SIZE: Size = Size {
    width: 640,
    height: 480,
};
const SMALLER: Size = Size {
    width: 500,
    height: 300,
};
/// In QEMU, senza accelerazione, la prima pagina richiede quasi un minuto.
const LONG: Duration = Duration::from_secs(300);
/// Senza immagini nuove per questo tempo, la pagina è ferma.
const CALM: Duration = Duration::from_secs(if cfg!(target_os = "nova") { 4 } else { 1 });
const BUTTON: Point = Point { x: 104, y: 260 };
const FIELD: Point = Point { x: 300, y: 260 };
const LINK: Point = Point { x: 60, y: 321 };
/// Un punto del riquadro sfumato, e il suo colore.
const FRAME: Point = Point { x: 40, y: 165 };
const PURPLE: [u8; 3] = [0x70, 0x30, 0xe0];
/// Qui non c'è nulla.
const EMPTY: Point = Point { x: 600, y: 420 };
/// Sfondo della seconda pagina.
const DARK: [u8; 3] = [0x20, 0x30, 0x40];
const TEXT: &str = "ciao";

/// Il motore: su NOVA OS nel processo isolato, su Linux in uno normale.
pub(crate) trait Motor {
    fn send(&mut self, command: Command) -> Result<(), Broken>;
    fn next(&mut self, timeout: Duration) -> Result<Option<Event>, Broken>;
    fn take_image(&mut self, size: Size, target: &mut Vec<u8>) -> Result<(), Broken>;
}

struct Browser<M> {
    motor: M,
    image: Vec<u8>,
    size: Size,
    images: u32,
    title: String,
    /// Si può tornare indietro, e andare avanti.
    history: (bool, bool),
    loaded: u32,
    crashed: Option<String>,
    /// Il motore attende [`SLOW`].
    waits: bool,
}

impl<M: Motor> Browser<M> {
    /// Gestisce un messaggio. `false` se entro `timeout` non ne arrivano.
    fn step(&mut self, timeout: Duration) -> bool {
        let Some(event) = self.motor.next(timeout).unwrap() else {
            return false;
        };
        match event {
            Event::Image(size) => {
                self.motor.take_image(size, &mut self.image).unwrap();
                self.size = size;
                self.images += 1;
            }
            Event::Title(title) => self.title = title,
            Event::Address {
                has_back,
                has_forward,
                ..
            } => self.history = (has_back, has_forward),
            Event::Loaded => self.loaded += 1,
            Event::Request {
                request, address, ..
            } => self.answer(request, &address),
            Event::Crashed(reason) => self.crashed = Some(reason),
            Event::Cancel(_) => self.waits = false,
            Event::Ready | Event::Alive(_) => {}
        }
        true
    }

    /// L'immagine ha circa questo colore in un punto. Quelle intermedie non sono ancora la pagina.
    fn shows(&self, point: Point, color: [u8; 3]) -> bool {
        let start = usize::from(self.size.width) * point.y as usize + point.x as usize;
        let pixel = self.image.as_chunks::<4>().0.get(start);
        pixel.is_some_and(|pixel| {
            let mut parts = pixel.iter().zip(color);
            parts.all(|(part, expected)| part.abs_diff(expected) < 16)
        })
    }

    fn answer(&mut self, request: u32, address: &str) {
        let name = address.strip_prefix(SITE);
        if name == Some(SLOW) {
            self.waits = true;
            return;
        }
        let page = PAGES.iter().find(|(page, ..)| name == Some(page));
        let Some((_, kind, content)) = page else {
            return self.send(Command::Refuse(request));
        };
        self.send(Command::Respond {
            request,
            status: 200,
            headers: vec![("content-type".into(), kind.as_bytes().to_vec())],
        });
        for part in content.as_bytes().chunks(MAX_PART) {
            self.send(Command::Part(request, part.to_vec()));
        }
        self.send(Command::Complete(request));
    }

    fn send(&mut self, command: Command) {
        self.motor.send(command).unwrap();
    }

    fn wait(&mut self, what: &str, is_done: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !is_done(self) {
            assert!(
                self.step(Duration::from_secs(5)) || start.elapsed() < LONG,
                "{what}: non arriva. Titolo: {}",
                self.title
            );
            assert!(start.elapsed() < LONG, "{what}: non arriva");
        }
    }

    fn settle(&mut self) {
        loop {
            let images = self.images;
            let start = Instant::now();
            while let Some(left) = CALM.checked_sub(start.elapsed()) {
                self.step(left);
            }
            if self.images == images {
                return;
            }
        }
    }

    fn click(&mut self, point: Point) {
        self.send(Command::Move(point));
        self.send(Command::Press(Button::Primary, point));
        self.send(Command::Release(Button::Primary, point));
    }
}

/// Tempi misurati e prima pagina.
pub(crate) struct Seen {
    pub(crate) first: Duration,
    pub(crate) image: Vec<u8>,
}

/// Ripete ciò che farebbe una persona. Il motore è appena partito.
pub(crate) fn check(motor: impl Motor) -> Seen {
    let mut browser = Browser {
        motor,
        image: Vec::new(),
        size: SIZE,
        images: 0,
        title: String::new(),
        history: (false, false),
        loaded: 0,
        crashed: None,
        waits: false,
    };
    let start = Instant::now();
    browser.send(Command::Open(SITE.into()));
    browser.wait("prima pagina", |browser| {
        browser.title == "Prima pagina" && browser.loaded > 0 && browser.shows(FRAME, PURPLE)
    });
    let first = start.elapsed();
    browser.settle();
    assert_eq!(browser.size, SIZE);
    assert_eq!(browser.title, "Prima pagina");
    let image = browser.image.clone();
    println!("Prima pagina mostrata, con testo, sfumature e JavaScript");

    let before = browser.image.clone();
    let start = Instant::now();
    browser.click(BUTTON);
    browser.wait("clic", |browser| browser.title == "Bottone premuto");
    browser.wait("immagine del clic", |browser| browser.image != before);
    println!(
        "Clic arrivato alla pagina, immagine in {:?}",
        start.elapsed()
    );

    browser.click(FIELD);
    for letter in TEXT.chars() {
        browser.send(Command::KeyDown(Key::Character(letter)));
        browser.send(Command::KeyUp(Key::Character(letter)));
    }
    browser.wait("testo", |browser| browser.title == format!("Testo: {TEXT}"));
    println!("Testo scritto nella pagina");

    // Il campo perde il cursore, che lampeggiando cambierebbe sempre l'immagine.
    browser.click(EMPTY);
    browser.settle();
    let still = browser.image.clone();
    browser.send(Command::Scroll(BUTTON, Point { x: 0, y: -200 }));
    browser.wait("scorrimento", |browser| {
        browser.title == "Scorrimento: true" && browser.image != still
    });
    println!("Pagina fatta scorrere");
    browser.send(Command::Scroll(BUTTON, Point { x: 0, y: 1000 }));
    browser.settle();

    browser.click(LINK);
    browser.wait("seconda pagina", |browser| {
        browser.title == "Seconda pagina" && browser.history == (true, false)
    });
    browser.wait("disegno della seconda", |browser| {
        browser.shows(EMPTY, DARK)
    });
    browser.send(Command::Back);
    browser.wait("ritorno", |browser| browser.history == (false, true));
    browser.wait("disegno del ritorno", |browser| {
        browser.shows(FRAME, PURPLE)
    });
    println!("Collegamento seguito, e ritorno alla prima pagina");

    browser.send(Command::Resize(SMALLER));
    browser.wait("dimensione", |browser| browser.size == SMALLER);
    println!("Dimensione cambiata");

    browser.send(Command::Open(format!("{SITE}{SLOW}")));
    browser.wait("pagina lenta", |browser| browser.waits);
    browser.send(Command::Open(format!("{SITE}seconda.html")));
    browser.wait("pagina dopo una lenta", |browser| {
        !browser.waits && browser.title == "Seconda pagina"
    });
    println!("Pagina che non arriva abbandonata per un'altra");

    assert_eq!(browser.crashed, None);
    browser.send(Command::Open("file:///etc/fonts/fonts.conf".into()));
    browser.wait("rifiuto di un file", |browser| browser.crashed.is_some());
    println!("Un file non si apre come pagina");
    Seen { first, image }
}

#[cfg(target_os = "nova")]
mod nova {
    use std::fs;
    use std::path::Path;
    use std::time::Instant;

    use nova_engine_client::{Broken, Command, Engine, Event, LIMIT, Place, Size};

    use super::{Duration, LONG, Motor, SIZE, check};

    /// Prima pagina, che `tools/nova-dev` confronta con quella attesa.
    const IMAGE: &str = "/dati/motore.rgba";

    impl Motor for Engine {
        fn send(&mut self, command: Command) -> Result<(), Broken> {
            Self::send(self, command)
        }

        fn next(&mut self, timeout: Duration) -> Result<Option<Event>, Broken> {
            Self::next(self, timeout)
        }

        fn take_image(&mut self, size: Size, target: &mut Vec<u8>) -> Result<(), Broken> {
            Self::take_image(self, size, target)
        }
    }

    pub(crate) fn run_isolated(root: &Path) {
        let start = Instant::now();
        let place = Place {
            root: root.into(),
            temporary: crate::TEMPORARY.into(),
            limit: LIMIT,
        };
        let mut engine = Engine::start(&place, SIZE, SIZE).unwrap();
        assert_eq!(engine.next(LONG).unwrap(), Some(Event::Ready));
        println!("Motore pronto in {:?}", start.elapsed());
        let seen = check(engine);
        println!("Prima pagina in {:?}", seen.first);
        fs::write(IMAGE, seen.image).unwrap();
    }
}

#[cfg(target_os = "nova")]
pub(crate) use nova::run_isolated;
