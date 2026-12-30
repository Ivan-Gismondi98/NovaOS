//! Fa alcune domande a un modello su questo computer, e misura tempi e memoria: `domanda <cartella> <domanda>…`.
//! La variabile `CONTESTO` indica un file con ciò che il modello deve sapere.

use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufReader, Write};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::time::Instant;

use nova_model_runner::{Model, Words, answer};

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args_os().skip(1);
    let folder = PathBuf::from(arguments.next().ok_or("manca la cartella del modello")?);
    let start = Instant::now();
    let words = Words::open(&folder.join("vocabolario.json"))?;
    let mut file = BufReader::new(File::open(folder.join("modello.gguf"))?);
    let model = Model::read(&mut file)?;
    println!("Caricato in {:.1} s", start.elapsed().as_secs_f32());
    let context = std::env::var_os("CONTESTO").map(fs::read_to_string);
    let context = context.transpose()?.unwrap_or_default();
    for question in arguments {
        let question = question.into_string().map_err(|_| "domanda non valida")?;
        println!("\n> {question}");
        let (start, mut first, mut count) = (Instant::now(), None, 0);
        let ending = answer(&model, &words, &question, &context, |part| {
            first.get_or_insert_with(|| start.elapsed());
            count += 1;
            print!("{part}");
            let _ = io::stdout().flush();
            ControlFlow::Continue(())
        })?;
        let first = first.unwrap_or_default();
        let speed = (count - 1) as f32 / (start.elapsed() - first).as_secs_f32();
        let first = first.as_secs_f32();
        println!(
            "\n[{ending:?}: {count} parti, la prima dopo {first:.1} s, {speed:.1} al secondo]"
        );
    }
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in status.lines().filter(|line| line.starts_with("VmHWM")) {
        println!("{line}");
    }
    Ok(())
}
