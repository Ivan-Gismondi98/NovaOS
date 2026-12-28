//! Scrive i campioni di una frase come li riceve il servizio audio, con un solo canale e senza intestazione. Serve allo
//! scenario `voce`, e ad ascoltare la voce su Linux: `ffplay -f s16le -ar 48000 -i <file>`.

use std::path::Path;
use std::{env, fs, process};

use nova_voice::sound::{Converter, SOURCE_RATE};
use nova_voice::speech::Speech;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [data, output, phrase] = arguments.as_slice() else {
        eprintln!("Uso: frase <cartella dei dati> <file> <frase>");
        process::exit(2);
    };
    let samples = Speech::open(Path::new(data))?.say(phrase)?;
    let converter = Converter::new(SOURCE_RATE);
    let converted: Vec<u8> = (0..converter.length(samples.len()))
        .flat_map(|index| converter.sample(&samples, index).to_le_bytes())
        .collect();
    Ok(fs::write(output, converted)?)
}
