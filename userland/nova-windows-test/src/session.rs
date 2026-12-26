//! Avvia i programmi e, dopo ogni passo, attende che `tools/nova-dev`, `windows.rs`, abbia guardato lo
//! schermo.

use std::io::{BufRead, BufReader, Write};
use std::os::nova::{CommandExt, take_service};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use nova_display_client::{
    Access, Area, Control, Display, Door, EVENTS_LENGTH, Error, EventKind, Program, SERVICE,
    Window, WindowId,
};
use nova_display_protocol::control;
use nova_rt::Rights;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::SharedMemory;

use crate::application::{ANIMATE, BROKEN, COLORS, NOTES, SILENT, UPDATE, size};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(20));
/// Tempo concesso a chi guarda lo schermo, che non può rispondere.
const PAUSE: Duration = Duration::from_millis(1500);

struct Running {
    child: Child,
    commands: Option<ChildStdin>,
    answers: BufReader<ChildStdout>,
}

impl Running {
    /// Avvia un programma con un canale tutto suo e attende la sua finestra.
    fn start(control: &Control, role: &str) -> Self {
        let channel = control.share(windows()).unwrap();
        let mut child = Command::new("/programmi/sessione")
            .arg(role)
            .service(SERVICE, channel.0.raw())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // Ora appartiene al comando.
        std::mem::forget(channel);
        let commands = child.stdin.take();
        let answers = BufReader::new(child.stdout.take().unwrap());
        let mut running = Self {
            child,
            commands,
            answers,
        };
        running.expect(role);
        running
    }

    fn expect(&mut self, role: &str) {
        let mut line = String::new();
        self.answers.read_line(&mut line).unwrap();
        assert_eq!(line.trim_end(), role);
    }

    fn ask(&mut self, command: &str, role: &str) {
        writeln!(self.commands.as_mut().unwrap(), "{command}").unwrap();
        self.expect(role);
    }

    /// Chiude il canale dei comandi: il programma termina da solo.
    fn finish(mut self) {
        drop(self.commands.take());
        assert!(self.child.wait().unwrap().success());
    }
}

pub(crate) fn run() {
    let channel = take_service(SERVICE).and_then(Handle::from_raw);
    let door = Door(Channel(channel.expect("servizio grafico assente")));
    let control = Control(door.open().unwrap());

    let mut notes = Running::start(&control, NOTES);
    let colors = Running::start(&control, COLORS);
    look("Due finestre mostrate");

    let mut broken = Running::start(&control, BROKEN);
    assert!(!broken.child.wait().unwrap().success());
    look("Programma interrotto");

    refuse_wrong_requests(&control);
    look("Richieste errate rifiutate");

    // Uno non legge mai i propri eventi, l'altro invia senza sosta.
    let mut silent = Running::start(&control, SILENT);
    let flood = Flood::start(&control);
    let started = Instant::now();
    notes.ask(ANIMATE, NOTES);
    println!("Immagini mostrate in {} ms", started.elapsed().as_millis());
    flood.stop();
    silent.child.kill().unwrap();
    silent.child.wait().unwrap();
    look("Programmi invadenti chiusi");

    notes.ask(UPDATE, NOTES);
    look("Zona aggiornata");

    notes.finish();
    colors.finish();
    look("Finestre chiuse");
    println!("Finestre provate");
}

/// Programma senza permessi.
fn windows() -> Access {
    Access::Windows(Program::new("Prova"))
}

fn look(message: &str) {
    println!("{message}");
    thread::sleep(PAUSE);
}

/// Il servizio chiude il canale, e con esso ogni finestra.
#[track_caller]
fn expect_closed(display: &Display) {
    let mut buffer = [0; EVENTS_LENGTH];
    loop {
        match display.receive(&mut buffer, TIMEOUT).map(drop) {
            Ok(()) => {}
            Err(error) => {
                assert_eq!(error, Error::Closed);
                return;
            }
        }
    }
}

fn send(display: &Display, protocol: u32, kind: u32, data: &[u8], handle: Option<Handle>) {
    let mut message = Message {
        protocol,
        kind,
        data,
        handles: [handle, None, None, None],
    };
    display.0.send(&mut message, TIMEOUT).unwrap();
}

fn refuse_wrong_requests(services: &Control) {
    let open = || Display(services.share(windows()).unwrap());
    let protocol = nova_display_protocol::PROTOCOL;

    // Un programma non può creare canali per altri.
    let display = open();
    let mut data = [0; control::MAX_LENGTH];
    let (request, length) = Access::Control.encode(&mut data);
    send(&display, control::PROTOCOL, request, &data[..length], None);
    expect_closed(&display);

    let display = open();
    send(&display, protocol, 99, &[1, 2, 3, 4], None);
    expect_closed(&display);

    // Dati troncati, e troppo lunghi per qualunque richiesta.
    for length in [3, 1000] {
        let display = open();
        send(&display, protocol, 1, &vec![0; length], None);
        expect_closed(&display);
    }

    // Una memoria dove non serve.
    let memory = || SharedMemory::new(4096).unwrap().0;
    let display = open();
    send(&display, protocol, 8, &[], Some(memory()));
    expect_closed(&display);

    // Una memoria più piccola della finestra, un oggetto che non è una memoria, una che non si legge.
    let unreadable = memory().duplicate(Rights::WRITE | Rights::TRANSFER);
    let other = Channel::pair().unwrap().map(|channel| channel.0);
    let [other, _far] = other;
    for handle in [Some(memory()), Some(other), unreadable.ok()] {
        let display = open();
        let mut window = window(&display);
        let mut buffer = [0; EVENTS_LENGTH];
        // Prima delle dimensioni arriva l'aspetto.
        let configuration = loop {
            let mut events = display.receive(&mut buffer, TIMEOUT).unwrap();
            let configured = events.find_map(|event| match event.kind {
                EventKind::Configured(configuration) => Some(configuration),
                _ => None,
            });
            if let Some(configuration) = configured {
                break configuration;
            }
        };
        let mut data = window.id().0.to_le_bytes().to_vec();
        data.extend(configuration.number.to_le_bytes());
        send(&display, protocol, 5, &data, handle);
        expect_closed(&display);
        // La finestra non esiste più, e il programma se ne accorge.
        let configured = EventKind::Configured(configuration);
        assert_eq!(window.handle(&display, configured), Err(Error::Closed));
    }

    // La stessa immagine presentata due volte.
    let display = open();
    let mut window = window(&display);
    configure(&display, &mut window);
    let image = window.drawable().unwrap();
    window.present(&display, image, &[]).unwrap();
    let mut data = window.id().0.to_le_bytes().to_vec();
    data.push(image as u8);
    send(&display, protocol, 6, &data, None);
    expect_closed(&display);
}

fn window(display: &Display) -> Window {
    let wanted = size(300, 200);
    Window::open(display, WindowId(7), wanted, size(50, 50), "Errata").unwrap()
}

fn configure(display: &Display, window: &mut Window) {
    let mut buffer = [0; EVENTS_LENGTH];
    while window.size().is_none() {
        let events: Vec<_> = display.receive(&mut buffer, TIMEOUT).unwrap().collect();
        for event in events {
            window.handle(display, event.kind).unwrap();
        }
    }
}

/// Programma che cambia titolo e immagine senza sosta.
struct Flood {
    stop: std::sync::mpsc::Sender<()>,
    thread: thread::JoinHandle<u32>,
}

impl Flood {
    fn start(control: &Control) -> Self {
        let display = Display(control.share(windows()).unwrap());
        let (stop, stopped) = std::sync::mpsc::channel();
        let thread = thread::spawn(move || {
            let mut window = window(&display);
            configure(&display, &mut window);
            let whole = Area::whole(window.size().unwrap().0);
            let mut count = 0;
            let mut buffer = [0; EVENTS_LENGTH];
            while stopped.try_recv().is_err() {
                count += 1;
                let title = nova_display_client::Title::new(&format!("Titolo numero {count}"));
                let request = nova_display_protocol::Request::SetTitle(window.id(), title);
                display.send(&request, None).unwrap();
                if let Some(image) = window.drawable() {
                    window.present(&display, image, &[whole]).unwrap();
                }
                if let Ok(events) = display.receive(&mut buffer, Some(Duration::ZERO)) {
                    let events: Vec<_> = events.collect();
                    for event in events {
                        window.handle(&display, event.kind).unwrap();
                    }
                }
            }
            count
        });
        Self { stop, thread }
    }

    fn stop(self) {
        self.stop.send(()).unwrap();
        println!("Richieste senza sosta: {}", self.thread.join().unwrap());
    }
}
