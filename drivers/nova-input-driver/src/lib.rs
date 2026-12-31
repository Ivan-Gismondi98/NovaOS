//! Tastiere, mouse, tavolette e schermi tattili VirtIO, e tastiera e mouse PS/2: dichiarazione e driver. Il protocollo
//! per i client è in `nova-input`, e lo segue `nova-input-server`.

#![no_std]

mod ps2;
mod virtio;

use core::time::Duration;

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture, matches};
use nova_input::PROTOCOL;
use nova_input_server::Server;
use nova_rt::device::{Control, KEYBOARD_CONTROLLER};
use nova_rt::ipc::Handle;
use nova_virtio::{FIRST_DEVICE, VENDOR, kind};

use crate::ps2::Ps2;
use crate::virtio::Virtio;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "input",
    version: [0, 2, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64 | architecture::AARCH64,
    devices: matches([
        Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::INPUT,
        },
        Match::Model {
            vendor: KEYBOARD_CONTROLLER[0],
            device: KEYBOARD_CONTROLLER[1],
        },
    ]),
    memory_access: true,
    // Un tasto letto tardi si nota, e troppi in attesa si perdono.
    is_realtime: true,
    pages: 200,
    // Un touchpad può impiegare due secondi a prepararsi.
    response_limit: 5000,
};

pub struct InputDriver {
    source: Source,
    server: Server,
}

#[expect(
    clippy::large_enum_variant,
    reason = "ne esiste uno solo, per tutta la vita del driver"
)]
enum Source {
    Virtio(Virtio),
    Ps2(Ps2),
}

impl Driver for InputDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let identity = control.read_configuration(0)?;
        let [vendor, device] = KEYBOARD_CONTROLLER.map(u32::from);
        Ok(Self {
            source: if identity == device << 16 | vendor {
                Source::Ps2(Ps2::start(control)?)
            } else {
                Source::Virtio(Virtio::start(control)?)
            },
            server: Server::new()?,
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        let Self { source, server } = self;
        let description = match source {
            Source::Virtio(device) => device.description(),
            Source::Ps2(device) => device.description(),
        };
        let reset = || match source {
            Source::Virtio(device) => device.reset(),
            Source::Ps2(device) => device.reset(),
        };
        Ok(server.handle(&request, buffer, description, reset))
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.server.disconnect(client);
        Ok(())
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        let interrupt = match &self.source {
            Source::Virtio(device) => Some(device.interrupt()),
            Source::Ps2(_) => None,
        };
        interrupt.into_iter()
    }

    fn deadline(&self) -> Option<Duration> {
        match &self.source {
            Source::Virtio(_) => None,
            Source::Ps2(device) => Some(device.deadline()),
        }
    }

    fn update(&mut self) -> Result<(), Error> {
        match &mut self.source {
            Source::Virtio(device) => device.update(&mut self.server),
            Source::Ps2(device) => device.update(&mut self.server),
        }
    }
}
