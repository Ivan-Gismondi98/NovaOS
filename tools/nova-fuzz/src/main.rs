//! Prove con dati alterati: parte da dati validi, li modifica a caso e cerca quelli che interrompono il codice, lo
//! bloccano o gli fanno occupare troppa memoria. Si avvia con `cargo nova fuzz`.

mod coverage;
mod engine;
mod memory;
mod targets;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::thread;
use std::time::Duration;

use engine::{Limit, STUCK_CODE};
use targets::Target;

const USAGE: &str = "uso: nova-fuzz <cartella> <secondi> <seme> [bersaglio...]
     nova-fuzz ripeti <bersaglio> <file>";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match arguments[..] {
        ["ripeti", name, file] => find(name).and_then(|target| repeat(target, Path::new(file))),
        ["uno", folder, seconds, seed, name] => numbers(seconds, seed)
            .and_then(|(time, seed)| run_one(find(name)?, Path::new(folder), time, seed)),
        [folder, seconds, seed, ref names @ ..] => numbers(seconds, seed)
            .and_then(|(time, seed)| run_all(Path::new(folder), time, seed, names)),
        _ => Err(io::Error::other(USAGE)),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("errore: {error}");
            ExitCode::from(2)
        }
    }
}

fn numbers(seconds: &str, seed: &str) -> io::Result<(Duration, u64)> {
    let wrong = |_| io::Error::other(USAGE);
    let seconds = seconds.parse().map_err(wrong)?;
    Ok((Duration::from_secs(seconds), seed.parse().map_err(wrong)?))
}

fn find(name: &str) -> io::Result<&'static Target> {
    let target = targets::all().find(|target| target.name == name);
    target.ok_or_else(|| {
        let names: Vec<_> = targets::all().map(|target| target.name).collect();
        io::Error::other(format!(
            "bersaglio sconosciuto: {name}. Esistono: {}",
            names.join(", ")
        ))
    })
}

/// Esegue una sola prova, mostrando l'errore come farebbe il programma vero.
fn repeat(target: &Target, file: &Path) -> io::Result<bool> {
    (target.run)(&fs::read(file)?);
    println!("Nessun errore");
    Ok(true)
}

/// Prova un bersaglio in questo processo.
fn run_one(target: &Target, folder: &Path, time: Duration, seed: u64) -> io::Result<bool> {
    engine::record_panics();
    let outcome = engine::run(target, Limit::Time(time), seed, Some(folder))?;
    println!(
        "{}: {} prove, {} tratti di codice, {} dati conservati, {} errori",
        target.name,
        outcome.runs,
        outcome.reached,
        outcome.kept,
        outcome.failures.len()
    );
    for (failure, path) in engine::save(folder, &outcome.failures)? {
        println!("  {failure}\n    {}", path.display());
    }
    Ok(outcome.failures.is_empty())
}

/// Prova i bersagli, ognuno in un processo: chi esaurisce lo stack o la memoria non ferma gli altri.
fn run_all(folder: &Path, time: Duration, seed: u64, names: &[&str]) -> io::Result<bool> {
    let mut waiting: Vec<&Target> = if names.is_empty() {
        targets::all().collect()
    } else {
        names
            .iter()
            .map(|name| find(name))
            .collect::<Result<_, _>>()?
    };
    waiting.reverse();
    let together = thread::available_parallelism().map_or(1, usize::from);
    let mut running: Vec<(&Target, PathBuf, Child)> = Vec::new();
    let mut is_clean = true;
    while !waiting.is_empty() || !running.is_empty() {
        while running.len() < together
            && let Some(target) = waiting.pop()
        {
            let folder = folder.join(target.name);
            fs::create_dir_all(&folder)?;
            let child = Command::new(std::env::current_exe()?)
                .arg("uno")
                .arg(&folder)
                .args([time.as_secs().to_string(), seed.to_string()])
                .arg(target.name)
                .stdout(Stdio::inherit())
                .spawn()?;
            running.push((target, folder, child));
        }
        thread::sleep(Duration::from_millis(100));
        let mut index = 0;
        while index < running.len() {
            let Some(status) = running[index].2.try_wait()? else {
                index += 1;
                continue;
            };
            let (target, folder, _) = running.swap_remove(index);
            is_clean &= status.success();
            // Uno e due sono errori già descritti.
            let problem = match status.code() {
                Some(0..=2) => continue,
                Some(STUCK_CODE) => "si è bloccato".into(),
                _ => format!("è terminato di colpo ({status})"),
            };
            let path = folder.join("interruzione");
            fs::write(&path, engine::interrupted(&folder)?)?;
            println!("{}: {problem}\n    {}", target.name, path.display());
        }
    }
    Ok(is_clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Poche prove per ogni bersaglio, sempre le stesse: quelle lunghe si fanno con `cargo nova fuzz`.
    #[test]
    fn altered_data_never_stops_the_code() {
        engine::record_panics();
        let results: Vec<_> = thread::scope(|scope| {
            let threads: Vec<_> = targets::all()
                .map(|target| {
                    scope.spawn(|| (target.name, engine::run(target, Limit::Count(300), 1, None)))
                })
                .collect();
            threads
                .into_iter()
                .filter_map(|thread| thread.join().ok())
                .collect()
        });
        assert_eq!(results.len(), targets::all().count());
        let failures: Vec<_> = results
            .into_iter()
            .flat_map(|(name, outcome)| match outcome {
                Ok(outcome) => outcome
                    .failures
                    .into_keys()
                    .map(|failure| format!("{name}: {failure}"))
                    .collect(),
                Err(error) => vec![format!("{name}: {error}")],
            })
            .collect();
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// Un errore vero si trova, con i dati che lo causano.
    #[test]
    fn errors_are_found() -> io::Result<()> {
        const BROKEN: Target = Target {
            name: "errato",
            seeds: || vec![vec![0; 8]],
            run: |data| assert!(data.first() != Some(&0xff), "difetto"),
            is_fixed: false,
        };
        engine::record_panics();
        let outcome = engine::run(&BROKEN, Limit::Count(20_000), 1, None)?;
        assert!(
            outcome
                .failures
                .values()
                .any(|data| data.first() == Some(&0xff))
        );
        Ok(())
    }

    /// Dati che in passato interrompevano il codice.
    #[test]
    fn past_errors_do_not_return() -> io::Result<()> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("errori-passati");
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            let name = path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            // `nome.numero`: il bersaglio e l'ordine di scoperta.
            let target = find(name.split('.').next().unwrap_or_default())?;
            (target.run)(&fs::read(&path)?);
        }
        Ok(())
    }
}
