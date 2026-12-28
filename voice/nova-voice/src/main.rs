//! Voce italiana del lettore dello schermo.
//!
//! È il servizio `lettore`. Riceve dal servizio grafico, tramite `nova_screen_reader`, la frase da dire e la invia al
//! servizio audio. Legge solo la propria cartella, con le regole e i suoni della lingua: non vede finestre, tasti o altri
//! file. Senza audio resta muto e il computer funziona lo stesso.

#[cfg(target_os = "nova")]
mod launch;
#[cfg(target_os = "nova")]
mod player;
#[cfg(target_os = "nova")]
mod service;

#[cfg(target_os = "nova")]
fn main() {
    service::run::<service::Volume>();
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
