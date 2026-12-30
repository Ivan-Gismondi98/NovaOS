//! Schede audio: dichiarazione e driver. Il protocollo per i client è in `nova-sound`, e lo segue
//! `nova-sound-server`.

#![no_std]

mod card;
mod hda;
mod virtio;

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture, matches};
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_sound::{Direction, PROTOCOL};
use nova_sound_server::Server;
use nova_virtio::{FIRST_DEVICE, VENDOR, kind};

use crate::card::AnyCard;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "audio",
    version: [0, 2, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64 | architecture::AARCH64,
    devices: matches([
        Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::SOUND,
        },
        Match::Class {
            class: nova_hda::CLASS[0],
            subclass: nova_hda::CLASS[1],
        },
    ]),
    memory_access: true,
    is_realtime: true,
    pages: 400,
    response_limit: 5000,
};

pub struct SoundDriver {
    card: AnyCard,
    server: Server,
}

impl Driver for SoundDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        Ok(Self {
            card: AnyCard::start(control)?,
            server: Server::default(),
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        self.server.handle(self.card.get(), &request, buffer)
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.server.disconnect(self.card.get(), client)
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        let card = self.card.events().into_iter().flatten();
        card.chain(self.server.events())
    }

    fn update(&mut self) -> Result<(), Error> {
        self.card.get().update()?;
        self.server.update(self.card.get())
    }
}

impl Drop for SoundDriver {
    /// Riprende i periodi in sospeso: QEMU fino alla versione 10 non li abbandona quando una scheda VirtIO viene
    /// ripristinata, e più tardi ne scriverebbe l'esito in memoria ormai di altri.
    fn drop(&mut self) {
        for direction in Direction::ALL {
            // Il driver sta terminando: se la scheda non risponde non resta altro da fare.
            let _ = self.server.close(self.card.get(), direction);
        }
    }
}
