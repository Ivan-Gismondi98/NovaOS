//! La voce del supporto di installazione, dove non ci sono file: regole e suoni della lingua sono nel programma.
//!
//! Per il resto è uguale a `nova-voice`. eSpeak NG legge i suoi dati dai file, quindi un thread di questo programma
//! risponde come farebbe il servizio dei file.

#[cfg(target_os = "nova")]
mod launch;
#[cfg(target_os = "nova")]
mod player;
#[cfg(target_os = "nova")]
mod server;
#[cfg(target_os = "nova")]
mod service;

#[cfg(target_os = "nova")]
fn main() {
    service::run::<server::Program>();
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
