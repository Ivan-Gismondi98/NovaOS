//! Servizio Wi-Fi: unico programma che usa la radio e conosce la password della rete.
//!
//! Le regole del Wi-Fi sono in `nova-wifi`; qui si collegano la radio, il servizio di rete e le richieste dei programmi.
//! Al servizio di rete appare una scheda con il cavo collegato quando lo è la rete.
//!
//! Una rete si usa solo se qualcuno l'ha scelta. Quando accetta la password, questa si conserva tra i segreti
//! dell'utente, e dal suo prossimo accesso il collegamento è automatico. Alle reti aperte non lo è mai.

#![cfg(target_os = "nova")]
#![forbid(unsafe_code)]

mod memory;
mod outlet;
mod radio;
mod service;

pub use service::Service;

/// Canale del gestore dei servizi, con il nome che gli dà la libreria standard.
#[must_use]
pub fn manager() -> u64 {
    std::os::nova::take_service("gestore").unwrap_or_default()
}
