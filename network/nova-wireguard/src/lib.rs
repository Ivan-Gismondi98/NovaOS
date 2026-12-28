//! Protocollo WireGuard e lettura delle configurazioni VPN. Vedere docs/network/vpn-wireguard.md.
//!
//! Non apre connessioni: riceve e restituisce messaggi, che spetta al chiamante trasmettere. Lo
//! scambio delle chiavi è di `gotatun-noise`, la cifratura di `RustCrypto` e `dalek`.

mod configuration;
mod error;
mod keys;
mod network;
mod tunnel;

// Dà numeri casuali a `getrandom`.
#[cfg(target_os = "nova")]
use nova_getrandom as _;

pub use configuration::{Configuration, Endpoint, Host, Ignored, MAX_LEN, Peer};
pub use error::{Error, Problem};
pub use keys::{PresharedKey, PrivateKey, PublicKey};
pub use network::{Network, Networks};
pub use tunnel::{NoRandomness, Packet, Received, Refused, Status, Tick, Tunnel};
