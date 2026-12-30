//! Assistente di installazione: modulo `assistente` del supporto, avviato da `nova-rescue`.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    nova_setup::run(&nova_setup::Options {
        portable: false,
        recovery_key: nova_setup::new_recovery_key,
    })
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
