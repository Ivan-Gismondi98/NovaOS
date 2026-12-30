//! Il vero assistente di installazione, con il disegno uguale su ogni processore.

#![forbid(unsafe_code)]

/// La stessa di `scrivania/setup.rs` e di `tools/nova-dev`: la prova deve riscriverla.
#[cfg(target_os = "nova")]
const RECOVERY: &str = "7KQ2-M9XV-4TBD-R8HN-C3WF-6JYP-5GSZ";

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    nova_setup::run(&nova_setup::Options {
        portable: true,
        recovery_key: || Some(String::from(RECOVERY).into()),
    })
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
