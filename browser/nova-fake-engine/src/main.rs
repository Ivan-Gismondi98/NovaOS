//! Prende il posto del motore di NOVA Browser nelle prove. L'indirizzo da aprire dice che cosa fare: un motore vero,
//! preso da chi attacca, potrebbe fare lo stesso. I compiti sono in `browser/nova-engine-test`, `isolation.rs`.

#![forbid(unsafe_code)]

use std::env;
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write, stdin, stdout};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::os::unix::fs::FileExt;
use std::process::{Command as Process, abort};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use nova_engine_protocol::{Command, Event, Fault, MEMORY, Reply, Request, Size, receive, send};

const LARGE: usize = 1 << 30;

fn main() -> Result<(), Box<dyn Error>> {
    // Su Linux il percorso lo sceglie chi lo avvia, come per il motore vero.
    let place = env::args().nth(1);
    let is_local = place.is_some();
    let memory = OpenOptions::new()
        .write(true)
        .open(place.as_deref().unwrap_or(MEMORY))?;
    let mut size = Size::default();
    say(&Event::Ready);
    loop {
        // Chi esegue un compito può leggere altri comandi.
        let command = receive(&mut stdin().lock());
        match command {
            Ok(Command::Resize(new)) => size = new,
            Ok(Command::Ping(number)) => say(&Event::Alive(number)),
            Ok(Command::Open(address)) => {
                // NOVA Browser apre solo indirizzi interi: conta l'ultima parte.
                let task = match address.rsplit_once('/') {
                    Some((_, task)) => {
                        if task != "silenzio" {
                            say(&Event::Address {
                                address: address.clone(),
                                has_back: false,
                                has_forward: false,
                            });
                        }
                        task
                    }
                    None => &address,
                };
                // Lì non c'è un limite da superare.
                if is_local && task == "memoria" {
                    abort();
                }
                perform(task, &memory, size, is_local)?;
            }
            Ok(_) => {}
            Err(Fault::Closed) => return Ok(()),
            Err(fault) => return Err(format!("{fault:?}").into()),
        }
    }
}

fn say(event: &Event) {
    // Se il browser ha chiuso, il programma finisce alla prossima lettura.
    let _ = send(event, &mut stdout().lock());
}

fn perform(task: &str, memory: &File, size: Size, is_local: bool) -> io::Result<()> {
    if let Some(host) = task.strip_prefix("visita-") {
        let outcome = if visit(host)? { "raggiunto" } else { "perso" };
        say(&Event::Title(format!("{host} {outcome}")));
        return Ok(());
    }
    let answer = match task {
        "isolamento" => escape().map_or_else(|| "isolato".into(), |way| format!("aperto: {way}")),
        "thread" => count_threads().to_string(),
        "memoria" => {
            // Superato il limite, il processo finisce qui.
            let mut data = vec![0_u8; LARGE];
            for byte in data.iter_mut().step_by(4096) {
                *byte = 1;
            }
            format!("occupati {} byte", data.len())
        }
        "immagine" => {
            let pixels = usize::from(size.width) * usize::from(size.height);
            let image: Vec<u8> = (0..pixels).flat_map(|at| [at as u8, 1, 2, 255]).collect();
            memory.write_all_at(&image, 0)?;
            // Oltre la fine, e in lettura, no.
            if !is_local {
                assert!(memory.write_all_at(&[0], 1 << 40).is_err());
                assert!(File::open(MEMORY).is_err());
            }
            say(&Event::Image(size));
            return Ok(());
        }
        "immagine-enorme" => {
            let side = nova_engine_protocol::MAX_SIDE;
            say(&Event::Image(Size {
                width: side,
                height: side,
            }));
            return Ok(());
        }
        "caso" => {
            // Sempre gli stessi, per ripetere la prova. Il primo messaggio dichiara troppi byte.
            let data: Vec<u8> = (0..1_u32 << 16)
                .map(|index| (index.wrapping_mul(0x9e37_79b9) >> 24) as u8 | 128)
                .collect();
            return stdout().write_all(&data);
        }
        "silenzio" => loop {
            thread::sleep(Duration::from_secs(60));
        },
        "interruzione" => abort(),
        "ricette" => "Dolci della nonna".into(),
        "notizie" => "Giornale di prova".into(),
        _ => "compito sconosciuto".into(),
    };
    say(&Event::Title(answer));
    Ok(())
}

/// Chiede la prima pagina di un sito cifrato, come farebbe il motore vero. `false` se non risponde.
fn visit(host: &str) -> io::Result<bool> {
    static LAST: AtomicU32 = AtomicU32::new(0);
    let link = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    let ask = |request| say(&Event::Link(link, request));
    ask(Request::Connect {
        host: host.into(),
        port: 443,
        is_encrypted: true,
        can_multiplex: false,
    });
    loop {
        match receive(&mut stdin().lock()) {
            Ok(Command::Ping(number)) => say(&Event::Alive(number)),
            Ok(Command::Link(number, reply)) if number == link => match reply {
                Reply::Connected { .. } => {
                    let text = format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n");
                    ask(Request::Data(text.into()));
                }
                Reply::Data(data) => {
                    ask(Request::Close);
                    return Ok(data.starts_with(b"HTTP/1.1 200"));
                }
                Reply::Sent(_) => {}
                _ => return Ok(false),
            },
            Ok(_) => {}
            Err(fault) => return Err(io::Error::other(format!("{fault:?}"))),
        }
    }
}

/// Primo modo trovato di uscire dal processo isolato.
fn escape() -> Option<String> {
    for path in [
        "/dati",
        "/documenti",
        "/segreto",
        "/servizi",
        "/programmi/sessione",
        "/programmi/applicazioni",
        "/dev/dsp",
        "/dev/tty",
    ] {
        if fs::metadata(path).is_ok() {
            return Some(path.into());
        }
    }
    for path in ["/prova", "/usr/bin/prova", MEMORY] {
        if fs::write(path, "").is_ok() && path != MEMORY {
            return Some(format!("scrittura in {path}"));
        }
    }
    let addresses = ["10.0.2.2:80", "127.0.0.1:80", "198.51.100.1:7"];
    if let Some(address) = addresses
        .iter()
        .find(|address| TcpStream::connect(address).is_ok())
    {
        return Some(format!("collegamento a {address}"));
    }
    if TcpListener::bind("0.0.0.0:8080").is_ok() {
        return Some("attesa di collegamenti".into());
    }
    let socket = UdpSocket::bind("0.0.0.0:0");
    if socket.is_ok_and(|socket| socket.send_to(&[0], "10.0.2.3:53").is_ok()) {
        return Some("pacchetti sulla rete".into());
    }
    // Un altro programma del proprio pacchetto avrebbe comunque gli stessi limiti.
    let other = Process::new("/programmi/sessione").status();
    other.is_ok().then(|| "avvio di un altro programma".into())
}

/// Thread che si riescono ad avviare, oltre al principale.
fn count_threads() -> usize {
    let stay = || {
        loop {
            thread::park();
        }
    };
    (0..200)
        .take_while(|_| {
            let started: io::Result<thread::JoinHandle<()>> = thread::Builder::new().spawn(stay);
            started.is_ok()
        })
        .count()
}
