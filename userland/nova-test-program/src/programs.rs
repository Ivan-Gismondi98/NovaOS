//! Programmi ordinari, letti dal disco e scritti con la libreria standard di Rust.

use core::time::Duration;

use nova_disk_driver::MANIFEST;
use nova_program::files::{self, Access, Folder, Options};
use nova_program::startup::{Kind, send};
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::pipe::{self, Reader};
use nova_rt::process::{Launch, Outcome, Program};

use crate::drivers::Session;
use crate::files::{Service, VOLUME, partition};
use crate::ipc::{channel, ok};

const TRANSFER: usize = 1 << 20;
/// Pagine del programma e di quelli che avvia.
const PAGES: u64 = 7000;
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Pagine del programma che disegna insieme tre schermate Full HD.
const DRAWING_PAGES: u64 = 60_000;

pub(crate) fn use_programs(handle: u64) {
    with_files(handle, |service| {
        let program = load(service, b"prova");
        run(service, &program, &launch(PAGES), &["prova"], DONE);

        // Di terze parti: legge un file scritto dal programma precedente.
        let program = load(service, b"hexyl");
        // Senza colori: il registro non accetta caratteri di controllo.
        let options = ["hexyl", "--color=never", "--border=ascii", "std.txt"];
        run(service, &program, &launch(PAGES), &options, DONE);
        let options = ["hexyl", "/documenti/linux.txt"];
        run(
            service,
            &program,
            &launch(PAGES),
            &options,
            Outcome::Exited(1),
        );
    });
}

/// Lo stesso programma disegna le schermate anche su Linux: `tools/nova-dev` confronta i risultati.
pub(crate) fn draw_interface(handle: u64) {
    with_files(handle, |service| {
        let program = load(service, b"grafica");
        let options = ["grafica", "schermate", "/dati"];
        run(service, &program, &launch(DRAWING_PAGES), &options, DONE);
    });
}

/// Programmi per Linux: il primo si può caricare a qualsiasi indirizzo, il secondo solo al proprio.
pub(crate) fn run_linux(handle: u64) {
    with_files(handle, |service| {
        let runtime = load(service, b"linux");
        let launch = Launch {
            can_place: true,
            ..self::launch(PAGES)
        };
        let start = |name: &str, arguments: &[&str], outcome| {
            let mut options = [""; 7];
            options[..3].copy_from_slice(&["/programmi/linux", name, name]);
            options[3..][..arguments.len()].copy_from_slice(arguments);
            let options = &options[..3 + arguments.len()];
            run(service, &runtime, &launch, options, outcome);
        };
        let all = ["tutto", "due parole", "", "però"];
        start("/programmi/prova-linux", &all, DONE);
        start("/programmi/prova-linux-fissa", &all, DONE);

        let program = "/programmi/prova-linux";
        start(program, &["codice"], Outcome::Exited(7));
        // Interrotto da sé, con il segnale 6.
        start(program, &["interrompi"], Outcome::Exited(256 + 6));
        // Accesso vietato, segnalato dal processore.
        for misuse in ["accesso", "stack"] {
            start(program, &[misuse], Outcome::Failed(PAGE_FAULT));
        }
        start("/programmi/assente", &[], Outcome::Exited(127));
        start("/altrove/prova", &[], Outcome::Exited(127));
        start("/programmi/testo", &[], Outcome::Exited(126));

        // Senza il permesso di scegliere gli indirizzi non può eseguire nulla.
        let options = ["linux", program, program, "codice"];
        run(
            service,
            &runtime,
            &self::launch(PAGES),
            &options,
            Outcome::Exited(126),
        );
    });
}

const DONE: Outcome = Outcome::Exited(0);
const PAGE_FAULT: u8 = 14;

fn launch(pages: u64) -> Launch {
    Launch {
        pages,
        ..Launch::ORDINARY
    }
}

fn with_files(handle: u64, test: impl FnOnce(&Service)) {
    let received = ok(channel(handle).receive(&mut [], None));
    let [Some(manager), Some(driver), Some(storage), Some(disk)] = received.handles else {
        panic!("risorse assenti");
    };
    let [manager, driver, storage] = [manager, driver, storage].map(Program);
    let disk = Device(disk);
    let session = Session::start(&manager, &disk);
    session.add_driver(&MANIFEST, &driver, [0; 2]);
    let Ok(service) = Service::start(&storage, partition(&session, VOLUME)) else {
        panic!("filesystem non riconosciuto");
    };

    test(&service);

    service.close();
    session.close(&disk);
}

fn done<T>(result: Result<T, files::Error>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("file non accessibile: {error:?}"),
    }
}

fn load(service: &Service, name: &[u8]) -> Program {
    let mut folder = done(Folder::new(
        service.connect("programmi", Access::READ),
        TRANSFER,
    ));
    let (file, info) = done(folder.open(Options::READ, name));
    let length = info.length as usize;
    let space = length.next_multiple_of(4096);
    let start = ok(nova_rt::map(space));
    // SAFETY: la memoria è appena stata concessa, è azzerata e nessun altro la usa.
    let content = unsafe { core::slice::from_raw_parts_mut(start.as_ptr(), length) };
    let mut position = 0;
    while position < length {
        let count = done(folder.read(file, position as u64, &mut content[position..]));
        assert!(count > 0, "programma incompleto");
        position += count;
    }
    done(folder.close(file));
    let program = ok(Program::from_file(content));
    // SAFETY: `content` non serve più: il kernel ne ha una copia.
    ok(unsafe { nova_rt::unmap(start, space) });
    program
}

/// Esegue il programma e ne scrive l'uscita nel registro, riga per riga. Deve terminare con `outcome`.
fn run(
    service: &Service,
    program: &Program,
    launch: &Launch,
    arguments: &[&str],
    outcome: Outcome,
) {
    let (output, writer) = ok(pipe::create());
    let error = ok(writer.try_clone());
    let [near, far] = ok(Channel::pair());
    let process = ok(program.start_with(launch, Some(far.0)));
    let give = |kind, data: &str, handle: Option<Handle>| {
        ok(send(&near, kind, data.as_bytes(), handle, TIMEOUT));
    };
    for argument in arguments {
        give(Kind::Argument, argument, None);
    }
    give(Kind::Variable, "LINGUA=italiano", None);
    give(Kind::Variable, "NOVA_RISORSE=/programmi/risorse", None);
    let data = service.connect("dati", Access::ALL);
    give(Kind::Folder, "/dati", Some(data.0));
    let programs = service.connect("programmi", Access::READ);
    give(Kind::Folder, "/programmi", Some(programs.0));
    give(Kind::Directory, "/dati", None);
    give(Kind::Output, "", Some(writer.0));
    give(Kind::Error, "", Some(error.0));
    give(Kind::End, "", None);

    log_lines(&output);
    ok(wait(&[&process.0], TIMEOUT));
    let actual = ok(process.outcome());
    assert!(
        actual == Some(outcome),
        "esito inatteso del programma: {actual:?}"
    );
}

fn log_lines(source: &Reader) {
    let mut buffer = [0; nova_rt::MAX_LOG];
    let mut length = 0;
    loop {
        let count = ok(source.read(&mut buffer[length..]));
        length += count;
        while let Some(end) = buffer[..length].iter().position(|byte| *byte == b'\n') {
            log(&buffer[..end]);
            buffer.copy_within(end + 1..length, 0);
            length -= end + 1;
        }
        if count == 0 || length == buffer.len() {
            log(&buffer[..length]);
            length = 0;
        }
        if count == 0 {
            return;
        }
    }
}

fn log(line: &[u8]) {
    if !line.is_empty() {
        let text = core::str::from_utf8(line).unwrap_or("(testo non valido)");
        ok(nova_rt::log(text));
    }
}
