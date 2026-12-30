//! Pagine mostrate dal motore vero. Sono in `pagine`, e arrivano al motore come le darebbe il browser.

use std::time::{Duration, Instant};

use nova_engine_client::{
    Answer, Broken, Button, Command, Cursor, Event, Key, MAX_PART, Modifiers, Point, Question, Size,
};

const SITE: &str = "https://prova.nova.invalid/";
const PAGES: [(&str, &str, &str); 6] = [
    ("", "text/html", include_str!("../pagine/prima.html")),
    (
        "seconda.html",
        "text/html",
        include_str!("../pagine/seconda.html"),
    ),
    (
        "controlli.html",
        "text/html",
        include_str!("../pagine/controlli.html"),
    ),
    (
        "resa.html",
        "text/html",
        include_str!("../pagine/resa.html"),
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
/// I riquadri di `resa.html`, da sinistra. Il loro centro è a questa distanza dal precedente.
const SHOWN: [&str; 12] = [
    "icona con il proprio spazio dei nomi",
    "icona con due spazi dei nomi",
    "icona presa da un'altra parte della pagina",
    "icona presa nel modo vecchio",
    "proporzioni",
    "elemento osservato",
    "foglio di stile adottato",
    "icona vista attraverso un'immagine",
    "immagine con le sole proporzioni",
    "testo sfumato",
    "sfumatura colorata dal foglio di stile",
    "stile che dipende dal contenuto",
];
const STEP: usize = 50;
const GREEN: [u8; 3] = [0x10, 0xc0, 0x40];
const TEXT: &str = "ciao";

/// Attende che il motore sia pronto. Al primo avvio consegna prima i programmi con cui disegna, da conservare.
pub(crate) fn wait_ready(motor: &mut impl Motor, timeout: Duration) {
    let first = loop {
        match motor.next(timeout).unwrap() {
            Some(Event::Programs(_)) => {}
            event => break event,
        }
    };
    assert_eq!(first, Some(Event::Ready));
}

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
    cursor: Cursor,
    copied: Option<String>,
    question: Option<(u32, Question)>,
    /// Una pagina intera che non è arrivata.
    missing: Option<String>,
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
                request,
                is_page,
                address,
                ..
            } => self.answer(request, is_page, address),
            // Le pagine di tutti i siti restano in questo motore.
            Event::Visit { request, .. } => self.send(Command::Go(request)),
            Event::Cursor(cursor) => self.cursor = cursor,
            Event::Copied(text) => self.copied = Some(text),
            Event::Ask(number, question) => self.question = Some((number, question)),
            Event::Withdraw(_) => self.question = None,
            Event::Crashed(reason) => self.crashed = Some(reason),
            Event::Cancel(_) => self.waits = false,
            // Qui il motore non ha una rete.
            Event::Failed(address) => self.missing = Some(address),
            // Questa prova usa una sola scheda.
            Event::Tab(_)
            | Event::Opened(_)
            | Event::Closed
            | Event::Sites(_)
            | Event::Cookies { .. }
            | Event::Programs(_)
            | Event::Notify { .. }
            | Event::Download { .. }
            | Event::Piece(..)
            | Event::Downloaded(..)
            | Event::Ready
            | Event::Alive(_)
            | Event::Loading
            | Event::Link(..)
            | Event::Sound(..)
            | Event::Hush(_)
            | Event::Found(..)
            | Event::Blocked(_)
            | Event::Password => {}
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

    fn answer(&mut self, request: u32, is_page: bool, address: String) {
        let name = address.strip_prefix(SITE);
        if name == Some(SLOW) {
            self.waits = true;
            return;
        }
        let page = PAGES.iter().find(|(page, ..)| name == Some(page));
        let Some((_, kind, content)) = page else {
            self.missing = is_page.then_some(address);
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

    fn write(&mut self, letter: char, held: Modifiers) {
        self.send(Command::KeyDown(Key::Character(letter), held));
        self.send(Command::KeyUp(Key::Character(letter), held));
    }

    /// Attende una domanda della pagina.
    fn asked(&mut self) -> (u32, Question) {
        self.wait("domanda", |browser| browser.question.is_some());
        self.question.take().unwrap()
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
        cursor: Cursor::Arrow,
        copied: None,
        question: None,
        missing: None,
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
        browser.write(letter, Modifiers::default());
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

    check_controls(&mut browser);
    check_rendering(&mut browser);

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

/// Ciò che i siti di oggi danno per scontato.
fn check_rendering<M: Motor>(browser: &mut Browser<M>) {
    browser.send(Command::Open(format!("{SITE}resa.html")));
    browser.wait("resa", |browser| {
        browser.title == "Resa" && browser.shows(EMPTY, DARK)
    });
    for (name, x) in SHOWN.into_iter().zip((40..).step_by(STEP)) {
        browser.wait(name, |browser| browser.shows(Point { x, y: 40 }, GREEN));
    }
    println!("Icone, proporzioni, elementi osservati e stili adottati");
}

/// Ciò che la pagina non può fare da sola: menu, domande, appunti, puntatore.
fn check_controls<M: Motor>(browser: &mut Browser<M>) {
    let place = |y| Point { x: 100, y };
    let (field, choice, questions, link) = (place(35), place(85), place(135), place(178));
    let title = |expected: &'static str| move |browser: &Browser<M>| browser.title == expected;
    browser.send(Command::Open(format!("{SITE}controlli.html")));
    browser.wait("controlli", |browser| {
        browser.title == "Controlli" && browser.shows(EMPTY, DARK)
    });
    browser.settle();

    browser.send(Command::Move(link));
    browser.wait("mano", |browser| browser.cursor == Cursor::Hand);
    browser.send(Command::Move(EMPTY));
    browser.wait("freccia", |browser| browser.cursor == Cursor::Arrow);

    browser.click(field);
    let control = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    browser.write('b', control);
    browser.wait("Ctrl", title("Tasto: b false"));
    browser.write('a', control);
    browser.wait("tutto scelto", title("Tasto: a false"));
    browser.send(Command::Copy);
    browser.wait("copia", |browser| {
        browser.copied.as_deref() == Some("copiami")
    });
    browser.send(Command::Paste("perché".into()));
    browser.wait("incolla", title("Campo: perché"));
    for (area, text, expected) in [
        (place(235), "due parole", "Foglio: due parole"),
        (place(285), "ciao", "Messaggio: ciao"),
    ] {
        browser.click(area);
        browser.send(Command::Paste(text.into()));
        browser.wait("incolla in un riquadro", title(expected));
    }
    println!("Puntatore, combinazioni di tasti, copia e incolla");

    browser.click(choice);
    // Il primo menu può chiudersi subito, e aprirsi di nuovo.
    browser.settle();
    let (number, question) = browser.asked();
    let Question::Choice {
        choices,
        is_multiple: false,
        area,
    } = question
    else {
        panic!("{question:?}");
    };
    let labels: Vec<_> = choices.iter().map(|choice| &choice.label[..]).collect();
    assert_eq!(labels, ["Milano", "Centro", "Roma", "Terni"]);
    assert!(choices[0].is_selected && choices[1].is_title && choices[3].is_disabled);
    assert_eq!((area.start.x, area.start.y, area.width), (20, 70, 200));
    // Titoli e voci disattivate non si scelgono.
    browser.send(Command::Answer(number, Answer::Choices(vec![2])));
    browser.wait("scelta", title("Scelta: Roma"));

    browser.click(questions);
    let (number, question) = browser.asked();
    assert_eq!(question, Question::Alert("Avviso".into()));
    browser.send(Command::Answer(number, Answer::Confirm));
    let (number, question) = browser.asked();
    assert_eq!(question, Question::Confirm("Continuare?".into()));
    browser.send(Command::Answer(number, Answer::Dismiss));
    let (number, question) = browser.asked();
    let (message, value) = ("Nome?".into(), "Anna".into());
    assert_eq!(question, Question::Text { message, value });
    browser.send(Command::Answer(number, Answer::Text("Luca".into())));
    browser.wait("risposte", title("Risposte: false Luca"));
    println!("Menu e domande della pagina, con le risposte");

    browser.send(Command::Reload);
    browser.wait("ricarica", title("Controlli"));
    browser.settle();
    browser.send(Command::Scale(200));
    browser.wait("ingrandimento", title("Scala: 2 320"));
    browser.send(Command::Scale(100));
    browser.wait("grandezza normale", title("Scala: 1 640"));
    browser.send(Command::Open(
        "data:text/html,<title>Dentro</title><img src='data:,' onerror='document.title+=1'>".into(),
    ));
    browser.wait("pagina nell'indirizzo", title("Dentro1"));
    browser.send(Command::Open("https://altrove.invalid/".into()));
    browser.wait("pagina non trovata", |browser| {
        browser.missing.as_deref() == Some("https://altrove.invalid/")
    });
    println!("Ricarica, ingrandimento e pagina non trovata");
}

#[cfg(target_os = "nova")]
mod nova {
    use std::fs;
    use std::path::Path;
    use std::time::Instant;

    use nova_engine_client::{
        Broken, Command, Engine, Event, LIMIT, MEMORY, Place, Size, no_network,
    };

    use super::{Duration, LONG, Motor, SIZE, check, wait_ready};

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
            memory: MEMORY,
            limit: LIMIT,
        };
        let mut engine =
            Engine::start(&place, SIZE, SIZE, |replies| Ok(no_network(replies))).unwrap();
        wait_ready(&mut engine, LONG);
        println!("Motore pronto in {:?}", start.elapsed());
        let seen = check(engine);
        println!("Prima pagina in {:?}", seen.first);
        fs::write(IMAGE, seen.image).unwrap();
    }
}

#[cfg(target_os = "nova")]
pub(crate) use nova::run_isolated;
