//! Prova di appunti, cattura dello schermo e ripresa dopo i guasti. Lo stesso programma fa da accesso, da
//! scrivania e da applicazione installata. Le azioni dell'utente e i guasti sono in `tools/nova-dev`,
//! `sharing.rs`; le immagini attese in `graphics/nova-compositor/examples/riservatezza.rs`. Vanno cambiati
//! insieme.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["accesso"] => program::log_in(),
        ["/programmi/scrivania"] => program::run_desktop(),
        [_] => program::run_reader(),
        _ => panic!("ruolo sconosciuto: {arguments:?}"),
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

#[cfg(target_os = "nova")]
mod program {
    use std::os::nova::take_service;
    use std::time::{Duration, Instant};

    use nova_app_client::{Applications, Request};
    use nova_display_client::{
        Area, Capture, Clipboard, Denial, Display, Door, EVENTS_LENGTH, Error, EventKind,
        Operation, SERVICE, Size, Window, WindowId,
    };
    use nova_identity_client::{Identity, Reply as Login, Request as Ask};
    use nova_permissions::Resource;
    use nova_rt::ipc::{Channel, Handle, Message};
    use nova_supervision::system::{OPEN_SESSION, PROTOCOL};

    const TIMEOUT: Option<Duration> = Some(Duration::from_secs(50));
    const READER: &str = "lettore";
    const FROM_DESKTOP: &str = "dalla scrivania: perché";
    const FROM_READER: &str = "dal lettore";

    fn service(name: &str) -> Channel {
        let handle = take_service(name).and_then(Handle::from_raw);
        Channel(handle.unwrap_or_else(|| panic!("servizio {name} assente")))
    }

    fn size(width: u32, height: u32) -> Size {
        Size::new(width, height).unwrap()
    }

    /// Crea il primo utente e apre la sua sessione, una volta sola.
    pub(crate) fn log_in() {
        let identity = Identity(service("identita"));
        let Ok((Login::Answer(false), _)) = identity.ask(&Ask::Status, TIMEOUT) else {
            println!("Nessun altro accesso");
            return;
        };
        let request = Ask::SetUp {
            name: "mario",
            password: "cavallo batteria graffetta",
        };
        let Ok((Login::Ticket(ticket), _)) = identity.ask(&request, TIMEOUT) else {
            panic!("utente non creato");
        };
        let mut message = Message {
            protocol: PROTOCOL,
            kind: OPEN_SESSION,
            data: &ticket.0,
            ..Message::default()
        };
        service(nova_supervision::system::SERVICE)
            .send(&mut message, TIMEOUT)
            .unwrap();
    }

    /// Finestra che si ridisegna da sola e ritorna dopo un guasto del servizio.
    struct Application {
        name: &'static str,
        door: Door,
        display: Display,
        window: Window,
        pixel: fn(u32, u32) -> [u8; 4],
        needs_drawing: bool,
    }

    impl Application {
        fn open(name: &'static str, wanted: Size, pixel: fn(u32, u32) -> [u8; 4]) -> Self {
            let door = Door(service(SERVICE));
            let display = Display(door.open().unwrap());
            let window = Window::open(&display, WindowId(1), wanted, size(100, 100), name);
            let mut application = Self {
                name,
                door,
                window: window.unwrap(),
                display,
                pixel,
                needs_drawing: false,
            };
            application.wait(|event| matches!(event, EventKind::Shown(_)).then_some(()));
            application
        }

        /// Elabora gli eventi finché uno non dà un risultato.
        fn wait<T>(&mut self, mut find: impl FnMut(EventKind) -> Option<T>) -> T {
            let mut buffer = [0; EVENTS_LENGTH];
            loop {
                let events: Vec<_> = match self.display.receive(&mut buffer, TIMEOUT) {
                    Ok(events) => events.collect(),
                    Err(Error::Closed) => {
                        self.recover();
                        continue;
                    }
                    Err(error) => panic!("{}: {error:?}", self.name),
                };
                let mut found = None;
                for event in events {
                    self.handle(event.kind);
                    found = found.or_else(|| find(event.kind));
                }
                if self.needs_drawing && self.window.drawable().is_some() {
                    self.needs_drawing = false;
                    self.draw();
                }
                if let Some(found) = found {
                    return found;
                }
            }
        }

        fn handle(&mut self, event: EventKind) {
            match self.window.handle(&self.display, event) {
                // Se il servizio si è interrotto lo dirà la prossima attesa.
                Ok(()) | Err(Error::Closed) => {}
                Err(error) => panic!("{}: {error:?}", self.name),
            }
            self.needs_drawing |= matches!(event, EventKind::Configured(_));
        }

        /// Il servizio grafico si è interrotto: la finestra torna con il suo titolo e le sue dimensioni.
        fn recover(&mut self) {
            self.display = Display(self.door.open().unwrap());
            self.window.reopen(&self.display).unwrap();
            println!("{}: finestra ritrovata", self.name);
        }

        fn draw(&mut self) {
            let (Some(image), Some((size, _))) = (self.window.drawable(), self.window.size())
            else {
                return;
            };
            for y in 0..size.height() {
                let row: Vec<u8> = (0..size.width()).flat_map(|x| (self.pixel)(x, y)).collect();
                self.window.write(image, 0, y, &row);
            }
            let whole = Area::whole(size);
            let _ = self.window.present(&self.display, image, &[whole]);
        }

        /// Copia un testo. Da qui in poi lo può leggere solo chi ha il permesso.
        fn copy(&self, text: &str) {
            assert!(Clipboard::copy(&self.display, text).unwrap());
        }

        fn paste(&mut self) -> Result<String, Denial> {
            let clipboard = Clipboard::request(&self.display).unwrap();
            let length = self.wait(|event| match event {
                EventKind::Pasted(length) => Some(Ok(length)),
                EventKind::Denied(Operation::Paste, denial) => Some(Err(denial)),
                _ => None,
            })?;
            let mut text = vec![0; length as usize];
            clipboard.read(&mut text);
            Ok(String::from_utf8(text).unwrap())
        }

        /// Legge lo schermo. Restituisce le dimensioni e una somma dei pixel, che `tools/nova-dev` ripete
        /// sull'immagine attesa.
        fn capture(&mut self) -> Result<(Size, u32), Denial> {
            let capture = Capture::request(&self.display, 0, size(1280, 800)).unwrap();
            let size = self.wait(|event| match event {
                EventKind::Captured(size) => Some(Ok(size)),
                EventKind::Denied(Operation::Capture, denial) => Some(Err(denial)),
                _ => None,
            })?;
            let mut row = vec![0; size.width() as usize * 4];
            let mut sum = 0_u32;
            for y in 0..size.height() as usize {
                capture.read(y * row.len(), &mut row);
                for pixel in row.as_chunks().0 {
                    let value = u32::from_le_bytes(*pixel);
                    sum = sum.rotate_left(5).wrapping_add(value);
                }
            }
            Ok((size, sum))
        }
    }

    pub(crate) fn run_desktop() {
        let notes = |_, y| [250 - (y / 4) as u8, 250, 245, 255];
        let mut desktop = Application::open("Scrivania", size(480, 320), notes);
        desktop.copy(FROM_DESKTOP);
        // Il proprio testo non richiede permessi.
        assert_eq!(desktop.paste().as_deref(), Ok(FROM_DESKTOP));
        assert_eq!(desktop.capture(), Err(Denial::Permission));
        println!("Scrivania pronta");

        let mut applications = Applications::new(service(nova_app_client::SERVICE));
        applications.launch(READER, TIMEOUT).unwrap();
        desktop.wait_end(&mut applications);
        for resource in [Resource::Screen, Resource::Clipboard] {
            let request = Request::Choose {
                name: READER,
                resource,
                is_allowed: true,
                // Il permesso di leggere lo schermo vale al massimo per una sessione.
                is_permanent: false,
            };
            applications.perform(&request, TIMEOUT).unwrap();
        }
        println!("Permessi concessi");
        applications.launch(READER, TIMEOUT).unwrap();
        desktop.wait_end(&mut applications);
        println!("Lettore finito");
    }

    impl Application {
        /// Attende che finisca un'applicazione. Intanto la finestra continua a funzionare.
        fn wait_end(&mut self, applications: &mut Applications) {
            let started = Instant::now();
            let mut buffer = [0; EVENTS_LENGTH];
            while applications.ended().unwrap().is_none() {
                assert!(Some(started.elapsed()) < TIMEOUT, "applicazione senza fine");
                let handles = [applications.handle(), &self.display.0.0];
                nova_rt::ipc::wait(&handles, TIMEOUT).unwrap();
                match self.display.receive(&mut buffer, Some(Duration::ZERO)) {
                    Ok(events) => {
                        let events: Vec<_> = events.collect();
                        for event in events {
                            self.handle(event.kind);
                        }
                        if self.needs_drawing && self.window.drawable().is_some() {
                            self.needs_drawing = false;
                            self.draw();
                        }
                    }
                    Err(Error::TimedOut) => {}
                    Err(_) => self.recover(),
                }
            }
        }
    }

    pub(crate) fn run_reader() {
        let colors = |x: u32, y: u32| {
            let alpha = 255 - (x / 2) as u8;
            let blue = (y % 100) * u32::from(alpha) / 255;
            [alpha, alpha / 2, blue as u8, alpha]
        };
        let mut reader = Application::open("Lettore", size(360, 240), colors);
        let (text, image) = (reader.paste(), reader.capture());
        let Ok(text) = text else {
            assert_eq!(text, Err(Denial::Permission));
            assert_eq!(image, Err(Denial::Permission));
            println!("Appunti e cattura negati");
            return;
        };
        assert_eq!(text, FROM_DESKTOP);
        println!("Appunti letti");
        let (size, sum) = image.unwrap();
        println!(
            "Schermo letto: {}x{}, {sum:08x}",
            size.width(),
            size.height()
        );
        reader.copy(FROM_READER);

        while let Some(character) = reader.wait(|event| match event {
            EventKind::Text(character) => Some(Some(character)),
            EventKind::CloseRequested => Some(None),
            _ => None,
        }) {
            println!("Lettore: scritto {character}");
            if character == 'c' {
                // Dopo un guasto i permessi sono gli stessi, e gli appunti sono vuoti.
                assert_eq!(reader.paste().as_deref(), Ok(""));
                assert_eq!(reader.capture().unwrap().0, size);
                println!("Schermo letto di nuovo");
            }
        }
    }
}
