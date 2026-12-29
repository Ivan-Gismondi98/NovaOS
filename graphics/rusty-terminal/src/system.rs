//! Il programma vero, su NOVA OS.

use std::collections::VecDeque;
use std::env;
use std::error::Error;
use std::mem::{self, ManuallyDrop};
use std::os::nova::{CommandExt, take_service};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nova_display_client::Door;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::process::{Outcome, Process};
use nova_terminal::Size;
use nova_terminal_host::Host;

use crate::terminal::{Ending, MINIMUM, Program, SIZE, Terminal};

/// La rete dell'applicazione, se le è concessa: vedere `userland/nova-launcher`.
const NETWORK: &str = "rete";
/// Con cui la shell di NOVA OS chiede di aprire le applicazioni: vedere `applications/nova-app-manager`. I programmi per
/// Linux non lo ricevono.
const APPLICATIONS: &str = "applicazioni";
/// Alla chiusura i programmi possono salvare ciò che stavano facendo.
const GOODBYE: Duration = Duration::from_secs(1);
/// Percorso che `userland/nova-launcher` dà alla shell di NOVA OS.
const SHELL: &str = "/applicazione/programma";
/// Ctrl+C.
const INTERRUPT: &[u8] = &[3];

struct Hosted {
    host: Host,
    /// È la shell di NOVA OS.
    is_native: bool,
    /// Testo incollato che il programma non ha ancora avuto modo di leggere.
    waiting: VecDeque<u8>,
    /// Ultime scritte di un programma finito.
    last: Vec<u8>,
}

impl Hosted {
    /// Avvia `command` con gli argomenti `arguments`, nelle cartelle di questo programma. Può usare `memory` byte: il resto
    /// di quelli ricevuti serve alla finestra.
    fn start(command: &str, arguments: &[String], memory: u64) -> Result<Self, Box<dyn Error>> {
        let failed = |error| format!("terminale: {error:?}");
        let mut host = Host::new(size(24, 80, (0, 0))).map_err(failed)?;
        let start = host.prepare().map_err(failed)?;
        let give = |handle: Handle| ManuallyDrop::new(handle).raw();
        // Il traduttore collega da sé il programma per Linux al terminale; la shell di NOVA OS è un programma ordinario.
        let is_native = command == SHELL;
        let mut command = Command::new(command);
        command
            .args(arguments)
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            // Il livello di compatibilità mette il terminale al posto dei flussi assenti.
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .share_memory(memory)
            .service(nova_terminal_client::SERVICE, give(start.terminal.0));
        if is_native {
            command.writes_to(give(start.output.0))?;
            for (name, handle) in nova_terminal_client::SIGNALS.iter().zip(start.signals) {
                command.service(name, give(handle));
            }
            if let Some(applications) = take_service(APPLICATIONS) {
                command.service(APPLICATIONS, applications);
            }
        } else {
            command.can_place().signals(start.signals.map(give));
        }
        if let Some(network) = take_service(NETWORK) {
            command.service(NETWORK, network);
        }
        let child = command.spawn()?;
        let process = Handle::from_raw(u64::from(child.id())).ok_or("programma non avviato")?;
        // Ora appartiene al terminale.
        mem::forget(child);
        host.started(start.token, Process(process));
        Ok(Self {
            host,
            is_native,
            waiting: VecDeque::new(),
            last: Vec::new(),
        })
    }

    fn feed(&mut self) {
        let count = self.waiting.len().min(self.host.room());
        if count > 0 {
            let bytes: Vec<_> = self.waiting.drain(..count).collect();
            self.host.type_bytes(&bytes);
        }
    }

    /// Avvisa i programmi, e dopo un po' ferma quelli rimasti: senza finestra nessuno li vedrebbe più.
    fn close(&mut self) {
        self.host.hang_up();
        let start = Instant::now();
        while matches!(self.host.outcome(), Ok(None)) {
            let Some(left) = GOODBYE.checked_sub(start.elapsed()) else {
                break;
            };
            let handles: Vec<_> = self.host.handles().collect();
            if wait(&handles, Some(left)).is_err() {
                break;
            }
            self.host.serve();
            self.host.take_shown();
        }
        self.host.stop();
    }
}

impl Program for Hosted {
    fn take_shown(&mut self) -> Vec<u8> {
        if !self.last.is_empty() {
            return mem::take(&mut self.last);
        }
        self.host.serve();
        self.feed();
        self.host.take_shown()
    }

    fn type_bytes(&mut self, bytes: &[u8]) {
        if bytes == INTERRUPT {
            // Vale anche per ciò che è stato incollato.
            self.waiting.clear();
            self.host.type_bytes(bytes);
        } else {
            self.waiting.extend(bytes);
            self.feed();
        }
    }

    fn resize(&mut self, rows: usize, columns: usize, pixels: (u16, u16)) {
        self.host.resize(size(rows, columns, pixels));
    }

    fn ending(&mut self) -> Option<Ending> {
        let ending = match self.host.outcome() {
            Ok(None) => return None,
            Ok(Some(Outcome::Exited(code))) => Ending::Exited(code as i32),
            _ => Ending::Interrupted,
        };
        loop {
            self.host.serve();
            let shown = self.host.take_shown();
            if shown.is_empty() {
                return Some(ending);
            }
            self.last.extend(shown);
        }
    }

    fn is_busy(&self) -> bool {
        // La shell può eseguire anche senza avviare programmi, per esempio un ciclo.
        self.host.is_busy() || (self.is_native && self.host.composes_lines())
    }

    fn hang_up(&mut self) {
        self.close();
    }

    fn handles(&self) -> Vec<&Handle> {
        self.host.handles().collect()
    }
}

fn size(rows: usize, columns: usize, (width, height): (u16, u16)) -> Size {
    Size {
        rows: rows as u16,
        columns: columns as u16,
        pixels: [width, height],
    }
}

/// Argomenti: nome dell'applicazione, byte di memoria che può usare, programma da avviare e i suoi argomenti.
pub fn run() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let [name, memory, command, arguments @ ..] = &arguments[..] else {
        return Err("manca il programma da avviare".into());
    };
    let display = take_service(nova_display_client::SERVICE)
        .and_then(Handle::from_raw)
        .ok_or("nessuno schermo")?;
    let door = Door(Channel(display));
    let program = Hosted::start(command, arguments, memory.parse()?)?;
    let mut terminal = Terminal::new(name.as_str(), Box::new(program));
    let points =
        |(width, height)| nova_display_client::Size::new(width, height).ok_or("dimensioni");
    let options = nova_ui::Options {
        title: name,
        size: points(SIZE)?,
        minimum: points(MINIMUM)?,
        portable: false,
    };
    nova_ui::run(&mut || door.open(), &options, &mut terminal, &mut |_| {})
}
