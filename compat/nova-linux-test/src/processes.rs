//! Programmi avviati da un altro programma.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt, parent_id};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};
use std::{env, process, thread};

fn command(action: &str) -> io::Result<Command> {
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

    check_stop()?;
    let missing = Command::new("/programmi/assente").spawn().unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    let wrong = Command::new("/programmi/testo").spawn().unwrap_err();
    assert_eq!(wrong.raw_os_error(), Some(8));
    println!("Processi provati");
    Ok(())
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
