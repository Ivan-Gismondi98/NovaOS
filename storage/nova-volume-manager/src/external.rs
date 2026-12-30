//! Dischi esterni: li prende dai loro driver appena vengono collegati, e li mostra ai client.
//!
//! Un volume si modifica, e un disco si cancella, solo se un client lo chiede.

use alloc::boxed::Box;
use alloc::string::String;

use nova_block::removable;
use nova_block_client::RemoteDisk;
use nova_disk_format::{Format, Label, Seed, identifier, kind};
use nova_file_protocol::Access;
use nova_partition::{ALIGNMENT, LINUX_DATA, Partition, Table, WINDOWS_DATA};
use nova_rt::ipc::{Channel, Event, Handle, Message, Received};
use nova_rt::{CallError, Rights};
use nova_volume_name::volume_name;
use nova_volumes::external::{Area, Disk, DiskState, Key, MAX_NAME};
use nova_volumes::{
    CARD_CLOSED, Ended, Id, MAX_ACTIVE, OpenRequest, Phase, Refusal, SOURCE_LOST, State, Volume,
    external,
};

use crate::{
    ClosingCard, Manager, NOW, Preparation, Repair, Service, Slot, TAKE_TIMEOUT, Task,
    change_table, number, read_table, resize_partition,
};

/// Driver che consegna dischi.
pub(crate) struct Source {
    pub(crate) channel: Channel,
    /// Segnalato quando c'è un disco nuovo.
    pub(crate) event: Event,
    /// Scheda che contiene i dischi, zero se non si può togliere.
    card: u32,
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
    can_repair: bool,
}

impl Manager {
    pub(crate) fn add_source(
        &mut self,
        channel: Channel,
        event: Event,
        card: u32,
    ) -> Result<(), Refusal> {
        let place = self.sources.iter().position(Option::is_none);
        let place = place.ok_or(Refusal::Limit)?;
        self.sources[place] = Some(Source {
            channel,
            event,
            card,
        });
        self.reopen(card);
        self.collect();
        Ok(())
    }

    pub(crate) fn add_client(&mut self, channel: Channel, can_repair: bool) -> Result<(), Refusal> {
        let place = self.clients.iter_mut().find(|place| place.is_none());
        *place.ok_or(Refusal::Limit)? = Some(Client {
            channel,
            event: None,
            can_repair,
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
                let card = source.card;
                match source.take() {
                    Ok(Some(disk)) => self.add_external_disk(free, disk, card),
                    Ok(None) => break,
                    Err(_) => {
                        self.sources[index] = None;
                        self.send(SOURCE_LOST, &[], None);
                    }
                }
            }
        }
    }

    /// Disco senza una [`Source`], consegnato da chi ha avviato il gestore.
    pub(crate) fn add_single(&mut self, channel: Channel, card: u32) -> Result<(), Refusal> {
        let place = self.disks.iter().position(Option::is_none);
        let place = place.ok_or(Refusal::Limit)?;
        self.reopen(card);
        self.add_external_disk(place, channel, card);
        Ok(())
    }

    fn add_external_disk(&mut self, place: usize, channel: Channel, card: u32) {
        let Ok(disk) = RemoteDisk::new(channel) else {
            // Già tolto.
            return;
        };
        // Anche quello non leggibile occupa un posto: altrimenti il driver lo consegnerebbe di nuovo.
        self.disks[place] = Some(Slot::new(disk, true, card));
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

    /// Smette di usare i dischi di una scheda.
    pub(crate) fn close_card(&mut self, card: u32) {
        // Una seconda richiesta riceve un'altra risposta.
        self.closing.retain(|closing| closing.number != card);
        self.closing.push(ClosingCard {
            number: card,
            is_reported: false,
        });
        for disk in 0..self.disks.len() {
            if !self.disks[disk]
                .as_ref()
                .is_some_and(|slot| slot.card == card)
            {
                continue;
            }
            for entry in self.catalog.entries_mut() {
                if let Phase::Active {
                    service, closing, ..
                } = &mut entry.phase
                    && entry.disk == disk as u32
                {
                    *closing = true;
                    service.owner = None;
                }
            }
        }
        self.announce();
        self.check_cards();
    }

    /// Un disco nuovo di una scheda dice che si può usare di nuovo.
    fn reopen(&mut self, card: u32) {
        self.closing.retain(|closing| closing.number != card);
    }

    fn is_closing(&self, disk: u32) -> bool {
        let slot = self.disks.get(disk as usize).and_then(Option::as_ref);
        slot.is_some_and(|slot| {
            let mut closing = self.closing.iter();
            closing.any(|closing| closing.number == slot.card)
        })
    }

    /// Comunica quali schede si possono fermare, e dimentica quelle che non ci sono più.
    pub(crate) fn check_cards(&mut self) {
        for index in 0..self.closing.len() {
            let ClosingCard {
                number,
                is_reported,
            } = self.closing[index];
            let mut disks = (0..).zip(&self.disks);
            let is_used = disks.any(|(disk, slot)| {
                slot.as_ref().is_some_and(|slot| slot.card == number)
                    && self.check_unused(disk).is_err()
            });
            if !is_used && !is_reported {
                self.closing[index].is_reported = true;
                self.send(CARD_CLOSED, &number.to_le_bytes(), None);
            }
        }
        let is_here = |card| {
            let mut disks = self.disks.iter().flatten().map(|slot| slot.card);
            let mut sources = self.sources.iter().flatten().map(|source| source.card);
            disks.any(|number| number == card) || sources.any(|number| number == card)
        };
        self.closing
            .retain(|closing| !closing.is_reported || is_here(closing.number));
    }

    pub(crate) fn preparations(&self) -> impl Iterator<Item = &Service> {
        let slots = self.disks.iter().flatten();
        slots.filter_map(|slot| Some(&slot.preparation.as_ref()?.service))
    }

    /// Mostra i dischi appena preparati. Vero se ce ne sono.
    pub(crate) fn check_preparations(&mut self) -> bool {
        let mut has_ended = false;
        for place in 0..self.disks.len() {
            let Some(slot) = &mut self.disks[place] else {
                continue;
            };
            let preparation = slot.preparation.as_ref();
            let outcome = preparation.and_then(|preparation| preparation.service.outcome());
            if let Some(outcome) = outcome {
                let addition = slot.preparation.take().and_then(|ended| ended.addition);
                let is_added = match addition {
                    Some((table, partition)) if outcome == Ended::Cleanly => {
                        change_table(&mut slot.disk, &table, &[], &[partition])
                    }
                    _ => Ok(()),
                };
                log!("Disco esterno {place} preparato: {outcome:?}, {is_added:?}");
                self.explore(place);
                has_ended = true;
            }
        }
        has_ended
    }

    /// Riprende i volumi di chi ha finito di ripararli. Vero se ce ne sono.
    pub(crate) fn check_repairs(&mut self) -> bool {
        let mut has_ended = false;
        for slot in self.disks.iter_mut().flatten() {
            let repair = slot.repair.as_ref();
            // Chi ripara non deve inviare nulla.
            if repair.is_some_and(|repair| {
                repair.end.receive(&mut [], NOW).err() != Some(CallError::TimedOut)
            }) {
                if let Some(repair) = slot.repair.take()
                    && let Some(entry) = self.catalog.find(&repair.volume)
                {
                    entry.retry();
                }
                has_ended = true;
            }
        }
        has_ended
    }

    pub(crate) fn is_repairing(&self, id: &Id) -> bool {
        let mut slots = self.disks.iter().flatten();
        slots.any(|slot| {
            slot.repair
                .as_ref()
                .is_some_and(|repair| repair.volume == *id)
        })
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
            let mut data = [0; size_of::<Key>() + Area::LENGTH + 1 + Label::MAX_LENGTH];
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
        // Solo una riparazione ne ha due.
        let mut second = None;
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
            external::LIST_FREE => self.free_area(data).map(|area| match area {
                Some(area) => (external::FREE_AREA, describe(&area.encode()), None),
                None => (external::END, 0, None),
            }),
            external::CREATE => self.create(data).map(|()| (external::PREPARING, 0, None)),
            external::ROOM => self
                .room(data)
                .map(|area| (external::FREE_AREA, describe(&area.encode()), None)),
            external::EXTEND if client.can_repair => {
                self.extend(data).map(|()| (external::EXTENDED, 0, None))
            }
            external::DELETE => self.delete(data).map(|()| (external::DELETED, 0, None)),
            external::SHARE if data.is_empty() => self
                .share_client(false)
                .map(|channel| (external::OPENED, 0, Some(channel))),
            external::SHARE_REPAIR if data.is_empty() && client.can_repair => self
                .share_client(true)
                .map(|channel| (external::OPENED, 0, Some(channel))),
            external::REPAIR if client.can_repair => self.repair(data).map(|(partition, end)| {
                second = Some(end);
                (external::REPAIRING, 0, Some(partition))
            }),
            _ => Err(Refusal::Request),
        };
        let (kind, length, handle) =
            result.unwrap_or_else(|reason| (external::REFUSED, describe(&[reason as u8]), None));
        let mut message = Message {
            protocol: external::PROTOCOL,
            kind,
            data: &buffer[..length],
            handles: [handle, second, None, None],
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
        let mut volumes = volumes
            .filter(|volume| volume.state != State::Missing && self.is_external(volume.disk));
        let mut volume = volumes.nth(index)?;
        if self.is_repairing(&volume.id) {
            volume.state = State::Active;
        }
        Some(volume)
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

    /// Disco esterno con questa chiave.
    fn find_disk(&self, key: &Key) -> Result<Disk, Refusal> {
        let disks = (0..self.disks.len()).filter_map(|index| self.external_disk(index));
        let mut disks = disks.filter(|disk| disk.key() == *key && !self.is_closing(disk.number));
        disks.next().ok_or(Refusal::Missing)
    }

    /// Nessuno sta usando il disco o uno dei suoi volumi.
    fn check_unused(&self, disk: u32) -> Result<(), Refusal> {
        let is_active = |phase: &Phase<Service>| matches!(phase, Phase::Active { .. });
        let mut entries = self.catalog.entries().iter();
        let is_used = entries.any(|entry| entry.disk == disk && is_active(&entry.phase));
        let slot = self.disks[disk as usize].as_ref();
        if is_used || slot.is_some_and(|slot| slot.preparation.is_some() || slot.repair.is_some()) {
            return Err(Refusal::Busy);
        }
        Ok(())
    }

    /// Inizia a cancellare un disco.
    fn prepare(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let (key, rest) = data.split_first_chunk().ok_or(Refusal::Request)?;
        let (format, label) = content(rest)?;
        let disk = self.find_disk(key)?;
        self.check_unused(disk.number)?;
        if disk.sectors < format.minimum() {
            return Err(Refusal::Unsupported);
        }
        let area = Area {
            first: 0,
            sectors: disk.sectors,
        };
        self.start_preparation(&disk, &area, |seed| {
            (Task::Prepare(format, label, *seed), None)
        })
    }

    /// Avvia il processo che scrive in un'area del disco.
    fn start_preparation(
        &mut self,
        disk: &Disk,
        area: &Area,
        task: impl FnOnce(&Seed) -> (Task, Option<(Box<Table>, Partition)>),
    ) -> Result<(), Refusal> {
        if self.active() == MAX_ACTIVE {
            return Err(Refusal::Limit);
        }
        let program = self.program.as_ref().ok_or(Refusal::Request)?;
        let slot = self.disks[disk.number as usize].as_mut();
        let slot = slot.ok_or(Refusal::Missing)?;
        if slot.disk.description().read_only {
            return Err(Refusal::Unsupported);
        }
        let mut seed = [0; _];
        nova_rt::random(&mut seed).map_err(|_| Refusal::Limit)?;
        let channel = slot.disk.share(area.first, area.sectors);
        let channel = channel.map_err(|_| Refusal::Busy)?;
        let (task, addition) = task(&seed);
        let service = Service::start(program, channel, task, None).map_err(|_| Refusal::Limit)?;
        slot.preparation = Some(Preparation { service, addition });
        self.catalog.remove_disk(disk.number);
        self.announce();
        Ok(())
    }

    /// Tabella di un disco che si può dividere. Quelle danneggiate, o nel formato precedente, si possono solo leggere.
    fn whole_table(&mut self, disk: u32) -> Result<Box<Table>, Refusal> {
        let slot = self.disks[disk as usize].as_mut();
        let table = read_table(&mut slot.ok_or(Refusal::Missing)?.disk, false)?;
        if table.from_backup {
            return Err(Refusal::Table);
        }
        Ok(table)
    }

    fn free_area(&mut self, data: &[u8]) -> Result<Option<Area>, Refusal> {
        let (key, index) = data.split_first_chunk().ok_or(Refusal::Request)?;
        let index = number(index)?;
        let disk = self.find_disk(key)?;
        if disk.state == DiskState::Preparing {
            return Err(Refusal::Busy);
        }
        let table = self.whole_table(disk.number)?;
        let area = table.free_areas(disk.sectors).nth(index as usize);
        Ok(area.map(|(first, sectors)| Area { first, sectors }))
    }

    /// Inizia a creare un volume. Il processo che lo scrive raggiunge solo quella partizione, e la tabella cambia per ultima.
    fn create(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let (key, rest) = data.split_first_chunk().ok_or(Refusal::Request)?;
        let (area, rest) = rest
            .split_at_checked(Area::LENGTH)
            .ok_or(Refusal::Request)?;
        let (format, label) = content(rest)?;
        let area = Area::decode(area).ok_or(Refusal::Request)?;
        let disk = self.find_disk(key)?;
        self.check_unused(disk.number)?;
        let table = self.whole_table(disk.number)?;
        let is_aligned = [area.first, area.sectors]
            .iter()
            .all(|sectors| sectors.is_multiple_of(ALIGNMENT));
        let is_free = table.free_areas(disk.sectors).any(|(first, sectors)| {
            area.first >= first
                && area.sectors <= sectors
                && area.first - first <= sectors - area.sectors
        });
        if !is_aligned || !is_free {
            return Err(Refusal::Request);
        }
        if area.sectors < format.smallest_volume() {
            return Err(Refusal::Unsupported);
        }
        self.start_preparation(&disk, &area, |seed| {
            let partition = Partition {
                kind: kind(format),
                id: identifier(seed),
                first: area.first,
                sectors: area.sectors,
            };
            (Task::Format(format, label, *seed), Some((table, partition)))
        })
    }

    /// Un volume di Linux, con la tabella del suo disco e la lunghezza massima che può avere.
    fn growable(&mut self, data: &[u8]) -> Result<(Volume, Box<Table>, Partition, u64), Refusal> {
        let volume = self.find_connected(data)?;
        if volume.kind != LINUX_DATA.0 {
            return Err(Refusal::Unsupported);
        }
        let table = self.whole_table(volume.disk)?;
        let partition = table.partitions.get(volume.number as usize).copied();
        let partition = partition.flatten().filter(|found| found.id.0 == volume.id);
        let partition = partition.ok_or(Refusal::Missing)?;
        let slot = self.disks[volume.disk as usize].as_ref();
        let sectors = slot.ok_or(Refusal::Missing)?.disk.description().sectors;
        let end = partition.first + partition.sectors;
        let next = (table.free_areas(sectors))
            .find(|(first, _)| *first == end.next_multiple_of(ALIGNMENT));
        let room = next.map_or(partition.sectors, |(first, length)| {
            first + length - partition.first
        });
        Ok((volume, table, partition, room))
    }

    fn room(&mut self, data: &[u8]) -> Result<Area, Refusal> {
        let (_, _, partition, room) = self.growable(data)?;
        Ok(Area {
            first: partition.first,
            sectors: room,
        })
    }

    /// Allunga una partizione nello spazio libero che la segue.
    fn extend(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let (data, sectors) = data.split_last_chunk().ok_or(Refusal::Request)?;
        let sectors = u64::from_le_bytes(*sectors);
        let (volume, table, partition, room) = self.growable(data)?;
        self.check_unused(volume.disk)?;
        if sectors == partition.sectors {
            return Ok(());
        }
        if !(partition.sectors..=room).contains(&sectors) || !sectors.is_multiple_of(ALIGNMENT) {
            return Err(Refusal::Request);
        }
        let slot = self.disks[volume.disk as usize].as_mut();
        let slot = slot.ok_or(Refusal::Missing)?;
        if slot.disk.description().read_only {
            return Err(Refusal::Unsupported);
        }
        let result = resize_partition(&mut slot.disk, &table, volume.number as usize, sectors);
        self.explore(volume.disk as usize);
        self.announce();
        result
    }

    /// Affida un volume a chi lo ripara: un canale verso la partizione, e uno che dirà quando ha finito.
    fn repair(&mut self, data: &[u8]) -> Result<(Handle, Handle), Refusal> {
        let volume = self.find_connected(data)?;
        let entry = self.catalog.find(&volume.id).ok_or(Refusal::Missing)?;
        let partition = entry.partition;
        if partition.kind != LINUX_DATA || volume.state == State::Unsupported {
            return Err(Refusal::Unsupported);
        }
        if matches!(volume.state, State::Active | State::Closing) {
            return Err(Refusal::Busy);
        }
        let slot = self.disks[volume.disk as usize].as_mut();
        let slot = slot.ok_or(Refusal::Missing)?;
        if slot.repair.is_some() || slot.preparation.is_some() {
            return Err(Refusal::Busy);
        }
        let channel = slot.disk.share(partition.first, partition.sectors);
        let channel = channel.map_err(|_| Refusal::Busy)?;
        let [end, far] = Channel::pair().map_err(|_| Refusal::Limit)?;
        slot.repair = Some(Repair {
            volume: volume.id,
            end,
        });
        self.announce();
        Ok((channel.0, far.0))
    }

    /// Volume indicato da identificatore e collegamento, se da allora il disco è rimasto collegato.
    fn find_connected(&mut self, data: &[u8]) -> Result<Volume, Refusal> {
        let (id, connection) = data.split_last_chunk().ok_or(Refusal::Request)?;
        let id = self.find_external(id)?;
        let volume = self.catalog.find(&id).ok_or(Refusal::Missing)?.describe();
        if volume.connection != u32::from_le_bytes(*connection) || volume.state == State::Missing {
            return Err(Refusal::Missing);
        }
        Ok(volume)
    }

    /// Toglie un volume dalla tabella.
    fn delete(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let volume = self.find_connected(data)?;
        let id = volume.id;
        self.check_unused(volume.disk)?;
        let table = self.whole_table(volume.disk)?;
        let place = volume.number as usize;
        let partition = table.partitions.get(place).copied().flatten();
        if partition.is_none_or(|partition| partition.id.0 != id) {
            return Err(Refusal::Missing);
        }
        let slot = self.disks[volume.disk as usize].as_mut();
        let slot = slot.ok_or(Refusal::Missing)?;
        if slot.disk.description().read_only {
            return Err(Refusal::Unsupported);
        }
        let result = change_table(&mut slot.disk, &table, &[place], &[]);
        self.explore(volume.disk as usize);
        self.announce();
        result
    }

    fn find_external(&mut self, data: &[u8]) -> Result<Id, Refusal> {
        let id: Id = data.try_into().map_err(|_| Refusal::Request)?;
        let disk = self.catalog.find(&id).ok_or(Refusal::Missing)?.disk;
        if self.is_external(disk) && !self.is_closing(disk) {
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
    fn share_client(&mut self, can_repair: bool) -> Result<Handle, Refusal> {
        if self.clients.iter().filter(|place| place.is_none()).count() < 2 {
            return Err(Refusal::Limit);
        }
        let [near, far] = Channel::pair().map_err(|_| Refusal::Limit)?;
        self.add_client(near, can_repair)?;
        Ok(far.0)
    }
}

fn watch(client: &mut Client) -> Result<Handle, Refusal> {
    let event = Event::new().map_err(|_| Refusal::Limit)?;
    let copy = event.0.duplicate(Rights::WAIT | Rights::TRANSFER);
    client.event = Some(event);
    copy.map_err(|_| Refusal::Limit)
}

/// Formato e nome di un volume da creare.
fn content(data: &[u8]) -> Result<(Format, Label), Refusal> {
    let (format, label) = data.split_first().ok_or(Refusal::Request)?;
    let format = Format::from_byte(*format).ok_or(Refusal::Request)?;
    Ok((format, Label::decode(label).ok_or(Refusal::Request)?))
}
