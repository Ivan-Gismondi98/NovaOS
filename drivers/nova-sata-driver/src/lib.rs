//! Dischi SATA collegati a un controller AHCI: dichiarazione e driver.
//!
//! Un controller può avere più dischi, che si ottengono con il protocollo `nova_block::removable`. `host` usa il
//! controller; client, memoria e parti dei dischi sono in `nova-disk-server`.

#![no_std]

mod host;

use nova_ahci::{CLASS, Command, INTERFACE, MAX_TRANSFER, SUBCLASS};
use nova_block::{Description, PROTOCOL, SECTOR, removable, reply};
use nova_disk_server::{Data, Direct, Operation, Server, Step};
use nova_driver::{Action, Driver, Error, Group, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_rt::device::Control;

use crate::host::Host;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "sata",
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
    pages: 256,
    // Comprende il tentativo di recuperare un disco che non risponde: vedere `host`.
    response_limit: 30_000,
};

pub struct SataDriver {
    /// Prima di `server`, che contiene il dispositivo: alla chiusura usa ancora i registri.
    host: Host,
    server: Server<Direct>,
    group: Group,
}

impl Driver for SataDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        if control.read_configuration(8)? >> 8 & 0xff != u32::from(INTERFACE) {
            return Err(Error::Unusable("controller SATA diverso da AHCI"));
        }
        Ok(Self {
            host: Host::start(&control)?,
            server: Server::new(Direct(control)),
            group: Group::default(),
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        if request.protocol == removable::PROTOCOL {
            return Ok(self.group.offer(&request, self.host.disks()));
        }
        let (client, free) = (request.client, request.free);
        let disk = self.group.unit(client);
        let Some((disk, sectors)) = disk.and_then(|disk| Some((disk, self.host.sectors(disk)?)))
        else {
            // Il disco non c'è più e il canale sta per chiudersi.
            return Ok(Reply::new(reply::FAILED));
        };
        let description = Description {
            sectors,
            largest: MAX_TRANSFER / SECTOR as u32,
            read_only: false,
            block: 1,
        };
        let operation = match self.server.handle(request, buffer, description)? {
            Step::Reply(reply) => {
                if let (true, Some(free)) = (reply.share, free) {
                    self.group.share(client, free);
                }
                return Ok(reply);
            }
            Step::Execute(operation) => operation,
        };
        let start = self.server.place(client).copied();
        let transfer = |is_write, sector, data: Data| Command::Transfer {
            is_write,
            sector,
            length: data.length,
            // Le operazioni con dati richiedono una memoria collegata.
            address: start.unwrap_or_default() + u64::from(data.offset),
        };
        let is_done = self.host.execute(
            disk,
            &match operation {
                Operation::Read { sector, data } => transfer(false, sector, data),
                Operation::Write { sector, data } => transfer(true, sector, data),
                Operation::Flush => Command::Flush,
            },
        )?;
        if self.host.sectors(disk).is_none() {
            // Chi ha fatto la richiesta riceve comunque la risposta.
            let _ = self.group.remove(disk);
        }
        Ok(Reply::new(if is_done {
            reply::DONE
        } else {
            reply::FAILED
        }))
    }

    fn accepts(&self, client: usize, protocol: u32) -> bool {
        let is_user = self.group.unit(client).is_some();
        protocol
            == if is_user {
                PROTOCOL
            } else {
                removable::PROTOCOL
            }
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.group.disconnect(client);
        self.server.disconnect(client)
    }

    fn deadline(&self) -> Option<core::time::Duration> {
        self.group
            .has_closing()
            .then_some(core::time::Duration::ZERO)
    }

    fn next_action(&mut self) -> Option<Action> {
        self.group.next_closing().map(Action::Close)
    }
}
