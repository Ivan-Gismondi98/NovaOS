//! Programma del servizio Wi-Fi.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    nova_service::run::<nova_wifi_service::Service>(nova_wifi_service::manager())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
