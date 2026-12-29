//! Programma che traduce i nomi con un server cifrato.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    let manager = std::os::nova::take_service("gestore").unwrap_or_default();
    nova_service::run::<nova_encrypted_names::service::Translator>(manager)
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
