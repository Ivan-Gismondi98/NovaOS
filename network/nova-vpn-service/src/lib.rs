//! Servizio della VPN: conserva le configurazioni tra i segreti dell'utente, cifra ciò che riceve dal servizio di rete e lo scambia con il
//! server. Non si collega mai da solo: lo fa quando un programma lo chiede con `nova-vpn-client`.
//!
//! Il servizio di rete ferma il traffico destinato alla VPN finché questo non chiede di lasciarlo passare. Se questo
//! programma si interrompe, o il server non risponde, nulla passa altrove.

#![cfg(target_os = "nova")]
#![forbid(unsafe_code)]

mod link;
mod service;
mod store;

pub use service::Vpn;

/// Canale del gestore dei servizi, con il nome che gli dà la libreria standard.
#[must_use]
pub fn manager() -> u64 {
    std::os::nova::take_service("gestore").unwrap_or_default()
}
