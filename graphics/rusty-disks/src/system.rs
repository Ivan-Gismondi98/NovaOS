//! I servizi veri.

use std::collections::BTreeMap;

use nova_disk_repair::client::Repairs;
use nova_disk_repair::protocol::{Reply, Request, Target};
use nova_external_disks::{ExternalDisks, State};
use nova_partition::LINUX_DATA;
use nova_rt::ipc::Channel;
use nova_ui::Options;

use crate::{Disks, MINIMUM, SIZE, TITLE, Volume};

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

    fn room(&mut self, target: &Target) -> Option<u64> {
        let disks = self.disks.as_ref()?;
        let mut volumes = (0..).map_while(|index| disks.volume(index).ok()?);
        let volume = volumes.find(|volume| volume.id == target.id)?;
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
