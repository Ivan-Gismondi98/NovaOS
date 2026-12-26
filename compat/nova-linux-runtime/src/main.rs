//! Esegue un programma per Linux x86-64 in questo stesso processo e ne traduce le chiamate.
//!
//! Si avvia con [`nova_rt::process::Launch::can_place`]. Il primo argomento è il proprio nome, il secondo il
//! percorso del programma; gli altri passano al programma, che riceve anche le stesse variabili. Un errore
//! nella traduzione danneggia solo questo processo, che possiede soltanto ciò che gli è stato consegnato.

#![no_std]
#![no_main]

extern crate alloc;

mod calls;
mod load;
mod memory;
mod startup;
mod streams;

use core::arch::naked_asm;

use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle};
use nova_rt::log_format;

use calls::Linux;
use load::Refusal;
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

extern "C" fn start(_: u64, _: u64, channel: u64) -> ! {
    let Some(channel) = Handle::from_raw(channel).map(Channel) else {
        panic!("dati di avvio assenti");
    };
    let Some(environment) = Environment::receive(&channel) else {
        panic!("dati di avvio errati");
    };
    drop(channel);
    match load::load(environment) {
        Ok((linux, start)) => Linux::run(linux, start),
        Err((refusal, streams)) => {
            let _ = log_format(format_args!("Programma Linux non avviato: {refusal:?}"));
            streams.report(refusal.text());
            nova_rt::exit(match refusal {
                Refusal::NotFound => NOT_FOUND,
                _ => NOT_EXECUTABLE,
            })
        }
    }
}
