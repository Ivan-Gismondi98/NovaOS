//! Dischi esterni: li prende dai loro driver appena vengono collegati, e li mostra ai client.
//!
//! Un volume si modifica, e un disco si cancella, solo se un client lo chiede.

use alloc::string::String;

use nova_block::removable;
use nova_block_client::RemoteDisk;
use nova_disk_format::Format;
use nova_file_protocol::Access;
use nova_partition::{LINUX_DATA, WINDOWS_DATA};
use nova_rt::ipc::{Channel, Event, Handle, Message, Received};
use nova_rt::{CallError, Rights};
use nova_volume_name::volume_name;
use nova_volumes::external::{Disk, DiskState, Key, MAX_NAME};
use nova_volumes::{Id, MAX_ACTIVE, OpenRequest, Phase, Refusal, SOURCE_LOST, Volume, external};

use crate::{Manager, NOW, Service, Slot, TAKE_TIMEOUT, Task, number, read_table};

/// Driver che consegna dischi.
pub(crate) struct Source {
    pub(crate) channel: Channel,
    /// Segnalato quando c'è un disco nuovo.
    pub(crate) event: Event,
}

impl Source {
    /// Un disco che nessuno sta usando. Un errore riguarda il driver.
    fn take(&self) -> Result<Option<Channel>, CallError> {
        let mut message = Message {
            protocol: removable::PROTOCOL,
            kind: removable::TAKE,
            ..Message::default()
        };
        self.channel.send(&mut message, NOW)?;
        let received = self.channel.receive(&mut [], TAKE_TIMEOUT)?;
        let [disk, ..] = received.handles;
        Ok(disk.map(Channel))
    }
}

/// Programma che usa i dischi esterni, come una sessione.
pub(crate) struct Client {
    pub(crate) channel: Channel,
    /// Da segnalare a ogni cambiamento.
    event: Option<Event>,
}

impl Manager {
    pub(crate) fn add_source(&mut self, channel: Channel, event: Event) -> Result<(), Refusal> {
        let place = self.sources.iter().position(Option::is_none);
        let place = place.ok_or(Refusal::Limit)?;
        self.sources[place] = Some(Source { channel, event });
        self.collect();
        Ok(())
    }

    pub(crate) fn add_client(&mut self, channel: Channel) -> Result<(), Refusal> {
        let place = self.clients.iter_mut().find(|place| place.is_none());
        *place.ok_or(Refusal::Limit)? = Some(Client {
            channel,
            event: None,
        });
        Ok(())
    }

    /// Prende i dischi nuovi, finché c'è posto.
    pub(crate) fn collect(&mut self) {
        for index in 0..self.sources.len() {
            while let Some(free) = self.disks.iter().position(Option::is_none) {
                let Some(source) = &self.sources[index] else {
                    break;
                };
                match source.take() {
                    Ok(Some(disk)) => self.add_external_disk(free, disk),
                    Ok(None) => break,
                    Err(_) => {
                        self.sources[index] = None;
                        self.send(SOURCE_LOST, &[], None);
                    }
                }
            }
        }
    }

    fn add_external_disk(&mut self, place: usize, channel: Channel) {
        let Ok(disk) = RemoteDisk::new(channel) else {
            // Già tolto.
            return;
        };
        // Anche quello non leggibile occupa un posto: altrimenti il driver lo consegnerebbe di nuovo.
        self.disks[place] = Some(Slot::new(disk, true));
        self.explore(place);
        self.announce();
    }

    /// Cerca i volumi di un disco appena collegato o preparato.
    fn explore(&mut self, place: usize) {
        let Some(slot) = &mut self.disks[place] else {
            return;
        };
        let table = read_table(&mut slot.disk, true);
        let count = match &table {
            Ok(table) => self.add_partitions(place as u32, table),
            Err(reason) => {
                log!("Disco esterno {place} non leggibile: {reason:?}");
                self.catalog.add_disk(place as u32, [])
            }
        };
        if let Some(slot) = &mut self.disks[place] {
            slot.connection = self.catalog.connection();
            slot.is_readable = count > 0;
        }
        self.tell_ready(place as u32, count);
    }

    pub(crate) fn preparations(&self) -> impl Iterator<Item = &Service> {
        let slots = self.disks.iter().flatten();
        slots.filter_map(|slot| slot.preparation.as_ref())
    }

    /// Mostra i dischi appena preparati. Vero se ce ne sono.
    pub(crate) fn check_preparations(&mut self) -> bool {
        let mut has_ended = false;
        for place in 0..self.disks.len() {
            let Some(slot) = &mut self.disks[place] else {
                continue;
            };
            let outcome = slot.preparation.as_ref().and_then(Service::outcome);
            if let Some(outcome) = outcome {
                slot.preparation = None;
                log!("Disco esterno {place} preparato: {outcome:?}");
                self.explore(place);
                has_ended = true;
            }
        }
        has_ended
    }

    /// Controlla che i driver ci siano ancora.
    pub(crate) fn check_sources(&mut self) {
        for index in 0..self.sources.len() {
            let is_lost = self.sources[index].as_ref().is_some_and(|source| {
                source.channel.receive(&mut [], NOW).err() != Some(CallError::TimedOut)
            });
            if is_lost {
                self.sources[index] = None;
                self.send(SOURCE_LOST, &[], None);
            }
        }
    }

    /// Avvisa i client che i dischi sono cambiati.
    pub(crate) fn announce(&self) {
        let events = self.clients.iter().flatten();
        for event in events.filter_map(|client| client.event.as_ref()) {
            // Un client non avvisato vede il cambiamento alla prossima richiesta.
            let _ = event.signal();
        }
    }

    /// Esegue al massimo una richiesta per ogni client.
    pub(crate) fn answer_clients(&mut self) {
        for index in 0..self.clients.len() {
            let Some(mut client) = self.clients[index].take() else {
                continue;
            };
            let mut data = [0; size_of::<Key>() + 1];
            let stays = match client.channel.receive(&mut data, NOW) {
                Ok(received) => self.answer_client(&mut client, &received, &data),
                Err(error) => error == CallError::TimedOut,
            };
            // Nel frattempo il suo posto può essere andato a un canale che ha chiesto lui stesso.
            let place = self.clients.iter_mut().find(|place| place.is_none());
            if let Some(place) = place.filter(|_| stays) {
                *place = Some(client);
            }
        }
    }

    /// Falso se il client non segue il protocollo o non legge le risposte.
    fn answer_client(&mut self, client: &mut Client, received: &Received, data: &[u8]) -> bool {
        if received.protocol != external::PROTOCOL {
            return false;
        }
        let data = &data[..received.length];
        let mut buffer = [0; MAX_NAME];
        let mut describe = |data: &[u8]| {
            buffer[..data.len()].copy_from_slice(data);
            data.len()
        };
        let result = match received.kind {
            external::WATCH if data.is_empty() => {
                watch(client).map(|event| (external::WATCHING, 0, Some(event)))
            }
            external::LIST => number(data).map(|index| {
                let volume = self.external_volume(index as usize);
                match volume {
                    Some(volume) => (external::VOLUME, describe(&volume.encode()), None),
                    None => (external::END, 0, None),
                }
            }),
            external::LIST_DISKS => {
                number(data).map(|index| match self.external_disk(index as usize) {
                    Some(disk) => (external::DISK, describe(&disk.encode()), None),
                    None => (external::END, 0, None),
                })
            }
            external::OPEN | external::CHANGE => self
                .open_external(data, received.kind == external::CHANGE)
                .map(|folder| (external::OPENED, 0, Some(folder))),
            external::CLOSE => self
                .find_external(data)
                .and_then(|id| self.close(&id, false))
                .map(|()| (external::CLOSING, 0, None)),
            external::NAME => self
                .name(data)
                .map(|name| (external::NAMED, describe(name.as_bytes()), None)),
            external::LOSSES if data.is_empty() => {
                Ok((external::LOST, describe(&self.losses.encode()), None))
            }
            external::PREPARE => self.prepare(data).map(|()| (external::PREPARING, 0, None)),
            external::SHARE if data.is_empty() => self
                .share_client()
                .map(|channel| (external::OPENED, 0, Some(channel))),
            _ => Err(Refusal::Request),
        };
        let (kind, length, handle) =
            result.unwrap_or_else(|reason| (external::REFUSED, describe(&[reason as u8]), None));
        let mut message = Message {
            protocol: external::PROTOCOL,
            kind,
            data: &buffer[..length],
            handles: [handle, None, None, None],
        };
        client.channel.send(&mut message, NOW).is_ok()
    }

    fn is_external(&self, disk: u32) -> bool {
        let slot = self.disks.get(disk as usize).and_then(Option::as_ref);
        slot.is_some_and(|slot| slot.is_external)
    }

    /// Volume in questa posizione, contando solo quelli dei dischi esterni collegati.
    fn external_volume(&self, index: usize) -> Option<Volume> {
        let volumes = self.catalog.entries().iter().map(|entry| entry.describe());
        let mut volumes = volumes.filter(|volume| {
            volume.state != nova_volumes::State::Missing && self.is_external(volume.disk)
        });
        volumes.nth(index)
    }

    /// Disco in questa posizione, contando solo quelli esterni collegati.
    fn external_disk(&self, index: usize) -> Option<Disk> {
        let slots = (0..).zip(&self.disks);
        let slots = slots.filter_map(|(number, slot)| Some((number, slot.as_ref()?)));
        let mut slots = slots.filter(|(_, slot)| slot.is_external);
        let (number, slot) = slots.nth(index)?;
        Some(Disk {
            number,
            connection: slot.connection,
            sectors: slot.disk.description().sectors,
            state: if slot.preparation.is_some() {
                DiskState::Preparing
            } else if slot.is_readable {
                DiskState::Readable
            } else {
                DiskState::Unreadable
            },
        })
    }

    /// Inizia a cancellare un disco.
    fn prepare(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let Some((key, [format])) = data.split_first_chunk() else {
            return Err(Refusal::Request);
        };
        let format = Format::from_byte(*format).ok_or(Refusal::Request)?;
        let disk = (0..self.disks.len()).filter_map(|index| self.external_disk(index));
        let mut disk = disk.filter(|disk| disk.key() == *key);
        let disk = disk.next().ok_or(Refusal::Missing)?;
        let is_used =
            self.catalog.entries().iter().any(|entry| {
                entry.disk == disk.number && matches!(entry.phase, Phase::Active { .. })
            });
        if is_used || disk.state == DiskState::Preparing {
            return Err(Refusal::Busy);
        }
        if self.active() == MAX_ACTIVE {
            return Err(Refusal::Limit);
        }
        let program = self.program.as_ref().ok_or(Refusal::Request)?;
        let slot = self.disks[disk.number as usize].as_mut();
        let slot = slot.ok_or(Refusal::Missing)?;
        if slot.disk.description().read_only || disk.sectors < format.minimum() {
            return Err(Refusal::Unsupported);
        }
        let mut seed = [0; _];
        nova_rt::random(&mut seed).map_err(|_| Refusal::Limit)?;
        let whole = slot.disk.share(0, disk.sectors);
        let whole = whole.map_err(|_| Refusal::Busy)?;
        let service = Service::start(program, whole, Task::Prepare(format, seed));
        slot.preparation = Some(service.map_err(|_| Refusal::Limit)?);
        self.catalog.remove_disk(disk.number);
        self.announce();
        Ok(())
    }

    fn find_external(&mut self, data: &[u8]) -> Result<Id, Refusal> {
        let id: Id = data.try_into().map_err(|_| Refusal::Request)?;
        let disk = self.catalog.find(&id).ok_or(Refusal::Missing)?.disk;
        if self.is_external(disk) {
            Ok(id)
        } else {
            Err(Refusal::Missing)
        }
    }

    /// Nome di un volume, letto dal disco ogni volta.
    fn name(&mut self, data: &[u8]) -> Result<String, Refusal> {
        let id = self.find_external(data)?;
        let entry = self.catalog.find(&id).ok_or(Refusal::Missing)?;
        let partition = entry.partition;
        let slot = self.disks[entry.disk as usize].as_mut();
        let disk = &mut slot.ok_or(Refusal::Missing)?.disk;
        let read = |sector, data: &mut [u8]| disk.read(partition.first + sector, data);
        Ok(volume_name(partition.sectors, MAX_NAME, read))
    }

    fn open_external(&mut self, data: &[u8], can_change: bool) -> Result<Handle, Refusal> {
        let id = self.find_external(data)?;
        if can_change {
            let entry = self.catalog.find(&id).ok_or(Refusal::Missing)?;
            if !matches!(entry.partition.kind, LINUX_DATA | WINDOWS_DATA) {
                return Err(Refusal::Unsupported);
            }
            if let Phase::Active { service, .. } = &entry.phase
                && !service.can_change
            {
                return Err(Refusal::Busy);
            }
        }
        let request = OpenRequest {
            id,
            access: if can_change {
                Access::ALL
            } else {
                Access::READ
            },
            path: b"",
        };
        self.open_folder(&request, can_change)
    }

    /// Il posto di chi lo chiede, vuoto mentre riceve la risposta, non conta.
    fn share_client(&mut self) -> Result<Handle, Refusal> {
        if self.clients.iter().filter(|place| place.is_none()).count() < 2 {
            return Err(Refusal::Limit);
        }
        let [near, far] = Channel::pair().map_err(|_| Refusal::Limit)?;
        self.add_client(near)?;
        Ok(far.0)
    }
}

fn watch(client: &mut Client) -> Result<Handle, Refusal> {
    let event = Event::new().map_err(|_| Refusal::Limit)?;
    let copy = event.0.duplicate(Rights::WAIT | Rights::TRANSFER);
    client.event = Some(event);
    copy.map_err(|_| Refusal::Limit)
}
