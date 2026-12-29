//! Parti comuni ai programmi iniziali: quello del sistema e quello dell'ambiente di recupero.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod child;
mod devices;
mod resources;

pub use child::{Child, stop};
pub use devices::{
    DEVICE_PAGES, MAX_NEWS, News, add_driver, connect_all, connect_driver, connect_ready, give,
    group, identity, read_news, release, restrict_to_input, resume, start_devices,
    start_some_devices, suspend, take_disks, watch,
};
use nova_rt::CallError;
use nova_rt::process::Outcome;
pub use resources::{Owned, Resources};

#[derive(Debug)]
pub enum Error {
    Call(CallError),
    /// Un componente è finito prima del previsto.
    Ended(&'static str, Outcome),
    /// Il kernel o un componente non segue il protocollo.
    Reply,
    /// Manca un programma.
    Missing(&'static str),
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

fn log(arguments: core::fmt::Arguments<'_>) {
    // Il registro serve a capire che cosa è successo: un errore non deve fermare il programma.
    let _ = nova_rt::log_format(arguments);
}
