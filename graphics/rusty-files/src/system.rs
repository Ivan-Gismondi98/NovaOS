//! I servizi veri.

use std::collections::BTreeMap;
use std::fs;
use std::mem::ManuallyDrop;
use std::os::nova::{attach_folder, detach_folder};
use std::path::PathBuf;

use nova_external_disks::{ExternalDisks, Id, State, Volume};
use nova_rt::ipc::Channel;
use nova_ui::Options;

use crate::{Disk, Disks, MINIMUM, SIZE, TITLE, text};

/// Finestra di RustyFiles.
pub fn options() -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| nova_display_client::Size::new(width, height);
    Ok(Options {
        title: TITLE,
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

/// Dischi esterni della sessione.
pub struct System {
    service: Option<ExternalDisks>,
    /// Identificativo di ogni disco mostrato, e se lo ha aperto questo programma.
    known: BTreeMap<PathBuf, (Id, bool)>,
}

impl System {
    #[must_use]
    pub fn new(service: Option<Channel>) -> Self {
        Self {
            service: service.map(ExternalDisks),
            known: BTreeMap::new(),
        }
    }

    fn volumes(&self) -> Vec<Volume> {
        let service = self.service.iter();
        let volumes =
            service.flat_map(|service| (0..).map_while(|index| service.volume(index).ok()?));
        let is_usable =
            |volume: &Volume| !matches!(volume.state, State::Failed | State::Unsupported);
        volumes.filter(is_usable).collect()
    }
}

/// Cartella in cui compare un disco.
fn folder(id: &Id) -> PathBuf {
    let name: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    PathBuf::from("/dischi").join(name)
}

impl Disks for System {
    fn look(&mut self) -> Vec<Disk> {
        let volumes = self.volumes();
        let folders: Vec<_> = volumes.iter().map(|volume| folder(&volume.id)).collect();
        self.known.retain(|path, _| {
            let is_there = folders.contains(path);
            if !is_there {
                let _ = detach_folder(path);
            }
            is_there
        });
        let disks = volumes.iter().zip(folders).map(|(volume, path)| Disk {
            // Il nome scritto nel disco non è ancora noto al sistema.
            name: format!("Disco da {}", text::size(volume.sectors * 512)),
            path,
        });
        disks.collect()
    }

    fn open(&mut self, disk: &Disk) -> Result<(), String> {
        const NO_ANSWER: &str = "Il disco non risponde.";
        if self.known.contains_key(&disk.path) && fs::read_dir(&disk.path).is_ok() {
            return Ok(());
        }
        let volumes = self.volumes();
        let mut volumes = volumes.iter();
        let volume = volumes.find(|volume| folder(&volume.id) == disk.path);
        let volume = volume.ok_or(NO_ANSWER)?;
        let service = self.service.as_ref().ok_or(NO_ANSWER)?;
        let is_first = volume.state != State::Active;
        let _ = detach_folder(&disk.path);
        let channel = service.open(&volume.id).map_err(|_| NO_ANSWER)?;
        // Il canale passa alla libreria.
        let channel = ManuallyDrop::new(channel);
        attach_folder(&disk.path, channel.0.raw()).map_err(|_| NO_ANSWER)?;
        self.known.insert(disk.path.clone(), (volume.id, is_first));
        Ok(())
    }

    fn close(&mut self, disk: &Disk) {
        let Some((id, is_first)) = self.known.remove(&disk.path) else {
            return;
        };
        let _ = detach_folder(&disk.path);
        // Chiudere vale per tutti: se lo usava già un altro programma ci pensa lui.
        if is_first && let Some(service) = &self.service {
            let _ = service.close(&id);
        }
    }
}
