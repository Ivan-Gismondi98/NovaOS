//! Scrive i campioni di una frase come li invia il programma, senza intestazione, e quanto tempo richiedono. Serve allo
//! scenario `voce-naturale`, e ad ascoltare la voce su Linux: `ffplay -f s16le -ar 24000 -i <file>`.

use std::ops::ControlFlow;
use std::path::Path;
use std::time::Instant;
use std::{env, fs, process};

use nova_natural_voice::{Voice, integer};
use nova_voice_protocol::RATE;

/// Quanti ne chiede `voice/nova-voice/src/launch.rs`.
const THREADS: usize = 2;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [data, phrase, output] = arguments.as_slice() else {
        eprintln!("Uso: frase <cartella dei dati> <frase> <file>");
        process::exit(2);
    };
    xn::set_num_threads(THREADS);
    let voice = Voice::open(Path::new(data))?;
    let start = Instant::now();
    let mut first = None;
    let mut samples = Vec::new();
    let _ = voice.say(phrase, |part| {
        first.get_or_insert_with(|| start.elapsed());
        samples.extend(part.iter().copied().map(integer));
        ControlFlow::Continue(())
    })?;
    println!(
        "Primi campioni dopo {} ms, tutti dopo {} ms, per {} ms di voce",
        first.unwrap_or_default().as_millis(),
        start.elapsed().as_millis(),
        samples.len() * 1000 / RATE
    );
    let bytes: Vec<u8> = samples.into_iter().flat_map(i16::to_le_bytes).collect();
    Ok(fs::write(output, bytes)?)
}
