//! Programma che chiede data e ora ai server scelti da un amministratore.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    let manager = std::os::nova::take_service("gestore").unwrap_or_default();
    nova_service::run::<nova_network_time::service::Follower>(manager)
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
