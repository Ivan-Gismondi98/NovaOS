//! Esegue un programma per Linux x86-64 in questo stesso processo e ne traduce le chiamate.
//!
//! Si avvia con [`nova_rt::process::Launch::can_place`]. Il primo argomento è il proprio percorso, il secondo
//! quello del programma; seguono gli argomenti del programma, compreso il primo, che di solito ne ripete il
//! nome. Il programma riceve anche le stesse variabili. Un errore nella traduzione danneggia solo questo
//! processo, che possiede soltanto ciò che gli è stato consegnato.

#![no_std]
#![no_main]

extern crate alloc;

mod calls;
mod clocks;
mod consoles;
mod dialogs;
mod files;
mod link;
mod load;
mod local;
mod memory;
mod polls;
mod portal;
mod processes;
mod pulse;
mod shared;
mod sockets;
mod sound;
mod startup;
mod threads;
mod timers;
mod watches;
mod wayland;

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::arch::naked_asm;

use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle};
use nova_rt::log_format;
use nova_terminal_client::Terminal;

use calls::Linux;
use files::{Files, Services};
use load::Refusal;
use nova_linux_signals::{FIRST, Link};
use processes::{Birth, Processes};
use startup::Environment;

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Codici di uscita usati anche dalle shell: programma non eseguibile o non trovato.
const NOT_EXECUTABLE: u32 = 126;
const NOT_FOUND: u32 = 127;

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

/// `number` e `parent` sono i numeri dei processi, se lo avvia un altro programma per Linux.
extern "C" fn start(number: u64, parent: u64, channel: u64) -> ! {
    let Some(channel) = Handle::from_raw(channel).map(Channel) else {
        panic!("dati di avvio assenti");
    };
    let Some(environment) = Environment::receive(&channel) else {
        panic!("dati di avvio errati");
    };
    drop(channel);
    let Environment {
        arguments,
        mut variables,
        folders,
        directory,
        inherited,
        state,
        signals,
        network,
        audio,
        display,
        terminal,
        shared,
        streams,
        chooser,
        console,
        translator: program,
    } = environment;
    if let Some(channel) = console {
        consoles::run(channel, streams);
    }
    // Prima che questo processo crei le proprie.
    let state = (!state.is_empty()).then(|| match shared::close_copied(&state) {
        Some(state) => state,
        None => panic!("stato del programma errato"),
    });
    // Senza un terminale il programma può comunque funzionare.
    let terminal = terminal.and_then(|channel| Terminal::connect(channel).ok());
    let terminal = terminal.map(Rc::new);
    if display.is_some() {
        variables.extend(wayland::variables());
    }
    if audio.is_some() {
        variables.push(pulse::VARIABLE.as_bytes().to_vec());
    }
    let services = Services {
        network,
        audio: audio.map(Rc::new),
        display: display.map(Rc::new),
        shared: shared.and_then(|memory| memory.map(true).ok()).map(Rc::new),
        windowed: wayland::Windowed::default(),
    };
    let Ok(mut files) = Files::new(folders, &directory, streams, services, terminal.clone()) else {
        panic!("cartelle non utilizzabili");
    };
    if files.document_door().is_some() {
        variables.push(portal::VARIABLE.as_bytes().to_vec());
    }
    let birth = Birth::decode(number);
    files.sends_content = birth.sends_content;
    // Un processo isolato non riceve il terminale.
    if files.inherit(inherited, birth.room != 0).is_none() {
        panic!("file ereditati errati");
    }
    if birth.is_detached {
        files.detach();
    }
    let mut arguments = arguments.into_iter();
    let translator = arguments.next().unwrap_or_default();
    let path = arguments.next().unwrap_or_default();
    if let Some(chooser) = chooser {
        let arguments: Vec<_> = arguments.collect();
        dialogs::run(chooser, &arguments, &mut files);
    }
    let (number, parent) = match birth.number {
        0 => (FIRST, processes::OUTSIDE),
        number => (number, parent),
    };
    let mut processes = Processes::new(number, parent, translator, terminal);
    processes.translator = program;
    processes.set_room(birth.room);
    if !signals.is_empty() {
        let Some(link) = signals.try_into().ok().and_then(Link::receive) else {
            panic!("collegamento per i segnali errato");
        };
        processes.connect(link);
    }
    if let Some(state) = state {
        files.set_program(&path);
        Linux::resume(state, files, processes);
    }
    let result = load::examine(&mut files, path, arguments.collect())
        .and_then(|image| image.load(&variables, &mut files));
    match result {
        Ok((memory, entry)) => Linux::new(memory, files, processes).run(entry),
        Err(refusal) => {
            let _ = log_format(format_args!("Programma Linux non avviato: {refusal:?}"));
            files.report(refusal.text());
            nova_rt::exit(match refusal {
                Refusal::NotFound => NOT_FOUND,
                _ => NOT_EXECUTABLE,
            })
        }
    }
}
