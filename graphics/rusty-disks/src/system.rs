//! I servizi veri.

use std::collections::BTreeMap;
use std::fs;
use std::mem::ManuallyDrop;
use std::os::nova::{attach_folder, detach_folder};
use std::thread;
use std::time::{Duration, Instant};

use nova_disk_repair::client::Repairs;
use nova_disk_repair::protocol::{Failure, Reply, Request, Target};
use nova_external_disks::{Area, Disk, Error, ExternalDisks, Format, Label, Refusal, State};
use nova_partition::LINUX_DATA;
use nova_rt::ipc::Channel;
use nova_ui::Options;

use crate::{Contents, Disks, Drive, MINIMUM, SIZE, TITLE, Volume};

/// Dove compare un volume mentre se ne leggono i nomi.
const PLACE: &str = "/volume-da-eliminare";
/// Cartella delle copie di sicurezza.
const BACKUPS: &str = nova_disk_repair::BACKUPS;
/// Nomi da mostrare: degli altri si dice quanti sono.
const MAX_NAMES: usize = 5;
/// Attesa massima perché un volume letto si chiuda.
const CLOSING: Duration = Duration::from_secs(10);

/// Finestra di RustyDisks.
pub fn options() -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| nova_display_client::Size::new(width, height);
    Ok(Options {
        title: TITLE,
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

pub struct System {
    disks: Option<ExternalDisks>,
    /// Assente se il servizio non risponde più.
    repairs: Option<Repairs>,
    /// Nomi già letti dai dischi, per identificativo e collegamento.
    names: BTreeMap<([u8; 16], u32), String>,
}

impl System {
    #[must_use]
    pub fn new(disks: Option<Channel>, repairs: Option<Channel>) -> Self {
        Self {
            disks: disks.map(ExternalDisks),
            repairs: repairs.map(Repairs),
            names: BTreeMap::new(),
        }
    }
}

/// Quello scritto sul disco, oppure la dimensione.
fn name(disks: &ExternalDisks, volume: &nova_external_disks::Volume) -> String {
    match disks.name(&volume.id) {
        Ok(name) if !name.as_str().trim().is_empty() => name.as_str().into(),
        _ => format!("Disco da {}", nova_ui::size(volume.sectors * 512)),
    }
}

fn find(disks: &ExternalDisks, target: &Target) -> Option<nova_external_disks::Volume> {
    let mut volumes = (0..).map_while(|index| disks.volume(index).ok()?);
    volumes.find(|volume| (volume.id, volume.connection) == (target.id, target.connection))
}

/// `None` se il disco non ha una tabella che si può cambiare.
fn free_areas(disks: &ExternalDisks, disk: &Disk) -> Option<Vec<Area>> {
    let mut areas = Vec::new();
    while let Some(area) = disks.free_area(disk, areas.len() as u32).ok()? {
        areas.push(area);
    }
    Some(areas)
}

/// Legge i nomi nella cartella principale.
fn read(disks: &ExternalDisks, target: &Target) -> Contents {
    let Ok(channel) = disks.open(&target.id) else {
        return Contents::Unreadable;
    };
    // Il canale passa alla libreria.
    let channel = ManuallyDrop::new(channel);
    if attach_folder(PLACE, channel.0.raw()).is_err() {
        return Contents::Unreadable;
    }
    let Ok(entries) = fs::read_dir(PLACE) else {
        return Contents::Unreadable;
    };
    let (mut names, mut count, mut has_backups) = (Vec::new(), 0, false);
    for entry in entries {
        let Ok(entry) = entry else {
            return Contents::Unreadable;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        // La crea il sistema stesso.
        if name == "lost+found" {
            continue;
        }
        has_backups |= name == BACKUPS;
        count += 1;
        if names.len() < MAX_NAMES {
            names.push(name);
        }
    }
    Contents::Files {
        names,
        count,
        has_backups,
    }
}

fn failure(error: Error) -> Failure {
    match error {
        Error::Refused(Refusal::Busy) => Failure::Busy,
        Error::Refused(Refusal::Missing | Refusal::Request) => Failure::Missing,
        Error::Refused(Refusal::Unsupported | Refusal::Table) => Failure::Unsupported,
        _ => Failure::Disk,
    }
}

impl Disks for System {
    fn volumes(&mut self) -> Vec<Volume> {
        let Some(disks) = &self.disks else {
            return Vec::new();
        };
        let volumes = (0..).map_while(|index| disks.volume(index).ok()?);
        let volumes = volumes.filter(|volume| volume.state != State::Missing);
        let volumes: Vec<_> = volumes
            .map(|volume| {
                let key = (volume.id, volume.connection);
                // Il nome si trova sul disco: si legge una volta per ogni collegamento.
                let name = self
                    .names
                    .entry(key)
                    .or_insert_with(|| name(disks, &volume));
                Volume {
                    name: name.clone(),
                    target: Target {
                        id: volume.id,
                        connection: volume.connection,
                    },
                    disk: volume.disk,
                    size: volume.sectors * 512,
                    is_supported: volume.kind == LINUX_DATA.0,
                }
            })
            .collect();
        self.names.retain(|key, _| {
            let mut volumes = volumes.iter();
            volumes.any(|volume| (volume.target.id, volume.target.connection) == *key)
        });
        volumes
    }

    fn drives(&mut self) -> Vec<Drive> {
        let Some(disks) = &self.disks else {
            return Vec::new();
        };
        let found = (0..).map_while(|index| disks.disk(index).ok()?);
        found
            .map(|disk| Drive {
                free: free_areas(disks, &disk),
                disk,
            })
            .collect()
    }

    fn create(
        &mut self,
        disk: &Disk,
        area: &Area,
        format: Format,
        label: &Label,
    ) -> Result<(), Failure> {
        let disks = self.disks.as_ref().ok_or(Failure::Disk)?;
        disks
            .create_volume(disk, area, format, label)
            .map_err(failure)
    }

    fn delete(&mut self, target: &Target) -> Result<(), Failure> {
        let disks = self.disks.as_ref().ok_or(Failure::Disk)?;
        // L'utente ha visto questo collegamento del volume, e non un altro.
        let volume = find(disks, target).ok_or(Failure::Missing)?;
        disks.delete_volume(&volume).map_err(failure)
    }

    fn contents(&mut self, target: &Target) -> Contents {
        let Some(disks) = &self.disks else {
            return Contents::Unreadable;
        };
        match find(disks, target).map(|volume| volume.state) {
            // Chiuderlo dopo averlo letto lo toglierebbe a chi lo sta usando.
            Some(State::Active | State::Closing) => return Contents::Busy,
            Some(State::Idle | State::Interrupted) => {}
            _ => return Contents::Unreadable,
        }
        let contents = read(disks, target);
        let _ = detach_folder(PLACE);
        let _ = disks.close(&target.id);
        let start = Instant::now();
        while let Some(State::Active | State::Closing) =
            find(disks, target).map(|volume| volume.state)
            && start.elapsed() < CLOSING
        {
            thread::sleep(Duration::from_millis(5));
        }
        contents
    }

    fn room(&mut self, target: &Target) -> Option<u64> {
        let disks = self.disks.as_ref()?;
        let volume = find(disks, target)?;
        let sectors = disks.room(&volume).ok()?;
        sectors.checked_mul(512)
    }

    fn ask(&mut self, request: &Request) -> Option<Reply> {
        let reply = self.repairs.as_ref()?.ask(request);
        if reply.is_none() {
            // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
            self.repairs = None;
        }
        reply
    }
}
