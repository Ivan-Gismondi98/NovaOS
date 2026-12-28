//! Programma del servizio della VPN.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    nova_service::run::<nova_vpn_service::Vpn>(nova_vpn_service::manager())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
