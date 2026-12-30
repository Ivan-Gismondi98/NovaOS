//! Reti Wi-Fi: ricerca, collegamento e cifratura WPA2 e WPA3. Vedere docs/network/wifi.md.
//!
//! Non usa una scheda: riceve e restituisce messaggi radio, senza la somma di controllo finale, che
//! spetta al chiamante trasmettere. Tutto ciò che arriva si considera scritto da un estraneo.

mod cipher;
mod elements;
mod frame;
mod handshake;
mod high_rates;
mod key_message;
mod keys;
mod reorder;
mod sae;
mod scan;
mod station;
mod wireless;

#[cfg(test)]
mod tests;

pub use elements::{Security, Ssid, Unsupported};
pub use frame::{Address, MAX_ETHERNET};
pub use high_rates::HighRates;
pub use keys::{Credentials, Passphrase};
pub use scan::{MAX_NETWORKS, Network, Reception, Scan, probe_request};
pub use station::{Failure, Refused, State, Station};
pub use wireless::{Choice, Phase, Problem, Wireless};
