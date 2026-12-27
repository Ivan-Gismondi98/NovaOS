//! Accesso e sblocco dello schermo: `/programmi/accesso`, avviato dal programma iniziale.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    nova_login::run(&nova_login::Options {
        portable: false,
        asked: |_| {},
    })
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
