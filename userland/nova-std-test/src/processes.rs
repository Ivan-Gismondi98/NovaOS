//! Il programma avvia sé stesso con ruoli diversi.

use std::io::{self, BufRead, ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use std::{env, fs, thread};

use crate::Result;
use crate::files::expect;

const PROGRAM: &str = "/programmi/prova";
/// Più di quanto contiene un flusso.
const LONG: usize = 100_000;

/// Esegue il ruolo richiesto da chi ha avviato il programma.
pub(crate) fn play(role: &str, arguments: &[String]) -> ExitCode {
    let result = match role {
        "maiuscole" => to_uppercase(),
        "ambiente" => describe(arguments),
        "lungo" => write_long(),
        "thread" => count_threads(),
        "attesa" => loop {
            thread::sleep(Duration::from_secs(60));
        },
        "panic" => panic!("panic richiesto dalla prova"),
        "codice" => return ExitCode::from(37),
        _ => return ExitCode::from(2),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn to_uppercase() -> io::Result<()> {
    for line in io::stdin().lock().lines() {
        println!("{}", line?.to_uppercase());
    }
    Ok(())
}

fn describe(arguments: &[String]) -> io::Result<()> {
    println!("{arguments:?}");
    println!("{}", env::current_dir()?.display());
    let mut variables: Vec<_> = env::vars().collect();
    variables.sort();
    println!("{variables:?}");
    println!("{}", fs::exists("/dati/std.txt")?);
    let error = fs::write("/programmi/nuovo", "").map_err(|error| error.kind());
    println!("{error:?}");
    Ok(())
}

/// Avvia thread finché il sistema lo consente e ne scrive il numero.
fn count_threads() -> io::Result<()> {
    let (sender, receiver) = mpsc::channel::<()>();
    let receiver = Arc::new(Mutex::new(receiver));
    let threads: Vec<_> = std::iter::from_fn(|| {
        let receiver = Arc::clone(&receiver);
        let wait = move || {
            if let Ok(receiver) = receiver.lock() {
                let _ = receiver.recv();
            }
        };
        thread::Builder::new().spawn(wait).ok()
    })
    .collect();
    println!("{}", threads.len());
    // Tutti attendono la chiusura di questo capo.
    drop(sender);
    let is_ok = threads.into_iter().all(|thread| thread.join().is_ok());
    is_ok.then_some(()).ok_or(ErrorKind::Other.into())
}

fn write_long() -> io::Result<()> {
    let data = vec![b'x'; LONG];
    io::stderr().write_all(&data)?;
    io::stdout().write_all(&data)
}

pub(crate) fn check() -> Result {
    let command = |role: &str| {
        let mut command = Command::new(PROGRAM);
        command.arg(role);
        command
    };

    let mut child = command("maiuscole")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    if let Some(mut input) = child.stdin.take() {
        input.write_all("però\nseconda riga\n".as_bytes())?;
    }
    let mut text = String::new();
    if let Some(mut output) = child.stdout.take() {
        output.read_to_string(&mut text)?;
    }
    assert_eq!(text, "PERÒ\nSECONDA RIGA\n");
    assert!(child.wait()?.success());

    // Il nome senza percorso si cerca in PATH. Un argomento può superare un messaggio.
    let long = "z".repeat(3000);
    let output = Command::new("prova")
        .args(["ambiente", "due parole", "", &long])
        .env_clear()
        .env("PATH", "/dati:/programmi")
        .env("NOME", "a=b")
        .current_dir("/")
        .output()?;
    let expected = format!(
        "[\"due parole\", \"\", \"{long}\"]\n/\n\
         [(\"NOME\", \"a=b\"), (\"PATH\", \"/dati:/programmi\")]\ntrue\nErr(PermissionDenied)\n"
    );
    assert_eq!(String::from_utf8(output.stdout)?, expected);

    let output = command("lungo").output()?;
    assert!(output.status.success());
    assert_eq!((output.stdout.len(), output.stderr.len()), (LONG, LONG));

    assert_eq!(command("codice").status()?.code(), Some(37));
    let output = command("panic").output()?;
    assert_eq!(output.status.code(), None);
    let message = String::from_utf8(output.stderr)?;
    assert!(message.contains("panic richiesto dalla prova"), "{message}");

    let mut child = command("attesa").spawn()?;
    assert!(child.try_wait()?.is_none());
    child.kill()?;
    assert!(!child.wait()?.success());

    // L'uscita di un programma è l'ingresso di un altro.
    let mut first = command("codice").stdout(Stdio::piped()).spawn()?;
    let input = first.stdout.take().map_or(Stdio::null(), Stdio::from);
    let second = command("maiuscole").stdin(input).output()?;
    assert!(second.status.success() && second.stdout.is_empty());
    first.wait()?;

    #[cfg(target_os = "nova")]
    check_thread_limit(command("thread"))?;

    let start = |path: &Path| Command::new(path).spawn().map(drop);
    expect(start(Path::new("/dati/assente")), ErrorKind::NotFound);
    expect(start(Path::new("/dati/std.txt")), ErrorKind::InvalidData);
    expect(start(Path::new("/altro")), ErrorKind::PermissionDenied);
    Ok(())
}

#[cfg(target_os = "nova")]
fn check_thread_limit(mut command: Command) -> Result {
    use std::os::nova::CommandExt;

    // Gli stack di 127 thread occupano più della memoria predefinita.
    command.share_memory(64 << 20);
    let mut start = |count, has_many| -> Result<Vec<u8>> {
        let count = std::num::NonZero::new(count).ok_or("limite nullo")?;
        if has_many {
            command.many_threads(count);
        } else {
            command.max_threads(count);
        }
        Ok(command.output()?.stdout)
    };
    // Il primo thread è quello principale.
    assert_eq!(start(3, false)?, b"2\n");
    // Un solo processo ne ha comunque pochi, se chi lo avvia non chiede altro.
    assert_eq!(start(100, false)?, b"31\n");
    assert_eq!(start(100, true)?, b"99\n");
    assert_eq!(start(u32::MAX, true)?, b"127\n");
    Ok(())
}
