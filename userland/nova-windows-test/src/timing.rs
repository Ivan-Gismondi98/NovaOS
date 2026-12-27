//! Programma avviato come sessione, che apre una finestra e misura quanto impiega il servizio grafico a mostrare le
//! immagini. Lo comanda `tools/nova-dev`, `timing.rs`, con la tastiera: A azzera la misura, B la scrive, C la
//! ripete mentre la finestra cambia per intero. Vanno cambiati insieme.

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
    use std::time::{Duration, Instant};

    use nova_display_client::{
        Access, Area, Control, Display, Door, EVENTS_LENGTH, EventKind, Program, SERVICE, Size,
        Window, WindowId,
    };
    use nova_rt::ipc::{Channel, Handle};

    const TIMEOUT: Option<Duration> = Some(Duration::from_secs(50));
    const TITLE: &str = "Tempi";
    const WIDTH: u32 = 960;
    /// Immagini complete di ogni misura.
    const IMAGES: u8 = 30;

    pub(crate) fn run() {
        let service = take_service(SERVICE).and_then(Handle::from_raw);
        let door = Door(Channel(service.expect("servizio grafico assente")));
        let control = Control(door.open().unwrap());
        let access = Access::Windows(Program::new(TITLE));
        let display = Display(control.share(access).unwrap());
        let size = |width, height| Size::new(width, height).unwrap();
        let mut window = Window::open(
            &display,
            WindowId(1),
            size(WIDTH, 600),
            size(200, 100),
            TITLE,
        )
        .unwrap();

        let mut started = Instant::now();
        let mut is_new = true;
        let mut is_grown = false;
        // Immagini ancora da disegnare; `is_repeating` finché l'ultima non è sullo schermo.
        let mut missing = 1;
        let mut is_repeating = false;
        let mut buffer = [0; EVENTS_LENGTH];
        loop {
            let events: Vec<_> = display.receive(&mut buffer, TIMEOUT).unwrap().collect();
            for event in events {
                window.handle(&display, event.kind).unwrap();
                match event.kind {
                    EventKind::Configured(configuration) => {
                        missing = missing.max(1);
                        is_grown = configuration.size.width() > WIDTH;
                    }
                    EventKind::Shown(_) if is_new => {
                        is_new = false;
                        println!("Finestra da misurare pronta");
                    }
                    EventKind::Shown(_) if is_repeating && missing == 0 => {
                        is_repeating = false;
                        let (size, _) = window.size().unwrap();
                        let action = format!(
                            "Finestra ridisegnata: {}x{} pixel",
                            size.width(),
                            size.height()
                        );
                        report(&control, &action, started);
                    }
                    EventKind::Shown(_) if is_grown && missing == 0 => {
                        is_grown = false;
                        println!("Finestra ingrandita");
                    }
                    EventKind::Text('a') => {
                        control.measure().unwrap();
                        started = Instant::now();
                        println!("Misura avviata");
                    }
                    EventKind::Text('b') => {
                        report(&control, "Finestra spostata: 960x600 pixel", started)
                    }
                    EventKind::Text('c') => {
                        control.measure().unwrap();
                        started = Instant::now();
                        missing = IMAGES;
                        is_repeating = true;
                    }
                    EventKind::CloseRequested => {
                        window.close(&display).unwrap();
                        println!("Tempi misurati");
                        return;
                    }
                    _ => {}
                }
            }
            if missing > 0 && window.drawable().is_some() {
                missing -= 1;
                draw(&display, &mut window, missing);
            }
        }
    }

    /// Scrive i tempi del servizio grafico, e la parte del tempo trascorso in cui ha lavorato.
    fn report(control: &Control, action: &str, started: Instant) {
        let elapsed = started.elapsed();
        let timing = control.measure().unwrap();
        println!(
            "{action}, {} immagini in {} ms, media {} us, massimo {} us alla numero {}, di cui {} di preparazione e {} di consegna per {} pixel, lavoro {}%",
            timing.images,
            elapsed.as_millis(),
            timing.average().as_micros(),
            timing.longest.as_micros(),
            timing.longest_number,
            timing.longest_preparation.as_micros(),
            timing.longest_delivery.as_micros(),
            timing.longest_pixels,
            100 * timing.total.as_micros() / elapsed.as_micros().max(1)
        );
    }

    /// Ogni immagine è diversa dalla precedente in tutti i punti.
    fn draw(display: &Display, window: &mut Window, number: u8) {
        let (Some(image), Some((size, _))) = (window.drawable(), window.size()) else {
            return;
        };
        let row = [number, 2 * number, 255 - number, 255].repeat(size.width() as usize);
        for y in 0..size.height() {
            window.write(image, 0, y, &row);
        }
        window
            .present(display, image, &[Area::whole(size)])
            .unwrap();
    }
}
