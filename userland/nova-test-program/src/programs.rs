//! Programmi ordinari, letti dal disco e scritti con la libreria standard di Rust.

use core::time::Duration;

use nova_disk_driver::MANIFEST;
use nova_net_client::Network;
use nova_program::files::{self, Access, Folder, Options};
use nova_program::startup::{Kind, send};
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::pipe::{self, Reader};
use nova_rt::process::{Launch, Outcome, Priority, Program};

use crate::arch::MEMORY_ERROR;
use crate::drivers::Session;
use crate::files::{Service, VOLUME, partition};
use crate::ipc::{channel, ok};
use crate::serving::{Running, group};

const TRANSFER: usize = 1 << 20;
/// Pagine del programma e di quelli che avvia.
const PAGES: u64 = 7000;
pub(crate) const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Come sopra, se ognuno carica anche la libreria C più comune, di oltre 2 MiB.
pub(crate) const DYNAMIC_PAGES: u64 = 20_000;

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

        let program = load(service, b"prova-copie");
        run(service, &program, &launch(PAGES), &["prova-copie"], DONE);
    });
}

/// `tools/nova-dev` confronta poi i risultati con quelli di bash.
pub(crate) fn use_shell(handle: u64) {
    with_files(handle, |service| {
        let program = load(service, b"brush");
        let launch = launch(DYNAMIC_PAGES);
        run(service, &program, &launch, &["brush", "tutti.sh"], DONE);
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
            start(program, &[misuse], Outcome::Failed(MEMORY_ERROR));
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

pub(crate) fn run_linux_threads(handle: u64) {
    with_files(handle, |service| {
        let runtime = load(service, b"linux");
        let launch = Launch {
            can_place: true,
            ..launch(DYNAMIC_PAGES)
        };
        for program in ["/programmi/prova-linux", "/programmi/prova-linux-dinamica"] {
            let options = ["/programmi/linux", program, program, "thread"];
            run(service, &runtime, &launch, &options, Outcome::Exited(9));
        }
    });
}

pub(crate) fn run_linux_signals(handle: u64) {
    with_files(handle, |service| {
        let runtime = load(service, b"linux");
        let launch = Launch {
            can_place: true,
            ..launch(DYNAMIC_PAGES)
        };
        for program in ["/programmi/prova-linux", "/programmi/prova-linux-dinamica"] {
            let options = ["/programmi/linux", program, program, "segnali"];
            run(service, &runtime, &launch, &options, DONE);
        }
    });
}

/// La rete è quella simulata da `network/nova-net-simulator`.
pub(crate) fn run_linux_network(handle: u64) {
    const ROUTER: &str = "10.0.2.2";
    with_files_and(handle, |service, [manager, driver, program, card]| {
        let (manager, card) = (Program(manager), Device(card));
        let session = Session::start(&manager, &card);
        session.add_driver(&nova_ethernet_driver::MANIFEST, &Program(driver), [0; 2]);
        let channel = session.connect(nova_ethernet_driver::MANIFEST.name);
        let running = Running::start(
            [Some(group(Some(channel)))],
            &Program(program),
            Priority::Inherited,
        );

        let runtime = load(service, b"linux");
        let launch = Launch {
            can_place: true,
            ..launch(DYNAMIC_PAGES)
        };
        let fixed = "/programmi/prova-linux";
        let options = ["/programmi/linux", fixed, fixed, "rete-negata"];
        run(service, &runtime, &launch, &options, DONE);
        for program in [fixed, "/programmi/prova-linux-dinamica"] {
            let options = ["/programmi/linux", program, program, "rete", ROUTER];
            let network = Network(running.connect());
            run_with(service, &runtime, &launch, &options, DONE, Some(network));
        }
        drop(running);
        session.close(&card);
    });
}

/// Le righe attese sono in `tools/nova-dev`.
pub(crate) fn run_linux_shell(handle: u64) {
    const SCRIPT: &str = "\
        PATH=/programmi
        for n in 1 2 3; do echo \"riga $n\"; done | tr a-z A-Z
        somma=0; n=0
        while [ $n -lt 10 ]; do n=$((n + 1)); somma=$((somma + n)); done
        echo \"somma $somma\"
        (cd /dati && echo uno > lista && echo due >> lista && echo tre >> lista)
        echo \"righe $(cat /dati/lista | wc -l)\"
        cat <<fine | head -n 1
testo di $(cat /dati/lista | head -n 2 | tail_non_esiste 2>/dev/null || echo ripiego)
altro
fine
        rm() { /programmi/prova-linux codice; }
        rm; echo \"esito $?\"
        trap 'echo segnale preso' USR1; dash -c 'kill -USR1 $PPID'; trap - USR1
        dash -c 'kill -TERM $$; echo mai'
        echo \"sottoshell $?\"
        echo 'scritto da un programma per Linux' > /dati/linux.txt
        exec /programmi/prova-linux codice";
    with_files(handle, |service| {
        let runtime = load(service, b"linux");
        let launch = Launch {
            can_place: true,
            ..launch(DYNAMIC_PAGES)
        };
        let options = ["/programmi/linux", "/programmi/dash", "dash", "-c", SCRIPT];
        run(service, &runtime, &launch, &options, Outcome::Exited(7));
    });
}

pub(crate) fn run_linux_dynamic(handle: u64) {
    with_files(handle, |service| {
        let runtime = load(service, b"linux");
        let launch = Launch {
            can_place: true,
            ..launch(DYNAMIC_PAGES)
        };
        let program = "/programmi/prova-linux-dinamica";
        let mut options = [
            "/programmi/linux",
            program,
            program,
            "tutto",
            "due parole",
            "",
            "però",
        ];
        run(service, &runtime, &launch, &options, DONE);
        // Una libreria non è un programma.
        options[1] = "/programmi/libgcc_s.so.1";
        run(service, &runtime, &launch, &options, Outcome::Exited(126));
    });
}

const DONE: Outcome = Outcome::Exited(0);

fn launch(pages: u64) -> Launch {
    Launch {
        pages,
        ..Launch::ORDINARY
    }
}

pub(crate) fn with_files(handle: u64, test: impl FnOnce(&Service)) {
    let channel = channel(handle);
    use_disk(receive_all(&channel), test);
}

/// Come [`with_files`], con altre quattro risorse che arrivano dopo le prime.
fn with_files_and(handle: u64, test: impl FnOnce(&Service, [Handle; 4])) {
    let channel = channel(handle);
    let disk = receive_all(&channel);
    let others = receive_all(&channel);
    use_disk(disk, |service| test(service, others));
}

fn receive_all(channel: &Channel) -> [Handle; 4] {
    let received = ok(channel.receive(&mut [], None));
    received.handles.map(|handle| match handle {
        Some(handle) => handle,
        None => panic!("risorse assenti"),
    })
}

fn use_disk([manager, driver, storage, disk]: [Handle; 4], test: impl FnOnce(&Service)) {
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

pub(crate) fn load(service: &Service, name: &[u8]) -> Program {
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
    run_with(service, program, launch, arguments, outcome, None);
}

/// Come [`run`], con un canale verso il servizio di rete.
fn run_with(
    service: &Service,
    program: &Program,
    launch: &Launch,
    arguments: &[&str],
    outcome: Outcome,
    network: Option<Network>,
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
    if launch.can_place {
        // Dove i programmi per Linux cercano le librerie.
        for path in ["/lib64", "/lib/x86_64-linux-gnu"] {
            let libraries = service.connect("programmi", Access::READ);
            give(Kind::Folder, path, Some(libraries.0));
        }
    }
    if let Some(network) = network {
        give(Kind::Service, nova_net_client::SERVICE, Some(network.0.0));
    }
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
