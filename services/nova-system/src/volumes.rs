//! Gestore dei volumi e cartelle del volume di sistema.

use core::time::Duration;

use nova_partition::Guid;
use nova_program::files::Access;
use nova_rt::ipc::Channel;
use nova_rt::process::Priority;
use nova_sealed_volume::Seal;
use nova_volumes::{
    ADD_DISK, DISK_LOST, DISK_READY, Id, MAX_OPEN, OPEN, OPENED, OpenRequest, PROTECT, PROTOCOL,
    REFUSED, Refusal, SET_PROGRAM, UNLOCK, UNLOCKED, Volume,
};
use zeroize::Zeroizing;

use crate::Problem;
use nova_startup::Child;
use nova_startup::Resources;

/// Pagine del gestore, comprese quelle dei servizi dei file.
pub(crate) const PAGES: u64 = 9100;
/// Pagine del processo che tiene la chiave dei dati cifrati.
pub(crate) const VAULT_PAGES: u64 = 1200;
const STACK_PAGES: u32 = 64;
/// Supera il tempo che il gestore concede ai servizi dei file.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(15);

/// Cartelle che ogni versione del sistema porta con sé. Le altre restano da una versione all'altra.
const SYSTEM_FOLDERS: [&str; 6] = [
    "servizi",
    PROGRAMS,
    "aggiornamenti",
    "sfondi",
    "suoni",
    "voce",
];
pub(crate) const PROGRAMS: &str = "programmi";
/// Applicazioni installate dagli utenti.
pub(crate) const APPLICATIONS: &str = "programmi/applicazioni";

pub(crate) struct Volumes {
    pub(crate) manager: Child,
    system: Id,
    data: Id,
    /// I dati sono cifrati e nessuno ha ancora dato la frase: si aprono solo le cartelle del sistema.
    pub(crate) is_locked: bool,
}

/// Chiave dei dati cifrati.
pub(crate) type Key = Zeroizing<[u8; 64]>;

impl Volumes {
    /// `system` e `data` possono essere lo stesso volume. Se sono due, quello del sistema si controlla con `seal`, e quello
    /// dei dati può essere cifrato: allora si apre con `key`.
    pub(crate) fn start(
        resources: &Resources,
        disk: Channel,
        system: Guid,
        data: Guid,
        seal: Option<Seal>,
        key: Option<&Key>,
    ) -> Result<Self, Problem> {
        let manager = Child::start(
            "gestore dei volumi",
            resources.program("volumi")?,
            (PAGES + key.map_or(0, |_| VAULT_PAGES), STACK_PAGES),
            Priority::Inherited,
            PROTOCOL,
            CLOSE_TIMEOUT,
        )?;
        // Due argomenti che il servizio dei file non usa.
        manager.send(SET_PROGRAM, &[0; 16], Some(resources.share("file")?))?;
        let mut volumes = Self {
            manager,
            system: system.0,
            data: data.0,
            is_locked: false,
        };
        volumes
            .manager
            .send(ADD_DISK, &0_u32.to_le_bytes(), Some(disk.0))?;
        volumes.answer(DISK_READY)?;
        if volumes.are_separate() {
            // Nessun programma, nemmeno il servizio dei file, può alterare il sistema in uso.
            // Una versione che non dice come controllarlo è stata preparata male, oppure alterata.
            let seal = seal.ok_or(Problem::Missing("sistema="))?;
            let request = [&volumes.system[..], &seal.encode()].concat();
            volumes.manager.send(PROTECT, &request, None)?;
            if let Some(key) = key {
                volumes.unlock(key)?;
            }
            // Un volume dei dati rovinato lo segnala chi lo usa per primo.
            volumes.is_locked = matches!(
                volumes.open(Access::READ, ""),
                Err(Problem::Refused(Refusal::Locked))
            );
        }
        Ok(volumes)
    }

    fn unlock(&self, key: &Key) -> Result<(), Problem> {
        let mut request = Zeroizing::new([0; 16 + 4 + 64]);
        request[..16].copy_from_slice(&self.data);
        request[20..].copy_from_slice(&key[..]);
        self.manager.send(UNLOCK, &request[..], None)?;
        let mut answer = [0; Volume::LENGTH];
        let received = self.manager.receive(&mut answer)?;
        match (received.kind, answer[16]) {
            (UNLOCKED, 0) => Ok(()),
            (UNLOCKED, _) => Err(Problem::Refused(Refusal::Locked)),
            _ => Err(Problem::Reply),
        }
    }

    /// Attende la risposta indicata.
    fn answer(&self, expected: u32) -> Result<Option<Channel>, Problem> {
        let mut data = [0; Volume::LENGTH];
        let received = self.manager.receive(&mut data)?;
        match received.kind {
            REFUSED => Err(Refusal::from_byte(data[0]).map_or(Problem::Reply, Problem::Refused)),
            DISK_LOST => Err(Problem::DiskLost),
            kind if kind == expected => {
                let [handle, ..] = received.handles;
                Ok(handle.map(Channel))
            }
            _ => Err(Problem::Reply),
        }
    }

    /// Vero se la cartella arriva con il sistema, e non con i dati.
    pub(crate) fn is_of_system(path: &str) -> bool {
        SYSTEM_FOLDERS.contains(&path)
    }

    /// Vero se le applicazioni non stanno nel volume dei programmi del sistema.
    pub(crate) fn are_separate(&self) -> bool {
        self.system != self.data
    }

    /// Apre una cartella, del sistema o dei dati.
    pub(crate) fn open(&self, access: Access, path: &str) -> Result<Channel, Problem> {
        let request = OpenRequest {
            id: if Self::is_of_system(path) {
                self.system
            } else {
                self.data
            },
            access,
            path: path.as_bytes(),
        };
        let mut buffer = [0; MAX_OPEN];
        let data = request.encode(&mut buffer).ok_or(Problem::Reply)?;
        self.manager.send(OPEN, data, None)?;
        self.answer(OPENED)?.ok_or(Problem::Reply)
    }

    pub(crate) fn check(&self) -> Result<(), Problem> {
        match self.manager.news(&mut [0; Volume::LENGTH])? {
            Some(received) if received.kind == DISK_LOST => Err(Problem::DiskLost),
            Some(_) => Err(Problem::Reply),
            None => Ok(()),
        }
    }
}
