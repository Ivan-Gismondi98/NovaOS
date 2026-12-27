//! Kernel fermo all'avvio, in attesa di GDB.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

use crate::cli::DebugOptions;
use crate::image::{self, KERNEL_PATH};
use crate::scenario::Program;
use crate::{Error, cargo, progress, vm};

/// Chi cerca un errore resta fermo sulle istruzioni quanto vuole.
const NO_HURRY: Duration = Duration::from_secs(24 * 60 * 60);

/// Percorso su cui QEMU attende GDB. Un file, e non una porta di rete: chi si collega controlla tutta la macchina.
struct Socket(PathBuf);

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(crate) fn run(options: DebugOptions) -> Result<(), Error> {
    if options.scenario.program != Program::Kernel {
        return Err("lo scenario non avvia il kernel".into());
    }
    let image = image::create_for_debugger(options.scenario)?;
    let name = format!("nova-debugger-{}.sock", process::id());
    let socket = Socket(env::temp_dir().join(name));
    let commands = image.with_extension("gdb");
    fs::write(&commands, setup(&socket.0)?)?;

    let mut vm = options.vm;
    vm.debugger = Some(socket.0.clone());
    if !options.is_check {
        println!(
            "Il kernel attende GDB. In un altro terminale:\n\n  gdb -x {}\n\n\
             Ctrl+C qui chiude la macchina. Seriale: {}",
            commands.display(),
            image.with_extension("log").display()
        );
        vm.timeout = NO_HURRY;
        println!("{}", vm::boot(&vm, options.scenario, &image)?);
        return Ok(());
    }

    let end = Instant::now() + vm.timeout;
    let socket = &socket.0;
    let found = thread::scope(|scope| {
        let debugger =
            scope.spawn(move || check(&commands, socket, end).map_err(|error| error.to_string()));
        let result = vm::boot(&vm, options.scenario, &image);
        let found = debugger.join().map_err(|_| "controllo interrotto")?;
        // Se GDB non riesce la macchina resta ferma: la causa va indicata per prima.
        found.and_then(|()| result.map_err(|error| error.to_string()))
    });
    println!(
        "{}\nGDB riconosce funzioni, righe e valori del kernel",
        found?
    );
    Ok(())
}

/// Comandi con cui GDB trova i dati del kernel, i sorgenti e la macchina.
fn setup(socket: &Path) -> Result<String, Error> {
    let root = progress::root().canonicalize()?;
    let kernel = root.join("target").join(KERNEL_PATH);
    let rust = cargo::sysroot()?;
    let text = |path: &Path| {
        let text = path.to_str().map(str::to_owned);
        text.ok_or_else(|| format!("il percorso non è UTF-8 valido: {}", path.display()))
    };
    let (root, rust) = (text(&root)?, text(&rust)?);
    // I percorsi nei file sono quelli fissi di `cargo::without_local_paths`.
    Ok(format!(
        "set confirm off\n\
         file \"{kernel}\"\n\
         set substitute-path /nova \"{root}\"\n\
         set substitute-path /rust \"{rust}\"\n\
         source {rust}/lib/rustlib/etc/gdb_load_rust_pretty_printers.py\n\
         target remote {socket}\n",
        kernel = text(&kernel)?,
        socket = text(socket)?,
    ))
}

/// Usa GDB come una persona: si ferma in una funzione, guarda dove si trova e che cosa contiene, e riparte.
fn check(commands: &Path, socket: &Path, end: Instant) -> Result<(), Error> {
    while !socket.exists() {
        if Instant::now() > end {
            return Err("QEMU non attende GDB".into());
        }
        thread::sleep(Duration::from_millis(50));
    }
    let steps = [
        "break nova_kernel::boot_data::print_summary",
        "continue",
        "backtrace",
        "list",
        "next",
        "info args",
        "detach",
    ];
    let steps = steps.iter().flat_map(|step| ["-ex", step]);
    let output = Command::new("gdb")
        .args(["--batch", "-nx", "-x"])
        .arg(commands)
        .args(steps)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("gdb non si avvia: {error}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let expected = [
        "Breakpoint 1, nova_kernel::boot_data::print_summary",
        "in nova_kernel::kernel_main ()",
        // Una riga del sorgente e il valore di un argomento.
        "fn print_summary(",
        "info = ",
    ];
    match expected.iter().find(|expected| !text.contains(**expected)) {
        None => Ok(()),
        Some(missing) => {
            let errors = String::from_utf8_lossy(&output.stderr);
            Err(format!("GDB non mostra «{missing}»:\n{text}{errors}").into())
        }
    }
}
