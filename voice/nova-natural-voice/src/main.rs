//! Riceve frasi sull'ingresso e risponde con i campioni sull'uscita. Argomenti: cartella dei dati e numero di thread.

use std::env;
use std::error::Error;
use std::fmt::Display;
use std::io;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Instant;

#[cfg(target_os = "nova")]
use nova_getrandom as _;
use nova_natural_voice::{Voice, integer};
use nova_voice_protocol::{Phrase, RATE, Reply};

/// Frase preparata all'avvio e mai detta: misura la velocità e porta in memoria tutto il modello.
const TRIAL: &str = "Prova della voce.";
/// Parti che ne bastano, di 80 ms ciascuna.
const TRIAL_PARTS: usize = 6;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            note(&error);
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = env::args_os().skip(1);
    let folder = PathBuf::from(arguments.next().ok_or("manca la cartella dei dati")?);
    let threads = arguments
        .next()
        .and_then(|text| text.to_str()?.parse().ok());
    xn::set_num_threads(threads.unwrap_or(1));

    let voice = Voice::open(&folder)?;
    let mut output = io::stdout().lock();
    Reply::Ready(speed(&voice)?).write(&mut output)?;

    let (sender, phrases) = mpsc::channel();
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        // Alla fine dell'ingresso `sender` si chiude, e il programma termina.
        while let Ok(Some(phrase)) = Phrase::read(&mut input) {
            if sender.send(phrase).is_err() {
                break;
            }
        }
    });

    let mut next = phrases.recv().ok();
    while let Some(phrase) = next.take() {
        // Vale solo l'ultima frase arrivata.
        let phrase = phrases.try_iter().last().unwrap_or(phrase);
        next = say(&voice, &phrase, &phrases, &mut output)?;
        if next.is_none() {
            next = phrases.recv().ok();
        }
    }
    Ok(())
}

/// Dice una frase. Restituisce quella che l'ha interrotta.
fn say(
    voice: &Voice,
    phrase: &Phrase,
    phrases: &Receiver<Phrase>,
    output: &mut impl io::Write,
) -> Result<Option<Phrase>, Box<dyn Error>> {
    let mut newer = None;
    let mut written = Ok(());
    let result = voice.say(&phrase.text, |samples| {
        match phrases.try_recv() {
            Ok(phrase) => {
                newer = Some(phrase);
                return ControlFlow::Break(());
            }
            // Chi ascoltava non c'è più.
            Err(TryRecvError::Disconnected) => return ControlFlow::Break(()),
            Err(TryRecvError::Empty) => {}
        }
        let samples = samples.iter().copied().map(integer).collect();
        written = Reply::Samples(phrase.number, samples).write(output);
        match written {
            Ok(()) => ControlFlow::Continue(()),
            Err(_) => ControlFlow::Break(()),
        }
    });
    written?;
    // Una frase che il modello non sa dire non ferma le successive.
    if let Err(error) = result {
        note(&error);
    }
    if newer.is_none() {
        Reply::End(phrase.number).write(output)?;
    }
    Ok(newer)
}

/// Scrive un errore nel registro del kernel. I messaggi non contengono la frase.
fn note(error: &dyn Display) {
    #[cfg(target_os = "nova")]
    let _ = nova_rt::log_format(format_args!("Voce naturale: {error}"));
    #[cfg(not(target_os = "nova"))]
    eprintln!("Voce naturale: {error}");
}

/// Centesimi di secondo di voce preparati in un secondo.
fn speed(voice: &Voice) -> Result<u32, Box<dyn Error>> {
    let (mut samples, mut parts) = (0, 0);
    let start = Instant::now();
    let _ = voice.say(TRIAL, |part| {
        samples += part.len();
        parts += 1;
        if parts == TRIAL_PARTS {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;
    let seconds = samples as f32 / RATE as f32;
    Ok((100.0 * seconds / start.elapsed().as_secs_f32().max(0.001)) as u32)
}
