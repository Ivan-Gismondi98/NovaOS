//! I servizi veri.

use std::collections::BTreeMap;
use std::fs;
use std::mem::ManuallyDrop;
use std::os::nova::{attach_folder, detach_folder};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use nova_app_client::Applications;
use nova_app_protocol::TRASH;
use nova_external_disks::{DiskState, Error, ExternalDisks, Format, Id, Refusal, State, Volume};
use nova_partition::LINUX_DATA;
use nova_rt::ipc::{Channel, Handle};
use nova_ui::Options;

use crate::{Content, Disk, Disks, Label, MINIMUM, SIZE, TITLE};

const NO_ANSWER: &str = "Il disco non risponde.";
const IN_USE: &str =
    "Un altro programma sta usando il disco. Se è RustyDisks, attendi che finisca.";
/// Identificativo di RustyDisks.
const DISKS: &str = "rustydisks";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
const READ_ONLY: &str = "Questo disco si può soltanto leggere.";
/// Attesa massima perché un disco finisca di salvare.
const SAVING: Duration = Duration::from_secs(20);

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

/// Come si usa un disco in questo momento.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    Closed,
    /// Lo usava già un altro programma: chiuderlo spetta a lui.
    Shared,
    Reading,
    Changing,
}

/// Disco mostrato.
#[derive(Debug)]
struct Known {
    id: Id,
    /// Numero del collegamento a cui si riferisce il resto.
    connection: u32,
    name: String,
    is_writable: bool,
    usage: Use,
}

/// Dischi esterni della sessione.
pub struct System {
    service: Option<ExternalDisks>,
    known: BTreeMap<PathBuf, Known>,
    /// Gestore delle applicazioni, a cui si può chiedere soltanto di aprire RustyDisks.
    manager: Option<Applications>,
    /// È collegato un volume di Linux, anche danneggiato.
    has_linux: bool,
    /// Perdite di modifiche di cui si è già detto.
    losses: u32,
}

impl System {
    #[must_use]
    pub fn new(service: Option<Channel>, manager: Option<Channel>) -> Self {
        let mut system = Self {
            service: service.map(ExternalDisks),
            known: BTreeMap::new(),
            manager: manager.map(Applications::new),
            has_linux: false,
            losses: 0,
        };
        // Quelle di prima non riguardano questa finestra.
        system.has_lost_changes();
        system
    }

    fn volumes(&self) -> Vec<Volume> {
        let service = self.service.iter();
        let volumes =
            service.flat_map(|service| (0..).map_while(|index| service.volume(index).ok()?));
        volumes.collect()
    }

    /// Dischi che il sistema non sa leggere, o che sta preparando.
    fn unknown(&self) -> impl Iterator<Item = nova_external_disks::Disk> {
        let service = self.service.iter();
        let disks =
            service.flat_map(|service| (0..).map_while(|index| service.disk(index).ok()?));
        disks.filter(|disk| disk.state != DiskState::Readable)
    }

    fn state(&self, id: &Id) -> Option<State> {
        let volumes = self.volumes();
        let mut volumes = volumes.iter();
        let volume = volumes.find(|volume| volume.id == *id);
        volume.map(|volume| volume.state)
    }

    /// Quello scritto sul disco, oppure la dimensione.
    fn name(&self, volume: &Volume) -> String {
        let service = self.service.as_ref();
        let name = service.and_then(|service| service.name(&volume.id).ok());
        match &name {
            Some(name) if !name.as_str().trim().is_empty() => name.as_str().into(),
            _ => format!("Disco da {}", nova_ui::size(volume.sectors * 512)),
        }
    }

    /// Collega la cartella di un disco che nessuno sta usando per modificarlo.
    fn attach(&mut self, path: &Path, can_change: bool) -> Result<(), Error> {
        let known = self.known.get_mut(path).ok_or(Error::Unavailable)?;
        let service = self.service.as_ref().ok_or(Error::Unavailable)?;
        let channel = if can_change {
            service.open_to_change(&known.id)
        } else {
            service.open(&known.id)
        }?;
        // Il canale passa alla libreria.
        let channel = ManuallyDrop::new(channel);
        attach_folder(path, channel.0.raw()).map_err(|_| Error::Unavailable)?;
        Ok(())
    }

    /// Lascia un disco che solo questo programma usa, e attende che tutto sia salvato.
    fn leave(&mut self, path: &Path) -> Result<(), &'static str> {
        let id = self.known.get(path).ok_or(NO_ANSWER)?.id;
        let _ = detach_folder(path);
        let service = self.service.as_ref().ok_or(NO_ANSWER)?;
        service.close(&id).map_err(|_| NO_ANSWER)?;
        let start = Instant::now();
        loop {
            match self.state(&id) {
                Some(State::Active | State::Closing) if start.elapsed() < SAVING => {
                    thread::sleep(Duration::from_millis(5));
                }
                Some(State::Idle) => return Ok(()),
                _ => return Err(NO_ANSWER),
            }
        }
    }

    fn set(&mut self, path: &Path, usage: Use) {
        if let Some(known) = self.known.get_mut(path) {
            known.usage = usage;
        }
    }

    fn usage(&self, path: &Path) -> Use {
        self.known
            .get(path)
            .map_or(Use::Closed, |known| known.usage)
    }

    fn read_again(&mut self, path: &Path) {
        let usage = if self.attach(path, false).is_ok() {
            Use::Reading
        } else {
            // La prossima lettura riprova.
            Use::Closed
        };
        self.set(path, usage);
    }
}

/// Una cartella che non esiste, diversa per ogni disco e per ogni collegamento.
fn place(disk: &nova_external_disks::Disk) -> PathBuf {
    let name = format!("sconosciuto-{}-{}", disk.number, disk.connection);
    PathBuf::from("/dischi").join(name)
}

/// Cartella in cui compare un disco.
fn folder(id: &Id) -> PathBuf {
    let name: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    PathBuf::from("/dischi").join(name)
}

impl System {
    /// Chiede al gestore delle applicazioni di aprire un programma. `title` è il suo nome per l'utente.
    fn launch(
        &mut self,
        title: &str,
        ask: impl FnOnce(&mut Applications) -> Result<u32, nova_app_client::Error>,
    ) -> Result<(), String> {
        let failed = || format!("{title} non si è aperto. Chiudi qualche applicazione e riprova.");
        let launched = ask(self.manager.as_mut().ok_or_else(failed)?);
        launched.map(drop).map_err(|error| {
            if !matches!(error, nova_app_client::Error::Refused(_)) {
                // Una risposta in ritardo si confonderebbe con la prossima.
                self.manager = None;
            }
            failed()
        })
    }
}

impl Disks for System {
    fn look(&mut self) -> Vec<Disk> {
        // Prima dei volumi: un disco pronto tra le due letture compare in entrambe, invece che in nessuna.
        let mut unknown: Vec<_> = self.unknown().collect();
        let mut volumes = self.volumes();
        self.has_linux = volumes.iter().any(|volume| volume.kind == LINUX_DATA.0);
        volumes.retain(|volume| !matches!(volume.state, State::Failed | State::Unsupported));
        self.known.retain(|path, known| {
            let is_same =
                |volume: &Volume| (volume.id, volume.connection) == (known.id, known.connection);
            let is_there = volumes.iter().any(is_same);
            if !is_there {
                let _ = detach_folder(path);
            }
            is_there
        });
        let mut disks = Vec::new();
        for volume in &volumes {
            let path = folder(&volume.id);
            if !self.known.contains_key(&path) {
                // Il nome si trova sul disco: si legge una volta per ogni collegamento.
                let known = Known {
                    id: volume.id,
                    connection: volume.connection,
                    name: self.name(volume),
                    is_writable: true,
                    usage: Use::Closed,
                };
                self.known.insert(path.clone(), known);
            }
            if let Some(known) = self.known.get(&path) {
                disks.push(Disk {
                    name: known.name.clone(),
                    path,
                    is_writable: known.is_writable,
                    content: Content::Files,
                });
            }
        }
        unknown.retain(|disk| volumes.iter().all(|volume| volume.disk != disk.number));
        disks.extend(unknown.into_iter().map(|disk| Disk {
            name: format!("Disco da {}", nova_ui::size(disk.sectors * 512)),
            path: place(&disk),
            is_writable: false,
            content: if disk.state == DiskState::Preparing {
                Content::Preparing
            } else {
                Content::Unknown
            },
        }));
        disks
    }

    fn open(&mut self, disk: &Disk) -> Result<(), String> {
        let path = &disk.path;
        if self.usage(path) != Use::Closed && fs::read_dir(path).is_ok() {
            return Ok(());
        }
        let known = self.known.get(path).ok_or(NO_ANSWER)?;
        let is_shared = self.state(&known.id).ok_or(NO_ANSWER)? == State::Active;
        let is_shared = is_shared && matches!(known.usage, Use::Closed | Use::Shared);
        let _ = detach_folder(path);
        self.set(path, Use::Closed);
        self.attach(path, false).map_err(|error| match error {
            Error::Refused(Refusal::Busy) => IN_USE,
            _ => NO_ANSWER,
        })?;
        let usage = if is_shared { Use::Shared } else { Use::Reading };
        self.set(path, usage);
        Ok(())
    }

    fn change(&mut self, disk: &Disk) -> Result<(), String> {
        let path = &disk.path;
        self.open(disk)?;
        match self.usage(path) {
            Use::Changing => return Ok(()),
            Use::Shared => return Err("Un altro programma sta usando il disco.".into()),
            Use::Closed | Use::Reading => {}
        }
        self.leave(path)?;
        self.set(path, Use::Closed);
        let attached = self.attach(path, true);
        // Un disco che accetta la richiesta e poi non si apre è di un tipo che il sistema sa soltanto leggere.
        let is_read_only = match attached {
            Ok(()) => fs::read_dir(path).is_err(),
            Err(error) => error == Error::Refused(Refusal::Unsupported),
        };
        if attached.is_ok() && !is_read_only {
            self.set(path, Use::Changing);
            return Ok(());
        }
        let _ = detach_folder(path);
        self.read_again(path);
        if !is_read_only || self.usage(path) == Use::Closed {
            return Err(NO_ANSWER.into());
        }
        if let Some(known) = self.known.get_mut(path) {
            known.is_writable = false;
        }
        Err(READ_ONLY.into())
    }

    fn save(&mut self, disk: &Disk) -> Result<(), String> {
        let path = &disk.path;
        if self.usage(path) != Use::Changing {
            return Ok(());
        }
        let saved = self.leave(path);
        self.set(path, Use::Closed);
        if saved.is_ok() {
            self.read_again(path);
        }
        saved.map_err(Into::into)
    }

    fn prepare(&mut self, disk: &Disk, label: &Label) -> Result<(), String> {
        // Solo un disco che risulta ancora illeggibile, e solo quello mostrato: la richiesta ne indica il collegamento.
        let mut found = self.unknown().filter(|other| place(other) == disk.path);
        let found = found.next().ok_or(NO_ANSWER)?;
        let service = self.service.as_ref().ok_or(NO_ANSWER)?;
        service
            .prepare(&found, Format::ExFat, label)
            .map_err(|error| match error {
                Error::Refused(Refusal::Unsupported) => {
                    "Il disco è protetto dalla scrittura, o troppo piccolo.".into()
                }
                _ => NO_ANSWER.into(),
            })
    }

    fn can_repair(&self) -> bool {
        self.has_linux && self.manager.is_some()
    }

    fn repair(&mut self) -> Result<(), String> {
        self.launch("RustyDisks", |manager| manager.launch(DISKS, TIMEOUT))
    }

    fn show_picture(&mut self, path: &str) -> Result<(), String> {
        self.launch("RustyPhotos", |manager| manager.show_picture(path, TIMEOUT))
    }

    fn has_lost_changes(&mut self) -> bool {
        let service = self.service.as_ref();
        let Some(Ok(losses)) = service.map(ExternalDisks::losses) else {
            return false;
        };
        let is_new = losses.count > self.losses;
        // Il gestore riparte da zero se si interrompe.
        self.losses = losses.count;
        is_new
    }

    fn wants_trash(&mut self) -> bool {
        let page = self.manager.as_mut().map(Applications::page);
        match page {
            Some(Ok(page)) => page.as_deref() == Some(TRASH),
            Some(Err(_)) => {
                self.manager = None;
                false
            }
            None => false,
        }
    }

    fn handle(&self) -> Option<&Handle> {
        self.manager.as_ref().map(Applications::handle)
    }

    fn close(&mut self, disk: &Disk) {
        let usage = self.usage(&disk.path);
        if usage == Use::Closed {
            return;
        }
        let _ = detach_folder(&disk.path);
        self.set(&disk.path, Use::Closed);
        // Chiudere vale per tutti: se lo usava già un altro programma ci pensa lui.
        if usage != Use::Shared
            && let Some(service) = &self.service
            && let Some(known) = self.known.get(&disk.path)
        {
            let _ = service.close(&known.id);
        }
    }
}
