//! Controller USB xHCI con tastiere, mouse e dischi collegati: dichiarazione e driver.
//!
//! Tutte le tastiere e i mouse di un controller si presentano come un solo dispositivo, con il protocollo di
//! `nova-input`: chi ne riceve gli eventi non deve sapere quando se ne collega o se ne toglie uno. I dischi invece
//! hanno ciascuno il proprio canale, che si ottiene con il protocollo `nova_block::removable`. Un client che ha
//! usato uno dei due protocolli non può passare all'altro. `host` usa il controller,
//! `attach` riconosce i dispositivi collegati, `inputs` legge tastiere e mouse, `disks` usa i dischi.

#![no_std]

mod attach;
mod disks;
mod host;
mod hubs;
mod inputs;
mod sounds;

use core::time::Duration;

use nova_block::{PROTOCOL as DISK, removable};
use nova_driver::{Action, Driver, Error, MAX_CLIENTS, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_input::{Description, PROTOCOL};
use nova_input_server::Server;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_sound::{PROTOCOL as SOUND, removable as removable_sound};
use nova_xhci::{CLASS, INTERFACE, SUBCLASS};

use crate::host::{Host, allocate};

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
    // Il suono si interrompe se il controller resta senza pacchetti.
    is_realtime: true,
    // Alcuni controller chiedono centinaia di pagine per sé.
    pages: 700,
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

/// Ciò che un client può fare, deciso dalla sua prima richiesta.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Unknown,
    Input,
    Disks,
    Sounds,
}

pub struct UsbDriver {
    /// Lo stack del driver non basterebbe per spostarlo.
    host: &'static mut Host,
    server: Server,
    roles: [Role; MAX_CLIENTS],
    // Finché esiste, il controller resta del driver.
    _control: Control,
}

impl Driver for UsbDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        if control.read_configuration(8)? >> 8 & 0xff != u32::from(INTERFACE) {
            return Err(Error::Unusable("controller USB diverso da xHCI"));
        }
        let [host] = allocate()?;
        Ok(Self {
            host: host.insert(Host::start(&control)?),
            server: Server::new()?,
            roles: [Role::Unknown; MAX_CLIENTS],
            _control: control,
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        match request.protocol {
            DISK => {
                let reply = self.host.disks.handle(request, buffer)?;
                self.host.advance_disks()?;
                Ok(reply)
            }
            removable::PROTOCOL => {
                self.roles[request.client] = Role::Disks;
                Ok(self.host.disks.offer(&request))
            }
            SOUND => {
                let reply = self.host.sounds.handle(&request, buffer)?;
                self.host.advance_sounds()?;
                Ok(reply)
            }
            removable_sound::PROTOCOL => {
                self.roles[request.client] = Role::Sounds;
                Ok(self.host.sounds.offer(&request))
            }
            _ => {
                self.roles[request.client] = Role::Input;
                let reset = || self.host.inputs.reset();
                Ok(self.server.handle(&request, buffer, DESCRIPTION, reset))
            }
        }
    }

    fn accepts(&self, client: usize, protocol: u32) -> bool {
        if self.host.disks.is_client(client) {
            return protocol == DISK;
        }
        if self.host.sounds.is_client(client) {
            return protocol == SOUND;
        }
        match self.roles[client] {
            Role::Unknown => matches!(
                protocol,
                PROTOCOL | removable::PROTOCOL | removable_sound::PROTOCOL
            ),
            Role::Input => protocol == PROTOCOL,
            Role::Disks => protocol == removable::PROTOCOL,
            Role::Sounds => protocol == removable_sound::PROTOCOL,
        }
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.roles[client] = Role::Unknown;
        self.server.disconnect(client);
        self.host.disks.disconnect(client)?;
        self.host.sounds.disconnect(client)
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        [self.host.interrupt()]
            .into_iter()
            .chain(self.host.sounds.events())
    }

    fn deadline(&self) -> Option<Duration> {
        self.host.deadline()
    }

    fn update(&mut self) -> Result<(), Error> {
        self.host.update(&mut self.server)
    }

    fn next_action(&mut self) -> Option<Action> {
        let closing = self.host.sounds.next_closing().map(Action::Close);
        closing.or_else(|| self.host.disks.next_action())
    }
}
