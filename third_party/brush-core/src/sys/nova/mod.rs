//! Platform abstraction facilities for NOVA OS.

pub use crate::sys::stubs::{async_pipe, fd, input, poll, resource, signal, terminal};
pub(crate) use crate::sys::os_pipes as pipes;
pub(crate) use crate::sys::stubs::{network, users};
pub(crate) use crate::sys::tokio_tasks as tasks;

#[path = "../wasm/env.rs"]
pub(crate) mod env;
pub mod fs;
/// Programs are started by the host's `ProcessLauncher`.
#[path = "../wasm/process.rs"]
pub mod process;

/// Platform-specific errors.
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {}
