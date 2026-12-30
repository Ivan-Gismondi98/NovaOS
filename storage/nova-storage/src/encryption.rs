//! Volume cifrato: sta tra il driver del disco e il servizio dei file, che vede un disco come gli altri.
//!
//! La chiave resta in questo processo. Chi interpreta i filesystem, la parte più esposta a un disco ostile, non la riceve.

use alloc::vec;
use alloc::vec::Vec;

use nova_block::{Description, PROTOCOL, reply};
use nova_block_client::RemoteDisk;
use nova_disk_server::{Data, Memory, Operation, Server, Step};
use nova_driver::{Error, MAX_CLIENTS, MAX_MESSAGE, Reply, Request};
use nova_encrypted_volume::{
    EncryptedDisk, Error as VolumeError, Header, Replaced, VolumeKey, is_recovery_key,
    read_recovery_key,
};
use nova_file_protocol::owner::{self, Locked};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message, Received, wait};
use nova_rt::log_format;
use nova_rt::memory::{Mapping, SharedMemory};
use nova_vfs::{Disk, DiskError, SECTOR};
use zeroize::Zeroizing;

use crate::{NOT_MOUNTED, NOW, tell};

/// Settori di una sola richiesta.
const LARGEST: usize = 256;

/// Apre il volume e lo serve finché il proprietario non chiude il canale. `content` è quello di [`owner::UNLOCK`].
pub(crate) fn run(owner: &Channel, disk: Channel, content: &[u8]) -> ! {
    match Vault::open(disk, content) {
        Ok(mut vault) => {
            if tell(owner, owner::READY, 0).is_ok() {
                vault.serve(owner);
            }
            nova_rt::exit(0)
        }
        Err(error) => {
            let _ = log_format(format_args!("Volume cifrato non aperto: {error:?}"));
            let _ = tell(owner, owner::FAILED, reason(error) as u8);
            nova_rt::exit(NOT_MOUNTED)
        }
    }
}

/// Ricava la chiave dei dati e la consegna al proprietario. `content` è quello di [`owner::DERIVE`].
pub(crate) fn derive(owner: &Channel, disk: Channel, content: &[u8]) -> ! {
    deliver(owner, open(disk, content).map(|(_, _, key)| key))
}

/// Cambia la frase, e poi consegna la chiave dei dati come [`derive`]. `content` è quello di [`owner::CHANGE`].
pub(crate) fn change(owner: &Channel, disk: Channel, content: &[u8]) -> ! {
    deliver(owner, replace(disk, content))
}

fn deliver(owner: &Channel, key: Result<VolumeKey, VolumeError>) -> ! {
    let code = match key {
        Ok(key) => {
            let mut message = Message {
                protocol: owner::PROTOCOL,
                kind: owner::READY,
                data: key.as_bytes(),
                ..Message::default()
            };
            u32::from(owner.send(&mut message, NOW).is_err())
        }
        Err(error) => {
            let _ = log_format(format_args!("Frase non accettata: {error:?}"));
            let _ = tell(owner, owner::FAILED, reason(error) as u8);
            NOT_MOUNTED
        }
    };
    nova_rt::exit(code)
}

/// Legge l'intestazione e ottiene la chiave dei dati.
fn open(disk: Channel, content: &[u8]) -> Result<(RemoteDisk, Header, VolumeKey), VolumeError> {
    let (memory, secret) = content
        .split_first_chunk()
        .ok_or(VolumeError::WrongSecret)?;
    let mut disk = RemoteDisk::new(disk).map_err(|_| VolumeError::Device)?;
    let header = Header::read(&mut disk)?;
    let memory = u32::from_le_bytes(*memory);
    let key = if memory == 0 {
        let key = secret.try_into().map_err(|_| VolumeError::WrongSecret)?;
        let key = VolumeKey::from_bytes(key);
        if !header.accepts(&key)? {
            return Err(VolumeError::WrongSecret);
        }
        key
    } else {
        let typed = header.unlock(&mut disk, secret, memory);
        // Una chiave di recupero si può scrivere anche in minuscolo o senza trattini.
        let recovery = str::from_utf8(secret).ok().and_then(read_recovery_key);
        match (typed, recovery) {
            (Err(VolumeError::WrongSecret), Some(recovery)) if recovery.as_bytes() != secret => {
                header.unlock(&mut disk, recovery.as_bytes(), memory)?
            }
            (result, _) => result?,
        }
    };
    Ok((disk, header, key))
}

fn replace(disk: Channel, content: &[u8]) -> Result<VolumeKey, VolumeError> {
    let (memory, content) = content
        .split_first_chunk()
        .ok_or(VolumeError::WrongSecret)?;
    let memory = u32::from_le_bytes(*memory);
    let (length, secrets) = content.split_first().ok_or(VolumeError::WrongSecret)?;
    let (current, new) = secrets
        .split_at_checked((*length).into())
        .ok_or(VolumeError::WrongSecret)?;
    let mut disk = RemoteDisk::new(disk).map_err(|_| VolumeError::Device)?;
    let mut header = Header::read(&mut disk)?;
    let mut change = |current: &[u8], replaced| {
        let random = |data: &mut [u8]| nova_rt::random(data).map_err(|_| DiskError);
        header.replace(&mut disk, current, new, replaced, memory, random)
    };
    // Con la chiave di recupero si toglie la frase dimenticata. Una frase non può essere scritta come una chiave.
    let text = str::from_utf8(current).ok();
    let typed = if text.is_some_and(is_recovery_key) {
        change(current, Replaced::Others)
    } else {
        change(current, Replaced::Same)
    };
    let key = match (typed, text.and_then(read_recovery_key)) {
        (Err(VolumeError::WrongSecret), Some(recovery)) if recovery.as_bytes() != current => {
            change(recovery.as_bytes(), Replaced::Others)?
        }
        (result, _) => result?,
    };
    let _ = nova_rt::log("Frase dei dati cambiata");
    Ok(key)
}

fn reason(error: VolumeError) -> Locked {
    match error {
        VolumeError::WrongSecret => Locked::Secret,
        VolumeError::Damaged | VolumeError::TooSmall => Locked::Damaged,
        VolumeError::NotEncrypted | VolumeError::Unsupported => Locked::Unsupported,
        VolumeError::Memory => Locked::Memory,
        VolumeError::ReadOnly | VolumeError::Device => Locked::Device,
    }
}

/// Memoria di un client, che questo processo raggiunge come la propria.
struct Mapped;

impl Memory for Mapped {
    type Place = Mapping;

    fn attach(&mut self, _: &SharedMemory, mapping: Mapping) -> Result<Option<Mapping>, Error> {
        Ok(Some(mapping))
    }

    fn detach(&mut self, _: Mapping) -> Result<(), Error> {
        Ok(())
    }
}

struct Vault {
    key: VolumeKey,
    disk: EncryptedDisk<RemoteDisk>,
    server: Server<Mapped>,
    clients: [Option<Channel>; MAX_CLIENTS],
    buffer: Zeroizing<Vec<u8>>,
}

impl Vault {
    fn open(disk: Channel, content: &[u8]) -> Result<Self, VolumeError> {
        let (mut disk, mut header, key) = open(disk, content)?;
        // Solo dopo la frase giusta: chi non la conosce non deve far scrivere nulla.
        if header.needs_repair() && !Disk::is_read_only(&disk) {
            header.repair(&mut disk, |data| {
                nova_rt::random(data).map_err(|_| DiskError)
            })?;
            let _ = nova_rt::log("Volume cifrato: riscritta una copia delle chiavi");
        }
        Ok(Self {
            disk: EncryptedDisk::new(disk, &header, &key)?,
            key,
            server: Server::new(Mapped),
            clients: [const { None }; MAX_CLIENTS],
            buffer: Zeroizing::new(vec![0; LARGEST * SECTOR]),
        })
    }

    fn serve(&mut self, owner: &Channel) {
        loop {
            let clients = self.clients.iter().flatten().map(|client| &client.0);
            let handles: Vec<_> = core::iter::once(&owner.0).chain(clients).collect();
            if wait(&handles, None).is_err() {
                nova_rt::yield_now();
            }
            match owner.receive(&mut [], NOW) {
                Ok(received) => self.answer_owner(received),
                Err(CallError::TimedOut) => {}
                Err(_) => return,
            }
            for client in 0..MAX_CLIENTS {
                if self.answer(client).is_none() {
                    self.clients[client] = None;
                    // Scollegare una memoria di questo processo riesce sempre.
                    let _ = self.server.disconnect(client);
                }
            }
        }
    }

    fn answer_owner(&mut self, received: Received) {
        let [Some(channel), ..] = received.handles else {
            return;
        };
        match (received.protocol, received.kind) {
            (owner::PROTOCOL, owner::CLIENT) => {
                // Senza posto il canale si chiude.
                if let Some(place) = self.clients.iter_mut().find(|client| client.is_none()) {
                    *place = Some(Channel(channel));
                }
            }
            (owner::PROTOCOL, owner::DISK) if self.replace_disk(Channel(channel)).is_err() => {
                let _ = nova_rt::log("Il disco tornato non ha lo stesso volume cifrato");
            }
            _ => {}
        }
    }

    /// Il disco è tornato: potrebbe essere un altro, quindi deve avere la stessa chiave.
    fn replace_disk(&mut self, disk: Channel) -> Result<(), VolumeError> {
        let mut disk = RemoteDisk::new(disk).map_err(|_| VolumeError::Device)?;
        let header = Header::read(&mut disk)?;
        if !header.accepts(&self.key)? {
            return Err(VolumeError::WrongSecret);
        }
        self.disk = EncryptedDisk::new(disk, &header, &self.key)?;
        Ok(())
    }

    /// Esegue al massimo una richiesta. `None` se il client va scollegato.
    fn answer(&mut self, client: usize) -> Option<()> {
        let Some(channel) = &self.clients[client] else {
            return Some(());
        };
        let mut data = [0; MAX_MESSAGE];
        let received = match channel.receive(&mut data, NOW) {
            Ok(received) if received.protocol == PROTOCOL => received,
            Err(CallError::TimedOut) => return Some(()),
            _ => return None,
        };
        let free = self.clients.iter().position(Option::is_none);
        let request = Request {
            client,
            protocol: received.protocol,
            kind: received.kind,
            length: received.length,
            handles: received.handles,
            free,
        };
        let description = Description {
            sectors: self.disk.sectors(),
            largest: LARGEST as u32,
            read_only: self.disk.is_read_only(),
            block: self.disk.block(),
        };
        let mut answer = match self.server.handle(request, &mut data, description).ok()? {
            Step::Reply(reply) => reply,
            Step::Execute(operation) => Reply::new(match self.execute(client, operation) {
                Ok(()) => reply::DONE,
                Err(DiskError) => reply::FAILED,
            }),
        };
        let mut shared = None;
        if let Some(free) = free.filter(|_| answer.share) {
            let [near, far] = Channel::pair().ok()?;
            answer.handles[0] = Some(far.0);
            shared = Some((free, near));
        }
        let mut message = Message {
            protocol: PROTOCOL,
            kind: answer.kind,
            data: &data[..answer.length],
            handles: answer.handles,
        };
        let channel = self.clients[client].as_ref()?;
        let is_sent = channel.send(&mut message, NOW).is_ok();
        if let Some((free, near)) = shared {
            self.clients[free] = Some(near);
        }
        is_sent.then_some(())
    }

    fn execute(&mut self, client: usize, operation: Operation) -> Result<(), DiskError> {
        let memory = self.server.place(client);
        match operation {
            Operation::Read { sector, data } => {
                let part = part(&mut self.buffer, data)?;
                self.disk.read(sector, part)?;
                memory.ok_or(DiskError)?.write(data.offset as usize, part);
                Ok(())
            }
            Operation::Write { sector, data } => {
                let part = part(&mut self.buffer, data)?;
                memory.ok_or(DiskError)?.read(data.offset as usize, part);
                self.disk.write(sector, part)
            }
            Operation::Flush => self.disk.flush(),
        }
    }
}

fn part(buffer: &mut [u8], data: Data) -> Result<&mut [u8], DiskError> {
    buffer.get_mut(..data.length as usize).ok_or(DiskError)
}
