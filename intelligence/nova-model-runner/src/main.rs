//! Riceve domande sull'ingresso e risponde sull'uscita. Argomenti: cartella del modello e byte di memoria necessari.
//!
//! Appena il modello è in memoria il programma rinuncia per sempre a file, rete e altri programmi: le risposte nascono
//! da dati scritti da altri, e non devono poter fare nulla oltre a essere lette.

use std::env;
use std::error::Error;
use std::fmt::Display;
use std::fs::File;
use std::io::{self, BufReader};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[cfg(target_os = "nova")]
use nova_getrandom as _;
use nova_intelligence_protocol::engine::{Ending, Question, Reason, Reply};
use nova_model_runner::{Model, Words, answer};

const MODEL: &str = "modello.gguf";
const VOCABULARY: &str = "vocabolario.json";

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
    let folder = PathBuf::from(arguments.next().ok_or("manca la cartella del modello")?);
    let needed = arguments
        .next()
        .and_then(|text| text.to_str()?.parse().ok());

    let (sender, questions) = mpsc::channel();
    // Prima del modello: chi ha avviato il programma può chiudersi in qualsiasi momento.
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some(question)) = Question::read(&mut input) {
            if sender.send(question).is_err() {
                break;
            }
        }
        // Nessuno attende più la risposta: non si finisce il calcolo in corso.
        process::exit(0);
    });

    let mut output = io::stdout().lock();
    if !has_memory(needed.ok_or("manca la memoria necessaria")?) {
        Reply::Refused(Reason::Memory).write(&mut output)?;
        return Err("memoria insufficiente".into());
    }
    let (model, words) = match load(&folder) {
        Ok(loaded) => loaded,
        Err(error) => {
            Reply::Refused(Reason::Model).write(&mut output)?;
            return Err(error);
        }
    };
    if let Err(error) = isolate(&folder) {
        Reply::Refused(Reason::Isolation).write(&mut output)?;
        return Err(error);
    }
    Reply::Ready.write(&mut output)?;

    let mut next = questions.recv().ok();
    while let Some(question) = next.take() {
        // Vale solo l'ultima domanda arrivata.
        let question = questions.try_iter().last().unwrap_or(question);
        next = reply(&model, &words, &question, &questions, &mut output)?;
        if next.is_none() {
            next = questions.recv().ok();
        }
    }
    Ok(())
}

fn load(folder: &Path) -> Result<(Model, Words), Box<dyn Error>> {
    let words = Words::open(&folder.join(VOCABULARY))?;
    let mut file = BufReader::new(File::open(folder.join(MODEL))?);
    Ok((Model::read(&mut file)?, words))
}

/// Risponde a una domanda. Restituisce quella che l'ha interrotta.
fn reply(
    model: &Model,
    words: &Words,
    question: &Question,
    questions: &Receiver<Question>,
    output: &mut impl io::Write,
) -> Result<Option<Question>, Box<dyn Error>> {
    let number = question.number;
    if question.text.is_empty() {
        return Ok(None);
    }
    let mut newer = None;
    let mut written = Ok(());
    let result = answer(model, words, &question.text, &question.context, |part| {
        if let Ok(question) = questions.try_recv() {
            newer = Some(question);
            return ControlFlow::Break(());
        }
        if !part.is_empty() {
            written = Reply::Part(number, part.into()).write(output);
        }
        match written {
            Ok(()) => ControlFlow::Continue(()),
            Err(_) => ControlFlow::Break(()),
        }
    });
    written?;
    // Una domanda a cui il modello non sa rispondere non ferma le successive.
    let ending = result.unwrap_or_else(|error| {
        note(&error);
        Ending::Failed
    });
    Reply::End(number, ending).write(output)?;
    Ok(newer)
}

/// Vero se la memoria concessa è tutta quella chiesta: se manca, il sistema ne concede meno senza dirlo.
#[cfg(target_os = "nova")]
fn has_memory(needed: u64) -> bool {
    const PAGE: u64 = 4096;
    nova_rt::process::own_usage().is_ok_and(|usage| usage.limit >= needed / PAGE)
}

#[cfg(not(target_os = "nova"))]
fn has_memory(_needed: u64) -> bool {
    true
}

/// Rinuncia a ogni permesso, e controlla di non averne più: senza questa certezza non si risponde.
#[cfg(target_os = "nova")]
fn isolate(folder: &Path) -> Result<(), Box<dyn Error>> {
    use std::net::{Ipv4Addr, TcpStream, UdpSocket};

    nova_rt::process::confine().map_err(|error| format!("recinto: {error:?}"))?;
    let place = (Ipv4Addr::LOCALHOST, 0);
    if File::open(folder.join(VOCABULARY)).is_ok()
        || File::create(folder.join("prova")).is_ok()
        || UdpSocket::bind(place).is_ok()
        || TcpStream::connect((Ipv4Addr::LOCALHOST, 80)).is_ok()
        || process::Command::new(env::current_exe().unwrap_or_default())
            .spawn()
            .is_ok()
    {
        return Err("il recinto non è chiuso".into());
    }
    note(&"file, rete e altri programmi negati");
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn isolate(_folder: &Path) -> Result<(), Box<dyn Error>> {
    Ok(())
}

/// Scrive nel registro del kernel. I messaggi non contengono domande né risposte.
fn note(error: &dyn Display) {
    #[cfg(target_os = "nova")]
    let _ = nova_rt::log_format(format_args!("Modello linguistico: {error}"));
    #[cfg(not(target_os = "nova"))]
    eprintln!("Modello linguistico: {error}");
}
