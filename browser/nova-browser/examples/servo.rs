//! La finestra sopra al motore vero, su Linux: prova le pagine del browser e ne conserva le immagini.
//!
//! `cargo run --example servo -- <motore> <cartella>`

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

#[path = "../tests/comune/mod.rs"]
mod comune;

use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use comune::Window;
use nova_browser::{ANSWER, BACK, CHOICE, CONFIRM, LISTED, PAGE, RETURN, no_speakers, start_local};
use nova_browser_network::Local;
use nova_ui::Application as _;
use nova_ui::core::WidgetId;

const LIMIT: Duration = Duration::from_secs(10);

struct Test {
    window: Window,
    folder: PathBuf,
}

impl Test {
    /// Attende che la finestra sia come deve.
    fn wait(&mut self, what: &str, is_done: impl Fn(&mut Window) -> bool) {
        let begin = Instant::now();
        while !is_done(&mut self.window) {
            if begin.elapsed() > LIMIT {
                self.save("errore");
                panic!("{what}: {:?}", self.window.browser.title());
            }
            self.window.settle();
            thread::sleep(Duration::from_millis(5));
        }
        println!("{what}: {:?}", begin.elapsed());
    }

    /// Lascia arrivare ciò che non cambia il resto della finestra, come un'altra immagine.
    fn rest(&mut self) {
        for _ in 0..40 {
            self.window.settle();
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_title(&mut self, title: &str) {
        let title = format!("{title} - NOVA Browser");
        self.wait(&title, |window| {
            window.browser.title() == Some(&title) && window.has("Ricarica")
        });
        self.rest();
    }

    fn save(&mut self, name: &str) {
        self.window.view.invalidate();
        self.window.view.draw(&self.window.browser).unwrap();
        let frame = self.window.view.image().unwrap().frame();
        let pixels = frame.as_chunks::<4>().0;
        let size = self.window.size;
        let mut image = format!("P6\n{} {}\n255\n", size.0, size.1).into_bytes();
        image.extend(pixels.iter().flat_map(|pixel| &pixel[..3]));
        fs::write(self.folder.join(format!("{name}.ppm")), image).unwrap();
    }

    /// Preme un punto della pagina.
    fn click_page(&mut self, x: f32, y: f32) {
        let top = self.window.find(PAGE).unwrap().bounds.y;
        self.window.click_at(x, top + y);
        self.rest();
    }

    fn click(&mut self, id: WidgetId) {
        self.window.click(id);
        self.rest();
    }
}

fn main() {
    let mut arguments = env::args_os().skip(1).map(PathBuf::from);
    let (Some(program), Some(folder)) = (arguments.next(), arguments.next()) else {
        panic!("uso: servo <motore> <cartella>");
    };
    fs::create_dir_all(&folder).unwrap();
    let window = Window::new(Box::new(move |size, _| {
        start_local(
            &program,
            "Europe/Rome",
            size,
            Local::default(),
            &[],
            no_speakers(),
        )
    }));
    let mut test = Test { window, folder };
    test.wait("motore pronto", |window| window.has("Pronto."));
    test.save("inizio");
    test.click(LISTED.item(0));
    test.wait_title("Testo e colori");
    test.save("testo");
    test.window.visit("nova:prova/moduli.html");
    test.wait_title("Moduli");
    test.save("moduli");
    // Il campo «Nome», poi il menu, poi la domanda.
    test.click_page(300.0, 265.0);
    test.window.write("Anna");
    test.click_page(300.0, 357.0);
    test.wait("menu", |window| window.find(CHOICE.item(1)).is_some());
    test.save("menu");
    test.click(CHOICE.item(3));
    test.click_page(240.0, 419.0);
    test.wait("domanda", |window| window.find(ANSWER).is_some());
    test.save("domanda");
    test.click(CONFIRM);
    test.wait("conferma", |window| window.has("«Ti chiami Anna?»"));
    test.click(CONFIRM);
    test.save("risposta");
    test.click_page(110.0, 419.0);
    test.wait("modulo inviato", |window| {
        window.address().contains("?nome=Anna")
    });
    test.rest();
    test.save("inviato");
    test.click(BACK);
    test.wait("indietro", |window| !window.address().contains('?'));
    test.click(BACK);
    test.wait_title("Testo e colori");
    // Un collegamento verso un sito vero, e la pagina di prima ancora al suo posto.
    test.click_page(560.0, 558.0);
    test.wait("collegamento", |window| {
        window.has("«https://example.com/»")
    });
    test.click(RETURN);
    test.save("tornato");
    test.click_page(65.0, 129.0);
    test.wait_title("Moduli");
    test.window.visit("nova:prova/disegno.html");
    test.wait_title("Disegno");
    test.window.visit("esempio.it");
    test.wait("senza rete", |window| window.find(RETURN).is_some());
    test.save("sito");
    test.click(RETURN);
    test.save("disegno");
    test.window.resize(800, 500, 150);
    test.rest();
    test.save("grande");
}
