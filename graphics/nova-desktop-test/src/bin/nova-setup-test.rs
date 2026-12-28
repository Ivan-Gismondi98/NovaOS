//! Il vero assistente di installazione, con il disegno uguale su ogni processore.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    nova_setup::run(&nova_setup::Options { portable: true })
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
