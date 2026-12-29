//! La shell usata dal vivo: legge una riga, la esegue e ricomincia.

use std::io::{self, Write};
use std::path::Path;

use brush_core::{Shell, SourceInfo};
use nova_line_editor::{Editor, Event};

use crate::Extensions;
use crate::completion::{complete, is_incomplete};
use crate::history;
use crate::terminal::{Input, Session};

/// Cartella corrente in verde, poi `$`. Come chiede la decisione 0251, `rm` scritto a mano domanda conferma prima di
/// eliminare una cartella o più di tre file; negli script no.
const SETUP: &str = r"PS1='\[\e[32m\]\w\[\e[0m\] \$ '; alias rm='rm -I'";
/// Nella cartella che ha solo questa applicazione.
const HISTORY: &str = "/dati/cronologia";
/// Proposte mostrate insieme.
const MAX_PROPOSALS: usize = 100;
/// Codice di un comando interrotto da Ctrl+C.
const INTERRUPTED: u8 = 130;
/// Codice quando la finestra si chiude.
const CLOSED: u8 = 129;

enum Line {
    Entered(String),
    Interrupted,
    End,
    Closed,
}

pub(crate) async fn run(
    shell: &mut Shell<Extensions>,
    session: &'static Session,
) -> Result<u8, brush_core::Error> {
    let source = SourceInfo::from("terminale");
    let params = shell.default_exec_params();
    let _ = shell.run_string(SETUP, &source, &params).await?;
    let lines = history::read(Path::new(HISTORY));
    for line in &lines {
        shell.add_to_history(line)?;
    }
    let mut editor = Editor::new(session.columns(), lines);
    let mut follows_output = false;
    loop {
        shell.check_for_completed_jobs()?;
        session.edit();
        editor.resize(session.columns());
        editor.start(&shell.compose_prompt().await?, follows_output);
        let line = match read(shell, session, &mut editor).await? {
            Line::Entered(line) => line,
            Line::Interrupted => {
                shell.set_last_exit_status(INTERRUPTED);
                follows_output = false;
                continue;
            }
            Line::End => return Ok(0),
            Line::Closed => return Ok(CLOSED),
        };
        if editor.remember(&line) {
            // Un disco pieno non deve impedire di usare la shell, per esempio per liberarlo.
            if let Err(error) = history::save(Path::new(HISTORY), &line) {
                eprintln!("brush: cronologia: {error}");
            }
            shell.add_to_history(&line)?;
        }
        session.run();
        let params = shell.default_exec_params();
        let is_goodbye = line.trim() == "exit";
        let result = shell.run_string(line, &source, &params).await?;
        io::stdout().flush()?;
        follows_output = true;
        if result.is_exit() {
            // Chi chiude così non si aspetta un errore, anche se l'ultimo comando non è riuscito.
            let code = result.exit_code.into();
            return Ok(if is_goodbye { 0 } else { code });
        }
    }
}

/// Legge una riga completa.
async fn read(
    shell: &mut Shell<Extensions>,
    session: &'static Session,
    editor: &mut Editor,
) -> Result<Line, brush_core::Error> {
    // Il primo Tab completa, il secondo mostra le proposte.
    let mut proposals = Vec::new();
    loop {
        show(editor)?;
        // In un altro thread: intanto i comandi in secondo piano vanno avanti.
        let input = tokio::task::spawn_blocking(|| session.input()).await;
        let keys = match input.unwrap_or(Input::Closed) {
            Input::Keys(keys) => keys,
            Input::Resized => {
                editor.resize(session.columns());
                continue;
            }
            Input::Closed => return Ok(Line::Closed),
        };
        let mut keys = keys.into_iter();
        while let Some(key) = keys.next() {
            let event = editor.feed(key);
            if event != Some(Event::Complete) && event.is_some() {
                proposals.clear();
            }
            let line = match event {
                None => continue,
                Some(Event::Enter) if is_incomplete(shell, &editor.line().0) => {
                    editor.continue_line();
                    continue;
                }
                Some(Event::Enter) => Line::Entered(editor.accept()),
                Some(Event::Interrupted) => Line::Interrupted,
                Some(Event::End) => {
                    show(editor)?;
                    println!("exit");
                    Line::End
                }
                Some(Event::Complete) => {
                    if proposals.is_empty() {
                        proposals = complete(shell, editor).await?;
                    } else {
                        let names = proposals.iter().take(MAX_PROPOSALS);
                        editor.propose(names.map(String::as_str));
                        proposals.clear();
                    }
                    continue;
                }
            };
            show(editor)?;
            session.keep(keys.collect());
            return Ok(line);
        }
    }
}

fn show(editor: &mut Editor) -> io::Result<()> {
    let mut output = io::stdout().lock();
    output.write_all(editor.take_output().as_bytes())?;
    output.flush()
}
