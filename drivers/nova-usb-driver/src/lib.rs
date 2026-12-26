//! Controller USB xHCI con le tastiere e i mouse collegati: dichiarazione e driver.
//!
//! Tutti i dispositivi di un controller si presentano come uno solo, con il protocollo di `nova-input`: chi ne
//! riceve gli eventi non deve sapere quando se ne collega o se ne toglie uno. `host` usa il controller,
//! `attach` riconosce i dispositivi collegati, `inputs` ne legge i dati.

#![no_std]

mod attach;
mod host;
mod inputs;

use core::time::Duration;

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_input::{Description, PROTOCOL};
use nova_input_server::Server;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_xhci::{CLASS, INTERFACE, SUBCLASS};

use crate::host::Host;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "usb",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: [
        Some(Match::Class {
            class: CLASS,
            subclass: SUBCLASS,
        }),
        None,
        None,
        None,
    ],
    memory_access: true,
    is_realtime: false,
    // Alcuni controller chiedono centinaia di pagine per sé.
    pages: 600,
    response_limit: 10_000,
};

/// Ciò che può inviare un dispositivo, collegato ora o in seguito.
const DESCRIPTION: Description = Description {
    has_keys: true,
    has_motion: true,
    has_position: true,
    has_buttons: true,
    has_wheel: true,
    fingers: 0,
};

pub struct UsbDriver {
    host: Host,
    server: Server,
    // Finché esiste, il controller resta del driver.
    _control: Control,
}

impl Driver for UsbDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        if control.read_configuration(8)? >> 8 & 0xff != u32::from(INTERFACE) {
            return Err(Error::Unusable("controller USB diverso da xHCI"));
        }
        Ok(Self {
            host: Host::start(&control)?,
            server: Server::new()?,
            _control: control,
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        let reset = || self.host.inputs.reset();
        Ok(self.server.handle(&request, buffer, DESCRIPTION, reset))
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.server.disconnect(client);
        Ok(())
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        [self.host.interrupt()].into_iter()
    }

    fn deadline(&self) -> Option<Duration> {
        self.host.deadline()
    }

    fn update(&mut self) -> Result<(), Error> {
        self.host.update(&mut self.server)
    }
}
