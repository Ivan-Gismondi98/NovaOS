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
mod files;
mod load;
mod memory;
mod processes;
mod startup;

use core::arch::naked_asm;

use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle};
use nova_rt::log_format;

use calls::Linux;
use files::Files;
use load::Refusal;
use processes::Processes;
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
        variables,
        folders,
        directory,
        inherited,
        streams,
    } = environment;
    let Ok(mut files) = Files::new(folders, &directory, streams) else {
        panic!("cartelle non utilizzabili");
    };
    if files.inherit(inherited).is_none() {
        panic!("file ereditati errati");
    }
    let mut arguments = arguments.into_iter();
    let translator = arguments.next().unwrap_or_default();
    let path = arguments.next().unwrap_or_default();
    let (number, parent) = match number {
        0 => (processes::FIRST, 1),
        _ => (number, parent),
    };
    let processes = Processes::new(number, parent, translator);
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
