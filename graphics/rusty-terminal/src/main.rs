//! RustyTerminal: `/programmi/compatibilita/terminale`, avviato dal gestore delle applicazioni al posto di
//! un'applicazione che si usa da un terminale.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    rusty_terminal::run()
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
