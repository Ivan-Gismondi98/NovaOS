//! Gestore dei volumi e cartelle del volume di sistema.

use core::time::Duration;

use nova_program::files::Access;
use nova_rt::ipc::Channel;
use nova_rt::process::Priority;
use nova_volumes::{
    ADD_DISK, DISK_LOST, DISK_READY, Id, MAX_OPEN, OPEN, OPENED, OpenRequest, PROTOCOL, REFUSED,
    Refusal, SET_PROGRAM, Volume,
};

use crate::Problem;
use crate::child::Child;
use crate::resources::Resources;

/// Pagine del gestore, comprese quelle dei servizi dei file.
pub(crate) const PAGES: u64 = 3600;
const STACK_PAGES: u32 = 64;
/// Supera il tempo che il gestore concede ai servizi dei file.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(15);

pub(crate) struct Volumes(pub(crate) Child, Id);

impl Volumes {
    pub(crate) fn start(resources: &Resources, disk: Channel) -> Result<Self, Problem> {
        let id = resources.volume.ok_or(Problem::Missing("volume="))?.0;
        let manager = Child::start(
            "gestore dei volumi",
            resources.program("volumi")?,
            (PAGES, STACK_PAGES),
            Priority::Inherited,
            PROTOCOL,
            CLOSE_TIMEOUT,
        )?;
        // Due argomenti che il servizio dei file non usa.
        manager.send(SET_PROGRAM, &[0; 16], Some(resources.share("file")?))?;
        let volumes = Self(manager, id);
        volumes
            .0
            .send(ADD_DISK, &0_u32.to_le_bytes(), Some(disk.0))?;
        volumes.answer(DISK_READY)?;
        Ok(volumes)
    }

    /// Attende la risposta indicata.
    fn answer(&self, expected: u32) -> Result<Option<Channel>, Problem> {
        let mut data = [0; Volume::LENGTH];
        let received = self.0.receive(&mut data)?;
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

    /// Apre una cartella del volume di sistema.
    pub(crate) fn open(&self, access: Access, path: &str) -> Result<Channel, Problem> {
        let request = OpenRequest {
            id: self.1,
            access,
            path: path.as_bytes(),
        };
        let mut buffer = [0; MAX_OPEN];
        let data = request.encode(&mut buffer).ok_or(Problem::Reply)?;
        self.0.send(OPEN, data, None)?;
        self.answer(OPENED)?.ok_or(Problem::Reply)
    }

    pub(crate) fn check(&self) -> Result<(), Problem> {
        match self.0.news(&mut [0; Volume::LENGTH])? {
            Some(received) if received.kind == DISK_LOST => Err(Problem::DiskLost),
            Some(_) => Err(Problem::Reply),
            None => Ok(()),
        }
    }
}
