//! Motore di NOVA Browser: Servo, senza finestra.
//!
//! È un programma per Linux, che NOVA OS esegue con il proprio traduttore in un processo senza rete, documenti né
//! servizi. Riceve i comandi del browser dall'ingresso e risponde sull'uscita, come descritto in
//! `browser/nova-engine-protocol`. Le immagini vanno nella memoria condivisa. Le connessioni le apre, le cifra e le controlla
//! il browser: qui arriva solo ciò che vi passa.
//!
//! Servo e le sue librerie C e C++ possono contenere errori: qui dentro non c'è nulla di cui il browser si fidi.

mod drawing;
mod fonts;
mod input;
mod network;
mod output;
mod page;
mod questions;
mod resources;

use std::env;
use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::path::Path;
use std::process;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvError, RecvTimeoutError, Sender, channel};
use std::thread;

use nova_engine_protocol::{Button, Command, Event, Fault, MEMORY, receive};
use servo::{EventLoopWaker, Preferences, Servo, ServoBuilder, WebView, WebViewBuilder};
use url::Url;

use drawing::Canvas;
use network::Network;
use output::Output;
use page::{PAUSE, Page};

/// Byte dello stack del thread che legge i comandi.
const STACK: usize = 128 << 10;

/// Che cosa risveglia il thread principale.
enum Signal {
    Command(Command),
    /// Servo ha qualcosa da fare.
    Work,
}

#[derive(Clone)]
struct Waker(Sender<Signal>);

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        // Senza il thread principale il programma sta finendo.
        let _ = self.0.send(Signal::Work);
    }
}

/// L'uscita, riservata ai messaggi: ciò che le librerie scrivono finisce tra gli errori.
fn take_output() -> io::Result<File> {
    // SAFETY: cambia solo i descrittori di questo programma, prima che qualcun altro li usi. `own` è nuovo, e da qui
    // appartiene al file.
    unsafe {
        let own = libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 3);
        if own < 0 || libc::dup2(2, 1) < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_fd(own))
    }
}

/// Finisce subito. Chiudere Servo richiede tempo, e non c'è nulla da conservare.
fn leave(code: i32) -> ! {
    // SAFETY: non torna, e nessun distruttore deve essere eseguito.
    unsafe { libc::_exit(code) }
}

fn read_commands(sender: &Sender<Signal>, network: &Network) {
    let mut input = io::stdin().lock();
    loop {
        match receive(&mut input) {
            // Non passa dal thread principale, che può essere occupato con la pagina.
            Ok(Command::Link(connection, reply)) => network.receive(connection, reply),
            Ok(command) => {
                let _ = sender.send(Signal::Command(command));
            }
            // Il browser ha finito.
            Err(Fault::Closed) => leave(0),
            Err(fault) => {
                eprintln!("comando non leggibile: {fault:?}");
                leave(1);
            }
        }
    }
}

fn preferences() -> Preferences {
    let mut preferences = Preferences::default();
    // Meno thread: ogni pagina ne avvia altri, e il numero di quelli di un processo è limitato.
    preferences.layout_threads = 2;
    preferences.thread_pool_workers_max = 2;
    preferences.thread_pool_async_runtime_workers_max = 2;
    preferences.thread_pool_webrender_workers_max = 2;
    // Le pagine da cui si è passati tengono memoria e thread: le più lontane si ricaricano tornando indietro.
    preferences.session_history_max_length = 2;
    // JavaScript senza codice generato durante l'esecuzione, che un attacco può sfruttare.
    preferences.js_disable_jit = true;
    // La lingua dei testi del motore, che i siti ricevono con ogni richiesta.
    preferences.intl_locale_override = "it-IT".into();
    preferences
}

fn main() {
    // Un errore in un thread di Servo non deve lasciare un motore che non risponde più.
    if let Err(error) = run() {
        eprintln!("motore non avviato: {error}");
        process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Su Linux, per le prove, la memoria delle immagini è un file qualsiasi.
    let memory = env::args_os().nth(1).unwrap_or_else(|| MEMORY.into());
    let output = Output::new(take_output()?);
    let network = Network::new(output.clone());
    let (sender, signals) = channel();
    let commands = sender.clone();
    thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || read_commands(&commands, &network))?;
    // La prima dimensione arriva prima di tutto il resto.
    let Ok(Signal::Command(Command::Resize(size))) = signals.recv() else {
        return Err("manca la dimensione della pagina".into());
    };
    // Su Linux, per le prove, l'elenco manca.
    let _ = fonts::prepare();
    let mut canvas = Canvas::new(Path::new(&memory), size)?;
    let servo = ServoBuilder::default()
        .preferences(preferences())
        .event_loop_waker(Box::new(Waker(sender)))
        .build();
    let page = Rc::new(Page::new(output));
    servo.set_delegate(page.clone());
    page.send(&Event::Ready);
    // Senza un indirizzo Servo aprirebbe una pagina vuota, che resterebbe nella cronologia.
    let address = wait_address(&signals, &servo, &page, &mut canvas)?;
    let view = WebViewBuilder::new(&servo, canvas.context())
        .delegate(page.clone())
        .clipboard_delegate(page.clone())
        .hidpi_scale_factor(canvas.scale())
        .url(address)
        .build();
    view.show();
    work(&signals, &servo, &view, &page, canvas);
    Ok(())
}

/// Attende la prima pagina da aprire.
fn wait_address(
    signals: &Receiver<Signal>,
    servo: &Servo,
    page: &Page,
    canvas: &mut Canvas,
) -> Result<Url, RecvError> {
    loop {
        match signals.recv()? {
            Signal::Command(Command::Open(address)) => {
                if let Some(address) = page.parse(&address) {
                    return Ok(address);
                }
            }
            Signal::Command(Command::Resize(size)) => canvas.resize(None, size),
            Signal::Command(Command::Scale(percent)) => canvas.rescale(None, percent),
            Signal::Command(Command::Ping(number)) => page.send(&Event::Alive(number)),
            // Senza una pagina non c'è altro da fare.
            Signal::Command(_) => {}
            Signal::Work => servo.spin_event_loop(),
        }
    }
}

fn work(
    signals: &Receiver<Signal>,
    servo: &Servo,
    view: &WebView,
    page: &Page,
    mut canvas: Canvas,
) {
    let wait = || {
        if page.is_waiting() {
            signals.recv_timeout(PAUSE)
        } else {
            signals.recv().map_err(|_| RecvTimeoutError::Disconnected)
        }
    };
    let mut is_pressed = false;
    loop {
        let first = match wait() {
            Ok(first) => first,
            Err(RecvTimeoutError::Timeout) => {
                page.insist(view);
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // Più risvegli insieme valgono come uno.
        for signal in std::iter::once(first).chain(signals.try_iter()) {
            if let Signal::Command(command) = signal {
                match command {
                    Command::Press(Button::Primary, point) => {
                        is_pressed = true;
                        page.press(point);
                    }
                    Command::Release(Button::Primary, _) => is_pressed = false,
                    _ => {}
                }
                perform(command, view, page, &mut canvas);
            }
        }
        servo.spin_event_loop();
        if let Some(point) = page.take_repeat() {
            input::forward(&Command::Press(Button::Primary, point), view);
            if !is_pressed {
                input::forward(&Command::Release(Button::Primary, point), view);
            }
        }
        if let Some(size) = canvas.draw(view, page) {
            page.send(&Event::Image(size));
        }
    }
}

fn perform(command: Command, view: &WebView, page: &Page, canvas: &mut Canvas) {
    match command {
        Command::Open(address) => {
            if let Some(address) = page.parse(&address) {
                page.open(view, address);
            }
        }
        Command::Back if view.can_go_back() => drop(view.go_back(1)),
        Command::Forward if view.can_go_forward() => drop(view.go_forward(1)),
        Command::Back | Command::Forward => {}
        Command::Reload => view.reload(),
        Command::Resize(size) => canvas.resize(Some(view), size),
        Command::Scale(percent) => canvas.rescale(Some(view), percent),
        Command::Paste(text) => input::paste(text, view, page),
        Command::Answer(number, answer) => page.answer(number, answer),
        Command::Taken => canvas.release(),
        Command::Ping(number) => page.send(&Event::Alive(number)),
        Command::Respond {
            request,
            status,
            headers,
        } => page.resources().respond(request, status, headers),
        Command::Part(request, data) => page.resources().part(request, data),
        Command::Complete(request) => page.resources().complete(request),
        Command::Refuse(request) => page.resources().refuse(request),
        // Vedere `read_commands`.
        Command::Link(..) => {}
        Command::Move(_)
        | Command::Leave
        | Command::Copy
        | Command::Cut
        | Command::Press(..)
        | Command::Release(..)
        | Command::Scroll(..)
        | Command::KeyDown(..)
        | Command::KeyUp(..) => input::forward(&command, view),
    }
}
