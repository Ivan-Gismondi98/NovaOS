//! Volumi cifrati aperti. La chiave di ognuno resta in un processo a parte, che finisce quando il volume si blocca.

use core::time::Duration;

use nova_file_protocol::owner::{self, Locked};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message, wait};
use nova_rt::process::{Launch, Process, Program};
use nova_volumes::{Id, LOCKED, MAX_UNLOCKED, Refusal, UNLOCKED};
use zeroize::Zeroizing;

use crate::{Manager, NOW, STACK_PAGES, Short};

/// Pagine del processo, oltre a quelle del calcolo.
const PAGES: u64 = 1200;
const PAGE: u64 = 4096;

pub(crate) struct Vault {
    pub(crate) volume: Id,
    process: Process,
    pub(crate) owner: Channel,
    /// La frase era giusta.
    pub(crate) is_open: bool,
}

impl Vault {
    /// `content` contiene i KiB concessi al calcolo e la frase.
    fn start(
        program: &Program,
        disk: Channel,
        volume: Id,
        content: &[u8],
    ) -> Result<Self, CallError> {
        let memory = content
            .first_chunk()
            .map_or(0, |bytes| u32::from_le_bytes(*bytes));
        let [near, far] = Channel::pair()?;
        let launch = Launch {
            pages: PAGES + u64::from(memory) * 1024 / PAGE,
            stack_pages: STACK_PAGES,
            ..Launch::ORDINARY
        };
        let process = program.start_with(&launch, Some(far.0))?;
        let vault = Self {
            volume,
            process,
            owner: near,
            is_open: false,
        };
        vault.send(owner::UNLOCK, content, disk)?;
        Ok(vault)
    }

    fn send(&self, kind: u32, data: &[u8], handle: Channel) -> Result<(), CallError> {
        let mut message = Message {
            protocol: owner::PROTOCOL,
            kind,
            data,
            handles: [Some(handle.0), None, None, None],
        };
        self.owner.send(&mut message, NOW)
    }

    /// Canale verso il contenuto, da usare come una partizione.
    pub(crate) fn connect(&self) -> Result<Channel, CallError> {
        let [near, far] = Channel::pair()?;
        self.send(owner::CLIENT, &[], far)?;
        Ok(near)
    }

    /// Fa finire il processo, che non ha nulla da salvare: ciò che riceve lo scrive subito.
    pub(crate) fn stop(self, limit: Duration) {
        drop(self.owner);
        if wait(&[&self.process.0], Some(limit)).is_err() {
            let _ = self.process.stop();
        }
    }
}

impl Manager {
    pub(crate) fn vault(&self, volume: &Id) -> Option<&Vault> {
        self.vaults.iter().find(|vault| vault.volume == *volume)
    }

    pub(crate) fn unlock(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let (id, content) = data.split_first_chunk().ok_or(Refusal::Request)?;
        if !(5..=4 + owner::MAX_SECRET).contains(&content.len()) {
            return Err(Refusal::Request);
        }
        let is_known = self.vault(id).is_some();
        let entry = self.catalog.find(id).ok_or(Refusal::Missing)?;
        if is_known || entry.is_in_use() {
            return Err(Refusal::Busy);
        }
        let slot = self.disks[entry.disk as usize].as_ref();
        let slot = slot.ok_or(Refusal::Missing)?;
        if slot.is_external {
            return Err(Refusal::Unsupported);
        }
        if self.vaults.len() == MAX_UNLOCKED {
            return Err(Refusal::Limit);
        }
        let (program, _) = self.program.as_ref().ok_or(Refusal::Request)?;
        let partition = slot.share(entry.partition, !entry.is_protected)?;
        let vault = Vault::start(program, partition, *id, content);
        self.vaults.push(vault.map_err(|_| Refusal::Limit)?);
        Ok(())
    }

    pub(crate) fn lock(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let id: &Id = data.try_into().map_err(|_| Refusal::Request)?;
        let index = self.vaults.iter().position(|vault| vault.volume == *id);
        let index = index.ok_or(Refusal::Missing)?;
        let entry = self.catalog.find(id).ok_or(Refusal::Missing)?;
        if entry.is_in_use() {
            return Err(Refusal::Busy);
        }
        self.vaults.swap_remove(index);
        Ok(())
    }

    /// Consegna ai volumi già aperti il disco che è tornato.
    pub(crate) fn return_disk(&mut self, disk: u32) {
        for vault in &self.vaults {
            let Some(entry) = self.catalog.find(&vault.volume) else {
                continue;
            };
            if entry.disk == disk
                && let Some(slot) = &self.disks[disk as usize]
                && let Ok(partition) = slot.share(entry.partition, !entry.is_protected)
            {
                let _ = vault.send(owner::DISK, &[], partition);
            }
        }
    }

    pub(crate) fn check_vaults(&mut self) {
        for index in (0..self.vaults.len()).rev() {
            let vault = &mut self.vaults[index];
            let volume = vault.volume;
            let mut data = Zeroizing::new([0]);
            let result = match vault.owner.receive(&mut data[..], NOW) {
                Ok(received) if received.kind == owner::READY => {
                    vault.is_open = true;
                    if let Some(entry) = self.catalog.find(&volume) {
                        entry.retry();
                    }
                    0
                }
                Err(CallError::TimedOut) => continue,
                answer => {
                    let was_open = vault.is_open;
                    self.vaults.swap_remove(index);
                    if was_open {
                        log!("Volume {}: chiave perduta", Short(&volume));
                        self.send(LOCKED, &volume, None);
                        continue;
                    }
                    match answer {
                        Ok(received) if received.kind == owner::FAILED => data[0],
                        _ => Locked::Device as u8,
                    }
                }
            };
            let mut answer = [result; size_of::<Id>() + 1];
            answer[..size_of::<Id>()].copy_from_slice(&volume);
            self.send(UNLOCKED, &answer, None);
        }
    }
}
