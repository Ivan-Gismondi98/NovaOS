//! Programmi avviati da un altro programma.

use std::ffi::c_int;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt, parent_id};
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::time::{Duration, Instant};
use std::{env, process, thread};

pub(crate) fn command(action: &str) -> io::Result<Command> {
    let mut command = Command::new(env::current_exe()?);
    command.arg("figlio").arg(action);
    Ok(command)
}

/// Ciò che fa il nuovo programma.
pub(crate) fn act(arguments: &[String]) -> io::Result<ExitCode> {
    match arguments[0].as_str() {
        "eco" => {
            let mut text = String::new();
            io::stdin().read_to_string(&mut text)?;
            print!(
                "{}{}",
                text.to_uppercase(),
                env::var("AGGIUNTA").unwrap_or_default()
            );
            eprint!("{}", env::current_dir()?.display());
        }
        "rispondi" => {
            let mut line = String::new();
            io::stdin().read_line(&mut line)?;
            print!("{}", line.to_uppercase());
        }
        "terminale" => return crate::console::act(),
        "blocca" => crate::locks::hold()?,
        "scrivi" => println!("riga di un altro programma"),
        "attendi" => {
            println!("pronto");
            thread::sleep(Duration::from_secs(600));
        }
        "numeri" => println!("{} {}", process::id(), parent_id()),
        // Ogni programma ne avvia un altro.
        "catena" => {
            let rest: u8 = arguments[1].parse().unwrap();
            if rest == 0 {
                return Ok(ExitCode::from(40));
            }
            let next = (rest - 1).to_string();
            let status = command("catena")?.arg(next).status()?;
            return Ok(ExitCode::from(status.code().unwrap_or(0) as u8 + 1));
        }
        "sostituisci" => {
            print!("prima, ");
            io::stdout().flush()?;
            return Err(command("scrivi")?.exec());
        }
        _ => return Ok(ExitCode::FAILURE),
    }
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn check() -> io::Result<()> {
    let program = env::current_exe()?;
    let status = |argument: &str| Command::new(&program).arg(argument).status();
    assert_eq!(status("codice")?.code(), Some(7));
    // Fine per segnale: chiesta dal programma, o causata da un accesso vietato.
    assert_eq!(status("interrompi")?.signal(), Some(6));
    assert_eq!(status("accesso")?.signal(), Some(11));

    let mut child = command("eco")?
        .env("AGGIUNTA", "!")
        .current_dir("/programmi")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    input.write_all(&b"ciao ".repeat(10_000))?;
    drop(input);
    let output = child.wait_with_output()?;
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success() && text.ends_with("CIAO !"));
    assert_eq!(
        (text.len(), output.stderr),
        (50_001, b"/programmi".to_vec())
    );

    // L'uscita va in un file già aperto, che continua da dove era.
    let mut file = File::create("figlio.txt")?;
    file.write_all(b"prima\n")?;
    command("scrivi")?
        .stdout(file)
        .stdin(Stdio::null())
        .status()?;
    let expected = "prima\nriga di un altro programma\n";
    assert_eq!(fs::read_to_string("figlio.txt")?, expected);
    fs::remove_file("figlio.txt")?;

    let output = command("sostituisci")?.output()?;
    assert_eq!(output.stdout, b"prima, riga di un altro programma\n");
    let output = command("numeri")?.output()?;
    let numbers = String::from_utf8(output.stdout).unwrap();
    let (number, parent) = numbers.trim().split_once(' ').unwrap();
    assert!(number != process::id().to_string() && parent == process::id().to_string());
    assert_eq!(command("catena")?.arg("2").status()?.code(), Some(42));

    fs::write("script", format!("#!{} codice\n", program.display()))?;
    assert_eq!(Command::new("./script").status()?.code(), Some(7));
    fs::remove_file("script")?;

    check_fork()?;
    check_pair()?;
    check_stop()?;
    let missing = Command::new("/programmi/assente").spawn().unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    let wrong = Command::new("/programmi/testo").spawn().unwrap_err();
    assert_eq!(wrong.raw_os_error(), Some(8));
    println!("Processi provati");
    Ok(())
}

unsafe extern "C" {
    pub(crate) fn fork() -> c_int;
    fn waitpid(process: c_int, status: *mut c_int, options: c_int) -> c_int;
}

/// Un processo con una copia della memoria, che poi non è più in comune.
fn check_fork() -> io::Result<()> {
    let (mut reader, mut writer) = io::pipe()?;
    let mut file = File::create("comune.txt")?;
    file.write_all(b"prima,")?;
    let mut numbers = vec![5_u64; 100_000];
    let start = Instant::now();
    // SAFETY: qui il programma ha un solo thread.
    let child = unsafe { fork() };
    if child == 0 {
        drop(reader);
        // La libreria che legge l'ora è una copia, le funzioni del sistema possono essere altrove.
        assert!(start.elapsed() < Duration::from_mins(1));
        numbers[77_777] += 1;
        let total: u64 = numbers.iter().sum();
        file.write_all(b"dopo").unwrap();
        writeln!(writer, "{total} {}", process::id()).unwrap();
        // Un altro ancora, che esegue un programma.
        let status = Command::new(env::current_exe().unwrap())
            .arg("codice")
            .status()
            .unwrap();
        // SAFETY: come sopra.
        let status = match unsafe { fork() } {
            0 => process::exit(3),
            number => status.code().unwrap_or(0) + wait_for(number) * 10,
        };
        process::exit(status);
    }
    drop(writer);
    assert!(child > 0, "{}", io::Error::last_os_error());
    let mut text = String::new();
    reader.read_to_string(&mut text)?;
    assert_eq!(text, format!("500001 {child}\n"));
    assert_eq!((numbers[77_777], wait_for(child)), (5, 37));
    assert_eq!(fs::read_to_string("comune.txt")?, "prima,dopo");
    fs::remove_file("comune.txt")?;

    // Con una funzione da eseguire prima del programma la libreria standard usa `fork`.
    let mut changed = command("eco")?;
    changed
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: la funzione chiama soltanto il sistema.
    unsafe { changed.pre_exec(|| std::env::set_current_dir("/programmi")) };
    assert_eq!(changed.output()?.stderr, b"/programmi");
    Ok(())
}

/// Due prese collegate, usate nei due versi da processi diversi.
fn check_pair() -> io::Result<()> {
    let (near, far) = UnixStream::pair()?;
    let [mut near, far] = [near, far].map(|stream| File::from(OwnedFd::from(stream)));
    let output = far.try_clone()?;
    let mut child = command("rispondi")?.stdin(far).stdout(output).spawn()?;
    near.write_all(b"presa\n")?;
    let mut text = String::new();
    near.read_to_string(&mut text)?;
    assert_eq!((text.as_str(), child.wait()?.code()), ("PRESA\n", Some(0)));
    Ok(())
}

#[track_caller]
pub(crate) fn wait_for(process: c_int) -> c_int {
    let mut status = 0;
    // SAFETY: scrive solo l'esito.
    let result = unsafe { waitpid(process, &raw mut status, 0) };
    assert_eq!(result, process, "{}", io::Error::last_os_error());
    ExitStatus::from_raw(status).code().unwrap_or(-1)
}

fn check_stop() -> io::Result<()> {
    let start = Instant::now();
    let mut children: Vec<Child> = Vec::new();
    for _ in 0..2 {
        let mut child = command("attendi")?.stdout(Stdio::piped()).spawn()?;
        let mut ready = [0; 6];
        child.stdout.as_mut().unwrap().read_exact(&mut ready)?;
        assert_eq!((&ready, child.try_wait()?), (b"pronto", None));
        children.push(child);
    }
    for child in &mut children {
        child.kill()?;
        assert_eq!(child.wait()?.signal(), Some(9));
    }
    assert!(start.elapsed() < Duration::from_secs(60));
    Ok(())
}
