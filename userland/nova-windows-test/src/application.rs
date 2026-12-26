//! Programmi con una finestra: due corretti, uno che si interrompe e uno che non legge gli eventi.
//!
//! Ognuno scrive una riga quando la finestra è sullo schermo, poi obbedisce a quelle che riceve.
//! Dimensioni, titoli e colori sono anche in `graphics/nova-compositor/examples/schermate.rs`, che disegna
//! le immagini attese: vanno cambiati insieme.

use std::io::BufRead;
use std::os::nova::take_service;
use std::process;
use std::time::Duration;

use nova_display_client::{Area, Display, EVENTS_LENGTH, Error, EventKind, Size, Window, WindowId};
use nova_rt::ipc::{Channel, Handle};

pub(crate) const NOTES: &str = "appunti";
pub(crate) const COLORS: &str = "colori";
pub(crate) const BROKEN: &str = "interrotto";
pub(crate) const SILENT: &str = "muto";
/// Chiede di mostrare la zona modificata.
pub(crate) const UPDATE: &str = "aggiorna";
/// Chiede di mostrare [`FRAMES`] immagini, una dopo l'altra.
pub(crate) const ANIMATE: &str = "anima";

const FRAMES: u32 = 20;
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(20));

pub(crate) fn size(width: u32, height: u32) -> Size {
    Size::new(width, height).unwrap()
}

fn pixel(role: &str, x: u32, y: u32) -> [u8; 4] {
    match role {
        NOTES => [250 - (y / 4) as u8, 250, 245, 255],
        // Trasparente a destra: si deve vedere il colore del tema, non ciò che sta sotto.
        COLORS => {
            let alpha = 255 - (x / 2) as u8;
            let blue = (y % 100) * u32::from(alpha) / 255;
            [alpha, alpha / 2, blue as u8, alpha]
        }
        _ => [255, 0, 0, 255],
    }
}

struct Application {
    display: Display,
    window: Window,
    role: String,
}

impl Application {
    fn draw(&mut self, area: Area, color: Option<[u8; 4]>) {
        while self.window.drawable().is_none() {
            self.wait(|_| true);
        }
        let image = self.window.drawable().unwrap();
        // L'altra immagine può non contenere l'ultima modifica, quindi si ridisegna tutto.
        let (size, _) = self.window.size().unwrap();
        let inside = |x: u32, y: u32| {
            (area.x..area.x + area.size.width()).contains(&x)
                && (area.y..area.y + area.size.height()).contains(&y)
        };
        for y in 0..size.height() {
            let row: Vec<u8> = (0..size.width())
                .flat_map(|x| {
                    let color = color.filter(|_| inside(x, y));
                    color.unwrap_or_else(|| pixel(&self.role, x, y))
                })
                .collect();
            self.window.write(image, 0, y, &row);
        }
        self.window.present(&self.display, image, &[area]).unwrap();
    }

    /// Elabora gli eventi finché uno non soddisfa la condizione.
    fn wait(&mut self, is_expected: impl Fn(EventKind) -> bool) {
        let mut buffer = [0; EVENTS_LENGTH];
        loop {
            let events: Vec<_> = self
                .display
                .receive(&mut buffer, TIMEOUT)
                .unwrap()
                .collect();
            let mut is_found = false;
            for event in events {
                self.window.handle(&self.display, event.kind).unwrap();
                is_found |= is_expected(event.kind);
            }
            if is_found {
                return;
            }
        }
    }

    fn show(&mut self, area: Area, color: Option<[u8; 4]>) {
        self.draw(area, color);
        self.wait(|event| matches!(event, EventKind::Shown(_)));
    }
}

pub(crate) fn run(role: &str) {
    let channel = take_service(nova_display_client::SERVICE).and_then(Handle::from_raw);
    let display = Display(Channel(channel.unwrap()));
    let (title, wanted) = match role {
        NOTES => ("Appunti", size(480, 320)),
        COLORS => ("Colori e trasparenze", size(360, 240)),
        _ => ("Da chiudere", size(300, 200)),
    };
    let window = Window::open(&display, WindowId(1), wanted, size(100, 100), title).unwrap();
    let mut application = Application {
        display,
        window,
        role: role.into(),
    };
    application.wait(|event| matches!(event, EventKind::Configured(_)));
    let (content, _) = application.window.size().unwrap();
    assert_eq!(content, wanted, "schermo di prova con un ingrandimento");
    let whole = Area::whole(content);
    application.show(whole, None);
    println!("{role}");
    if role == BROKEN {
        process::abort();
    }
    for command in std::io::stdin().lock().lines() {
        match command.unwrap().as_str() {
            UPDATE => {
                let area = Area {
                    x: 40,
                    y: 60,
                    size: size(120, 80),
                };
                application.show(area, Some([20, 120, 220, 255]));
            }
            ANIMATE => {
                for frame in 0..FRAMES {
                    let color = [frame as u8, 0, 0, 255];
                    application.show(whole, Some(color));
                }
                application.show(whole, None);
            }
            other => panic!("comando sconosciuto: {other}"),
        }
        println!("{role}");
    }
    // Chi l'ha avviato ha chiuso il canale dei comandi.
    if role != SILENT {
        let Application {
            display, window, ..
        } = application;
        window.close(&display).unwrap();
        // Il servizio non chiude il canale di chi rispetta il protocollo.
        let mut buffer = [0; EVENTS_LENGTH];
        let last = display.receive(&mut buffer, Some(Duration::from_millis(200)));
        assert_ne!(last.map(drop), Err(Error::Closed));
    }
}
