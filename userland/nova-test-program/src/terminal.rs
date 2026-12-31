//! Programmi per Linux usati da un terminale, come farebbe una persona: tasti in ingresso, testo in uscita.

use alloc::string::ToString;
use alloc::vec::Vec;

use nova_program::files::Access;
use nova_program::startup::{Kind, send};
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::process::{Launch, Outcome};
use nova_terminal::Size;
use nova_terminal_client::SERVICE;
use nova_terminal_host::Host;

use crate::arch::LIBRARIES;
use crate::files::Service;
use crate::ipc::ok;
use crate::programs::{DYNAMIC_PAGES, TIMEOUT, load, with_files};

/// Dove i programmi trovano ciò che si aspettano: librerie e descrizione del terminale.
const PROGRAMS: [&str; 4] = [
    "/programmi",
    LIBRARIES[0],
    LIBRARIES[1],
    "/usr/share/terminfo/x",
];
const VARIABLES: [&str; 4] = [
    "TERM=xterm-256color",
    "PATH=/programmi",
    "PS1=pronto> ",
    "HOME=/dati",
];
const PROMPT: &str = "pronto> ";

/// Finestra di prova, senza disegno.
struct Window {
    host: Host,
    /// Ciò che è comparso dopo l'ultimo testo trovato.
    shown: Vec<u8>,
}

impl Window {
    fn start(service: &Service, arguments: &[&str]) -> Self {
        let runtime = load(service, b"linux");
        let mut host = ok(Host::new(Size {
            rows: 24,
            columns: 80,
            pixels: [0; 2],
        }));
        let start = ok(host.prepare());
        let launch = Launch {
            pages: DYNAMIC_PAGES,
            can_place: true,
            ..Launch::ORDINARY
        };
        let [near, far] = ok(Channel::pair());
        let process = ok(runtime.start_with(&launch, Some(far.0)));
        host.started(start.token, process);
        let give = |kind, data: &str, handle: Option<Handle>| {
            ok(send(&near, kind, data.as_bytes(), handle, TIMEOUT));
        };
        for argument in arguments {
            give(Kind::Argument, argument, None);
        }
        for variable in VARIABLES {
            give(Kind::Variable, variable, None);
        }
        for path in PROGRAMS {
            let folder = service.connect("programmi", Access::READ);
            give(Kind::Folder, path, Some(folder.0));
        }
        let data = service.connect("dati", Access::ALL);
        give(Kind::Folder, "/dati", Some(data.0));
        give(Kind::Directory, "/dati", None);
        for handle in start.signals {
            give(Kind::Signals, "", Some(handle));
        }
        give(Kind::Service, SERVICE, Some(start.terminal.0));
        give(Kind::End, "", None);
        Self {
            host,
            shown: Vec::new(),
        }
    }

    /// Fa lavorare il terminale fino al prossimo avvenimento.
    fn advance(&mut self, what: &str) {
        let end = {
            let handles: Vec<_> = self.host.handles().collect();
            wait(&handles, TIMEOUT)
        };
        self.host.serve();
        self.shown.extend(self.host.take_shown());
        if let Err(error) = end {
            let shown = self.shown.escape_ascii().to_string();
            // Un messaggio del registro è breve: conta la fine.
            let start = shown.len().saturating_sub(nova_rt::MAX_LOG);
            done(&shown[start..]);
            panic!("{error:?} aspettando {what:?}");
        }
    }

    /// Attende che compaia un testo.
    fn expect(&mut self, text: &str) {
        loop {
            let found = self
                .shown
                .windows(text.len())
                .position(|part| part == text.as_bytes());
            if let Some(position) = found {
                self.shown.drain(..position + text.len());
                return;
            }
            self.advance(text);
        }
    }

    /// Attende che un programma sia in primo piano al posto della shell.
    fn wait_busy(&mut self) {
        while !self.host.is_busy() {
            self.advance("programma in primo piano");
        }
    }

    fn press(&mut self, keys: &str) {
        self.host.type_bytes(keys.as_bytes());
        self.shown.extend(self.host.take_shown());
    }

    /// Scrive un comando e attende il testo, poi che la shell sia di nuovo pronta.
    fn run(&mut self, command: &str, text: &str) {
        self.press(command);
        self.press("\r");
        self.expect(text);
        self.expect(PROMPT);
    }

    fn end(mut self) -> Outcome {
        loop {
            if let Some(outcome) = ok(self.host.outcome()) {
                return outcome;
            }
            self.advance("fine");
        }
    }
}

fn done(what: &str) {
    ok(nova_rt::log(what));
}

/// Le righe attese sono in `tools/nova-dev`.
pub(crate) fn run_linux_terminal(handle: u64) {
    with_files(handle, |service| {
        let mut window = Window::start(
            service,
            &[
                "/programmi/linux",
                "/programmi/bash",
                "bash",
                "--norc",
                "--noprofile",
                "-i",
            ],
        );
        window.expect(PROMPT);
        // Freccia a sinistra e tasto per cancellare: li interpreta la shell.
        window.run("echo sommaX\x1b[D\x1b[C\x7f $((6 * 7))", "\rsomma 42\r\n");
        window.run("stty size", "\r24 80\r\n");
        window.host.resize(Size {
            rows: 30,
            columns: 100,
            pixels: [0; 2],
        });
        window.run("stty size", "\r30 100\r\n");
        done("Shell interattiva provata");

        // La scritta dice che la shell ha già rimesso il terminale come prima.
        window.press("echo via; cat\r");
        window.expect("\rvia\r\n");
        // Qui è il terminale a correggere la riga.
        window.press("rigx\x7fa\r");
        window.expect("rigx\x08 \x08a\r\nriga\r\n");
        window.press("\x03");
        window.expect("^C");
        window.expect(PROMPT);
        window.run("echo esito $?", "\resito 130\r\n");
        // Un programma che non chiama mai il sistema.
        window.press("dash -c 'echo via; while :; do :; done'\r");
        window.expect("\rvia\r\n");
        window.press("\x03");
        window.expect(PROMPT);
        window.run("echo esito $?", "\resito 130\r\n");
        window.press("dash -c 'echo via; while :; do :; done'\r");
        window.expect("\rvia\r\n");
        window.press("\x1a");
        window.expect("Stopped");
        window.expect(PROMPT);
        window.press("fg\r");
        window.expect("done'\r\n");
        // Prima i tasti arriverebbero ancora alla shell.
        window.wait_busy();
        window.press("\x1c");
        window.expect(PROMPT);
        window.run("echo esito $?", "\resito 131\r\n");
        done("Programmi interrotti con Ctrl+C");

        // La scritta dice che la shell ha già rimesso il terminale come prima.
        window.press("echo via; cat\r");
        window.expect("\rvia\r\n");
        window.press("prima\r");
        window.expect("prima\r\nprima\r\n");
        window.press("\x1a");
        window.expect("Stopped");
        window.expect(PROMPT);
        window.run("jobs", "Stopped");
        window.press("fg\r");
        window.expect("\rcat\r\n");
        window.press("dopo\r");
        window.expect("dopo\r\ndopo\r\n");
        window.press("\x04");
        window.expect(PROMPT);
        window.run("cat &", "[1]");
        window.run("sleep 0.2; jobs", "Stopped");
        window.run("kill -9 %1; wait; echo tolto", "tolto");
        done("Programmi sospesi e ripresi");

        window.run("seq 1 500 > numeri; echo ok", "\rok\r\n");
        window.press("less numeri\r");
        window.expect("\n29");
        window.press("G");
        window.expect("500");
        window.press("q");
        window.expect(PROMPT);
        window.press("nano --ignorercfiles nota.txt\r");
        window.expect("nota.txt");
        window.press("scritto con nano");
        window.expect("nano");
        window.press("\x0f");
        window.expect("File Name to Write");
        window.press("\r");
        window.expect("Wrote 1 line");
        window.press("\x18");
        window.expect(PROMPT);
        window.run("cat nota.txt", "\rscritto con nano\r\n");
        done("Programmi a tutto schermo provati");

        window.press("exit 5\r");
        let outcome = window.end();
        assert!(outcome == Outcome::Exited(5), "esito: {outcome:?}");

        // La finestra si chiude mentre un programma attende.
        let mut window = Window::start(service, &["/programmi/linux", "/programmi/cat", "cat"]);
        window.press("prova\r");
        window.expect("prova\r\nprova\r\n");
        window.host.hang_up();
        let outcome = window.end();
        assert!(outcome == Outcome::Stopped, "esito: {outcome:?}");
        done("Terminale chiuso");
    });
}
