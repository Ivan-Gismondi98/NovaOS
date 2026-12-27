//! Dischi esterni: li prende dai loro driver appena vengono collegati, e li mostra ai client.
//!
//! Un volume si modifica solo se un client lo chiede, e mai se non è ext4.

use nova_block::removable;
use nova_block_client::RemoteDisk;
use nova_file_protocol::Access;
use nova_partition::{LINUX_DATA, WINDOWS_DATA};
use nova_rt::ipc::{Channel, Event, Handle, Message, Received};
use nova_rt::{CallError, Rights};
use nova_volumes::{Id, OpenRequest, Phase, Refusal, SOURCE_LOST, Volume, external};

use crate::{Manager, NOW, Slot, TAKE_TIMEOUT, number, read_table};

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
        let Ok(mut disk) = RemoteDisk::new(channel) else {
            // Già tolto.
            return;
        };
        let count = match read_table(&mut disk, true) {
            Ok(table) => self.add_partitions(place as u32, &table),
            Err(reason) => {
                log!("Disco esterno {place} non leggibile: {reason:?}");
                0
            }
        };
        // Anche quello non leggibile occupa un posto: altrimenti il driver lo consegnerebbe di nuovo.
        self.disks[place] = Some(Slot {
            disk,
            is_external: true,
        });
        self.tell_ready(place as u32, count);
        self.announce();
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
            let mut data = [0; size_of::<Id>()];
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
        let result = match received.kind {
            external::WATCH if data.is_empty() => {
                watch(client).map(|event| (external::WATCHING, None, Some(event)))
            }
            external::LIST => number(data).map(|index| {
                let volume = self.external_volume(index as usize);
                let kind = volume.map_or(external::END, |_| external::VOLUME);
                (kind, volume, None)
            }),
            external::OPEN | external::CHANGE => self
                .open_external(data, received.kind == external::CHANGE)
                .map(|folder| (external::OPENED, None, Some(folder))),
            external::CLOSE => self
                .find_external(data)
                .and_then(|id| self.close(&id, false))
                .map(|()| (external::CLOSING, None, None)),
            external::SHARE if data.is_empty() => self
                .share_client()
                .map(|channel| (external::OPENED, None, Some(channel))),
            _ => Err(Refusal::Request),
        };
        let reason = [result.as_ref().err().map_or(0, |reason| *reason as u8)];
        let (kind, volume, handle) = result.unwrap_or((external::REFUSED, None, None));
        let volume = volume.map(|volume| volume.encode());
        let mut message = Message {
            protocol: external::PROTOCOL,
            kind,
            data: match &volume {
                Some(volume) => volume,
                None if kind == external::REFUSED => &reason,
                None => &[],
            },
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

    fn find_external(&mut self, data: &[u8]) -> Result<Id, Refusal> {
        let id: Id = data.try_into().map_err(|_| Refusal::Request)?;
        let disk = self.catalog.find(&id).ok_or(Refusal::Missing)?.disk;
        if self.is_external(disk) {
            Ok(id)
        } else {
            Err(Refusal::Missing)
        }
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
