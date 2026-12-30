//! Programmi per Linux da eseguire su NOVA OS.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::architecture::Architecture;
use crate::{Error, cargo, image, ubuntu, volume};

const TARGET: &str = "x86_64-unknown-linux-musl";

/// Come il precedente, con la libreria C più comune, `glibc`, collegata in modo dinamico.
const DYNAMIC_TARGET: &str = "x86_64-unknown-linux-gnu";
/// Dove Ubuntu tiene le librerie, e quelle che servono ai programmi in Rust.
const LIBRARIES: &str = "/lib/x86_64-linux-gnu";
const NEEDED: [&str; 3] = ["ld-linux-x86-64.so.2", "libc.so.6", "libgcc_s.so.1"];

/// Gli stessi per ARM64. Il primo si collega con il linker di Rust, il secondo con quello di Ubuntu.
const ARM64_TARGET: &str = "aarch64-unknown-linux-musl";
const ARM64_DYNAMIC_TARGET: &str = "aarch64-unknown-linux-gnu";
const ARM64_LINKER: &str = "aarch64-linux-gnu-gcc";
const ARM64_LIBRARIES: &str = "usr/lib/aarch64-linux-gnu";
const ARM64_NEEDED: [&str; 3] = ["ld-linux-aarch64.so.1", "libc.so.6", "libgcc_s.so.1"];

/// Programmi di Ubuntu già presenti sul computer, che usano solo la libreria C: la shell e alcuni comandi.
const SYSTEM_PROGRAMS: [&str; 5] = ["dash", "cat", "tr", "wc", "head"];
/// Come sopra, per usare un terminale.
const TERMINAL_PROGRAMS: [&str; 6] = ["bash", "less", "nano", "seq", "sleep", "stty"];
/// Le loro librerie, e la descrizione del terminale.
const TERMINAL_FILES: [(&str, &str); 3] = [
    ("libtinfo.so.6", LIBRARIES),
    ("libncursesw.so.6", LIBRARIES),
    ("xterm-256color", "/usr/share/terminfo/x"),
];

/// Programmi di Ubuntu della matrice in `docs/compat/programmi-provati.md`, con il file che li prova.
const TOOLS: [&str; 53] = [
    "awk",
    "base64",
    "bash",
    "basename",
    "bzip2",
    "cat",
    "chmod",
    "cmp",
    "cp",
    "curl",
    "cut",
    "date",
    "dash",
    "diff",
    "dirname",
    "du",
    "env",
    "expr",
    "find",
    "flock",
    "git",
    "grep",
    "gzip",
    "head",
    "ls",
    "md5sum",
    "mkdir",
    "mktemp",
    "mv",
    "od",
    "perl",
    "python3.12",
    "realpath",
    "rm",
    "rmdir",
    "sed",
    "seq",
    "sha256sum",
    "sleep",
    "sort",
    "split",
    "stat",
    "tail",
    "tar",
    "tee",
    "touch",
    "tr",
    "uname",
    "uniq",
    "wc",
    "xargs",
    "xz",
    "yes",
];
/// Programmi e descrizioni di ALSA, per le prove del suono.
const SOUND_TOOL: &str = "aplay";
pub(crate) const SOUND_FILES: &str = "/usr/share/alsa";
/// Elenca i sorgenti e i moduli compilati usati dalla prova.
const PYTHON_FILES: &str = "
import argparse, contextlib, encodings.idna, http.server, json, runpy, sqlite3, sys
for module in list(sys.modules.values()):
    if not module.__name__.startswith(('_ssl', 'ssl', 'sitecustomize')):
        for name in ('__file__', '__cached__'):
            path = getattr(module, name, None) or ''
            if path.startswith('/usr/lib/python3.12/'):
                print(path)
";
/// Prova i comandi di base.
pub(crate) const COMMANDS: &str = concat!(
    include_str!("linux/inizio.sh"),
    include_str!("linux/comandi.sh"),
    include_str!("linux/fine.sh"),
);
/// Prova compressione, linguaggi, versioni dei file e rete.
pub(crate) const TOOLKIT: &str = concat!(
    include_str!("linux/inizio.sh"),
    include_str!("linux/strumenti.sh"),
    include_str!("linux/fine.sh"),
);

/// Prova il dispositivo audio, e a un secondo avvio il microfono.
pub(crate) const SOUND: &str = concat!(
    include_str!("linux/inizio.sh"),
    include_str!("linux/suono.sh"),
    include_str!("linux/fine.sh"),
);

/// Programmi di un'applicazione che si usa da un terminale. `COLORS` lo conosce anche
/// `graphics/nova-desktop-test`, `examples/scrivania/terminal.rs`.
const SHELL_SCRIPTS: [(&str, &str); 3] = [
    ("colori", "#!/usr/bin/bash\ncat /usr/share/colori.txt\n"),
    ("attesa", "#!/usr/bin/bash\necho In attesa\nexec cat\n"),
    ("errore", "#!/usr/bin/bash\necho Qualcosa non va\nexit 3\n"),
];
/// Come sopra, per i programmi di [`copy_tools`]: 300 MiB scritti davvero, un archivio di git, una connessione.
const TOOL_SCRIPTS: [(&str, &str); 3] = [
    ("memoria", include_str!("linux/memoria.py")),
    ("versioni", include_str!("linux/versioni.sh")),
    ("rete", include_str!("linux/rete.py")),
];
const COLORS: &str =
    include_str!("../../../graphics/nova-desktop-test/examples/scrivania/terminale/colori.txt");
/// Avvia la shell.
pub(crate) const SHELL: &str =
    "#!/usr/bin/bash\nexport PS1='pronto> '\nexec bash --norc --noprofile -i\n";

/// Copia nella radice `root` di un'applicazione una shell con pochi programmi.
pub(crate) fn copy_shell(root: &Path) -> Result<(), Error> {
    let programs = root.join("usr/bin");
    let shared = root.join("usr/share");
    let descriptions = shared.join("terminfo/x");
    for folder in [&programs, &descriptions, &root.join("lib64")] {
        fs::create_dir_all(folder)?;
    }
    let mut sources = Vec::new();
    for program in ["cat"].into_iter().chain(TERMINAL_PROGRAMS) {
        let source = Path::new("/usr/bin").join(program);
        fs::copy(&source, programs.join(program))?;
        sources.push(source);
    }
    for (name, text) in SHELL_SCRIPTS {
        fs::write(programs.join(name), text)?;
    }
    fs::write(shared.join("colori.txt"), COLORS)?;
    let (name, folder) = TERMINAL_FILES[2];
    fs::copy(Path::new(folder).join(name), descriptions.join(name))?;
    copy_libraries(&sources, root)
}

/// Aggiunge alla shell di [`copy_shell`] git, Python e gli altri programmi di Ubuntu.
pub(crate) fn copy_shell_with_tools(root: &Path) -> Result<(), Error> {
    copy_tools(root)?;
    copy_shell(root)?;
    for (name, text) in TOOL_SCRIPTS {
        fs::write(root.join("usr/bin").join(name), text)?;
    }
    Ok(())
}

/// Mette nella cartella di un'applicazione il programma di prova che apre una finestra.
pub(crate) fn copy_window(folder: &Path) -> Result<(), Error> {
    let target = folder.join(nova_app_manifest::ROOT).join("usr/bin");
    fs::create_dir_all(&target)?;
    let programs = programs(Architecture::X86_64)?;
    let program = programs.iter().find(|(name, _)| *name == "prova-linux");
    let (name, source) = program.ok_or("programma di prova assente")?;
    volume::copy_program(source, &target.join(name))?;
    let script = format!("#!/usr/bin/{name} finestre\n");
    fs::write(folder.join(nova_app_manifest::PROGRAM), script)?;
    Ok(())
}

/// Copia nella radice `root` di un'applicazione i programmi di Ubuntu da provare, con le loro librerie.
pub(crate) fn copy_tools(root: &Path) -> Result<(), Error> {
    let programs = root.join("usr/bin");
    let libraries = root.join("lib/x86_64-linux-gnu");
    let loader = root.join("lib64");
    let shell = root.join("bin");
    for folder in [&programs, &libraries, &loader, &shell] {
        fs::create_dir_all(folder)?;
    }
    fs::copy("/usr/bin/dash", shell.join("sh"))?;
    let mut sources: Vec<PathBuf> = Vec::new();
    for tool in TOOLS {
        let source = Path::new("/usr/bin").join(tool);
        fs::copy(&source, programs.join(tool))
            .map_err(|error| format!("{}: {error}", source.display()))?;
        sources.push(source);
    }
    // Il disco è piccolo: Python stesso dice quali suoi file servono.
    let output = Command::new("/usr/bin/python3.12")
        .args(["-I", "-c", PYTHON_FILES])
        .output()?;
    let modules: Vec<PathBuf> = String::from_utf8(output.stdout)?
        .lines()
        .map(PathBuf::from)
        .collect();
    let is_library = |path: &&PathBuf| path.extension().is_some_and(|extension| extension == "so");
    sources.extend(modules.iter().filter(is_library).cloned());
    // I moduli compilati valgono solo se la data dei sorgenti non cambia: `cp` la conserva.
    let folders = [
        "/usr/lib/x86_64-linux-gnu/perl-base",
        "/usr/lib/locale/C.utf8",
    ]
    .map(PathBuf::from);
    image::execute(
        Command::new("cp")
            .args(["--archive", "--dereference", "--parents"])
            .args(modules.iter().chain(&folders))
            .arg(root),
    )?;
    copy_libraries(&sources, root)
}

/// Aggiunge a [`copy_tools`] i programmi che suonano e registrano con ALSA.
pub(crate) fn copy_sound_tools(root: &Path) -> Result<(), Error> {
    let source = Path::new("/usr/bin").join(SOUND_TOOL);
    // È lo stesso programma, che sceglie dal proprio nome.
    for name in [SOUND_TOOL, "arecord"] {
        fs::copy(&source, root.join("usr/bin").join(name))
            .map_err(|error| format!("{}: {error}. Installare alsa-utils", source.display()))?;
    }
    copy_sound_files(root)?;
    copy_libraries(&[source], root)
}

/// Copia le descrizioni di ALSA, che ogni programma con quella libreria legge.
pub(crate) fn copy_sound_files(root: &Path) -> Result<(), Error> {
    image::execute(
        Command::new("cp")
            .args(["--recursive", "--dereference", "--parents", SOUND_FILES])
            .arg(root),
    )
}

pub(crate) fn library(name: &str) -> PathBuf {
    Path::new(LIBRARIES).join(name)
}

/// Copia le librerie che servono ai programmi `sources`, e chi le carica.
pub(crate) fn copy_libraries(sources: &[PathBuf], root: &Path) -> Result<(), Error> {
    let loader = root.join("lib64").join(NEEDED[0]);
    fs::copy(Path::new(LIBRARIES).join(NEEDED[0]), loader)?;
    let libraries = root.join("lib/x86_64-linux-gnu");
    fs::create_dir_all(&libraries)?;
    let output = Command::new("ldd").args(sources).output()?;
    for line in String::from_utf8(output.stdout)?.lines() {
        // `nome => percorso (indirizzo)`
        let Some((name, rest)) = line.trim().split_once(" => ") else {
            continue;
        };
        let path = rest.split(' ').next().unwrap_or_default();
        let target = libraries.join(name);
        if !target.exists() {
            fs::copy(path, target).map_err(|error| {
                format!(
                    "libreria {name}: {error}. Installare il pacchetto di Ubuntu che la contiene"
                )
            })?;
        }
    }
    Ok(())
}

fn target() -> Result<PathBuf, Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Ok(root.join("target").canonicalize()?)
}

fn output(architecture: Architecture) -> Result<PathBuf, Error> {
    let output = target()?.join(match architecture {
        Architecture::X86_64 => "nova/linux",
        Architecture::Arm64 => "nova/linux-arm64",
    });
    fs::create_dir_all(&output)?;
    Ok(output)
}

/// Programma che esegue quelli per Linux, già compilato con il kernel.
pub(crate) fn translator(architecture: Architecture) -> Result<PathBuf, Error> {
    let runtime = target()?
        .join(architecture.system_target())
        .join("debug/nova-linux-runtime");
    let smaller = output(architecture)?.join("linux");
    volume::copy_program(&runtime, &smaller)?;
    Ok(smaller)
}

/// Il programma che nelle prove prende il posto del motore del browser.
pub(crate) fn fake_engine() -> Result<PathBuf, Error> {
    let name = "nova-fake-engine";
    let directory = output(Architecture::X86_64)?.join(name);
    image::execute(
        cargo::command()
            .args(["build", "--release", "--locked", "--quiet"])
            .args(["--package", name, "--target", TARGET])
            .arg("--target-dir")
            .arg(&directory)
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env("RUSTFLAGS", "-Ctarget-feature=+crt-static -Cstrip=symbols"),
    )?;
    Ok(directory.join(TARGET).join("release").join(name))
}

/// Vero se si possono compilare i programmi di prova per ARM64: serve un linker, del pacchetto `gcc-aarch64-linux-gnu`.
pub(crate) fn has_arm64_linker() -> bool {
    let output = Command::new(ARM64_LINKER).arg("--version").output();
    output.is_ok_and(|output| output.status.success())
}

/// Cartelle con i programmi e le librerie di Ubuntu.
fn system_folders(architecture: Architecture) -> Result<(PathBuf, PathBuf), Error> {
    Ok(match architecture {
        Architecture::X86_64 => ("/usr/bin".into(), LIBRARIES.into()),
        Architecture::Arm64 => {
            let root = ubuntu::arm64(&target()?.join("nova"))?;
            (root.join("usr/bin"), root.join(ARM64_LIBRARIES))
        }
    })
}

/// Un programma di Ubuntu. Nei suoi pacchetti può non essere ancora nella cartella definitiva.
fn system_program(folder: &Path, name: &str) -> PathBuf {
    let program = folder.join(name);
    if program.exists() {
        program
    } else {
        folder.join("../../bin").join(name)
    }
}

/// Come [`programs`], con quelli che usano un terminale.
pub(crate) fn terminal_programs(
    architecture: Architecture,
) -> Result<Vec<(&'static str, PathBuf)>, Error> {
    let mut programs = programs(architecture)?;
    let (folder, libraries) = system_folders(architecture)?;
    for program in TERMINAL_PROGRAMS {
        programs.push((program, system_program(&folder, program)));
    }
    let [first, second, (description, place)] = TERMINAL_FILES;
    for (name, _) in [first, second] {
        programs.push((name, libraries.join(name)));
    }
    programs.push((description, Path::new(place).join(description)));
    Ok(programs)
}

/// Compila il programma di prova in tre forme e vi aggiunge quello che le esegue, già compilato con il
/// kernel. Un file di testo serve a provare il rifiuto. Restituisce nomi e percorsi.
pub(crate) fn programs(architecture: Architecture) -> Result<Vec<(&'static str, PathBuf)>, Error> {
    let output = output(architecture)?;
    let (folder, libraries) = system_folders(architecture)?;
    let mut programs = vec![
        ("linux", translator(architecture)?),
        (
            "testo",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
        ),
    ];
    let (target, dynamic, needed) = match architecture {
        Architecture::X86_64 => (TARGET, DYNAMIC_TARGET, NEEDED),
        Architecture::Arm64 => (ARM64_TARGET, ARM64_DYNAMIC_TARGET, ARM64_NEEDED),
    };
    for library in needed {
        programs.push((library, libraries.join(library)));
    }
    for program in SYSTEM_PROGRAMS {
        programs.push((program, system_program(&folder, program)));
    }
    // Senza indirizzi fissi il programma si può caricare ovunque: è la forma predefinita di Rust.
    for (name, target, link, model) in [
        ("prova-linux", target, "+crt-static", "pic"),
        ("prova-linux-fissa", target, "+crt-static", "static"),
        ("prova-linux-dinamica", dynamic, "-crt-static", "pic"),
    ] {
        let directory = output.join(name);
        let flags = format!("-Ctarget-feature={link} -Crelocation-model={model} -Cstrip=symbols");
        let flags = match target {
            ARM64_TARGET => format!("{flags} -Clinker=rust-lld -Clink-self-contained=yes"),
            ARM64_DYNAMIC_TARGET => format!("{flags} -Clinker={ARM64_LINKER}"),
            _ => flags,
        };
        image::execute(
            cargo::command()
                .args(["build", "--release", "--locked", "--quiet"])
                .args(["--package", "nova-linux-test", "--target", target])
                .arg("--target-dir")
                .arg(&directory)
                .env_remove("CARGO_ENCODED_RUSTFLAGS")
                .env("RUSTFLAGS", flags),
        )?;
        programs.push((name, directory.join(target).join("release/nova-linux-test")));
    }
    Ok(programs)
}
