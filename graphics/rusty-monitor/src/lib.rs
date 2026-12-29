//! RustyMonitor: quanto lavorano il computer e ogni applicazione.
//!
//! [`Monitor`] conserva ciò che si vede e reagisce alle azioni. I numeri vengono da un [`Computer`].

#![forbid(unsafe_code)]

mod chart;
mod monitor;
mod reading;
#[cfg(target_os = "nova")]
mod system;
mod view;

pub use monitor::{MINIMUM, Monitor, SIZE, TITLE};
pub use nova_abi::Usage;
pub use nova_app_protocol::MemoryLevel;
pub use reading::{Computer, Program, Reading};
#[cfg(target_os = "nova")]
pub use system::{System, options};
