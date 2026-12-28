//! Il servizio: un lavoro alla volta in un thread, e risposte immediate a chi lo segue.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use nova_audit_log::date::Date;
use nova_ext4_check::{Damage, Error, Loss, Losses, Overlay, Problem};
use nova_filesystem::Ext4FileSystem;
use nova_vfs::{Disk, DiskError, FileSystem, Name};

use crate::folder::{Folder, sync};
use crate::protocol::{
    Backups, Destination, Entry, Failure, PathList, Phase, Preview, Reply, Request, Rescue, State,
    Target,
};

/// Cartella delle copie di sicurezza di NOVA OS, come in `nova-backup-agent`.
pub const BACKUPS: &str = "Copie NOVA OS";
/// Cartelle o rapporti con lo stesso nome, tra cui se ne cerca uno libero.
const MAX_NAMES: u32 = 10_000;

/// Accesso ai dischi e alle cartelle.
pub trait Places: Send + 'static {
    type Disk: Disk + Send;

    /// Prende un volume, che da allora nessun altro usa.
    fn take(&mut self, target: &Target) -> Result<Self::Disk, Failure>;

    /// Allunga il volume preso, che poi è di nuovo preso.
    fn extend(&mut self, disk: Self::Disk, sectors: u64) -> Result<Self::Disk, Failure>;

    /// Lascia il volume preso, che non si usa più.
    fn release(&mut self);

    /// Cartella in cui creare quella del recupero, che deve trovarsi su un disco diverso da quello preso.
    fn open(&mut self, destination: &Destination) -> Result<PathBuf, Failure>;

    /// Rende permanente ciò che è stato scritto, e lascia la destinazione.
    fn close(&mut self) -> Result<(), Failure>;

    /// Cartella dei rapporti, mai sul disco preso.
    fn reports(&self) -> PathBuf;
}

enum Command {
    Examine(Target),
    Rescue(Destination),
    Repair,
    Preview(u32),
    Eliminate(Loss),
    Extend(u64),
    Close,
}

#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    must_stop: AtomicBool,
}

#[derive(Default)]
struct Status {
    state: State,
    losses: Vec<Loss>,
    /// Rapporto delle eliminazioni e cartella dell'ultimo recupero.
    report: String,
    folder: String,
    /// Esami e biglietti finora.
    count: u32,
}

impl Shared {
    fn status(&self) -> MutexGuard<'_, Status> {
        // Ogni modifica è completa: un errore in un altro punto non la rovina.
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Risponde alle richieste.
pub struct Service {
    shared: Arc<Shared>,
    commands: Option<Sender<Command>>,
    worker: Option<JoinHandle<()>>,
}

impl Service {
    pub fn new<P: Places>(places: P) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let (commands, received) = channel();
        let worker = Worker {
            places,
            disk: None,
            shared: Arc::clone(&shared),
            report: None,
        };
        let worker = thread::Builder::new().spawn(move || worker.run(&received))?;
        Ok(Self {
            shared,
            commands: Some(commands),
            worker: Some(worker),
        })
    }

    /// `None` se il lavoro si è interrotto per un errore del programma: il servizio non può più continuare.
    pub fn answer(&self, request: &Request) -> Option<Reply> {
        if self.worker.as_ref().is_none_or(JoinHandle::is_finished) {
            return None;
        }
        Some(self.reply(request).unwrap_or_else(Reply::Failed))
    }

    fn reply(&self, request: &Request) -> Result<Reply, Failure> {
        let mut status = self.shared.status();
        let status = &mut *status;
        match *request {
            Request::State => return Ok(Reply::State(status.state)),
            Request::Loss { examination, index } => {
                return Ok(Reply::Loss(Entry::from(status.loss(examination, index)?)));
            }
            Request::Path {
                examination,
                index,
                list,
                place,
            } => {
                let loss = status.loss(examination, index)?;
                let paths = match (list, &loss.damage) {
                    (PathList::Own, _) => &loss.paths[..],
                    (PathList::Shared, Damage::Shared { with, .. }) => with,
                    (PathList::Shared, _) => &[],
                };
                let path = paths.get(place as usize).ok_or(Failure::Request)?;
                return Ok(Reply::Path {
                    is_whole: path.is_whole,
                    bytes: path.bytes.clone(),
                });
            }
            Request::Report => return Ok(Reply::Text(status.report.clone())),
            Request::Folder => return Ok(Reply::Text(status.folder.clone())),
            Request::Stop => {
                if matches!(
                    status.state.phase,
                    Phase::Examining | Phase::Rescuing | Phase::Previewing
                ) {
                    self.shared.must_stop.store(true, Ordering::Relaxed);
                }
                return Ok(Reply::Done);
            }
            _ => {}
        }

        let phase = status.state.phase;
        if !matches!(phase, Phase::Idle | Phase::Ready) {
            return Err(Failure::Busy);
        }
        if phase == Phase::Idle && !matches!(request, Request::Examine(_) | Request::Close) {
            return Err(Failure::Request);
        }
        let (next, command) = match *request {
            Request::Examine(target) => {
                *status = Status {
                    count: status.count,
                    ..Status::default()
                };
                (Phase::Examining, Command::Examine(target))
            }
            Request::Rescue(destination) => {
                (status.state.rescue, status.state.copied) = (None, 0);
                status.folder.clear();
                (Phase::Rescuing, Command::Rescue(destination))
            }
            Request::Repair => (Phase::Repairing, Command::Repair),
            Request::Preview { examination, index } => {
                let loss = status.loss(examination, index)?;
                // Senza il registro le modifiche in sospeso non si possono completare.
                if status.state.is_pending && loss.damage != Damage::Journal {
                    return Err(Failure::Request);
                }
                (Phase::Previewing, Command::Preview(index))
            }
            Request::Eliminate { ticket } => {
                let preview = status.state.preview;
                let preview = preview.filter(|preview| preview.ticket == ticket);
                let index = preview.ok_or(Failure::Changed)?.index;
                let loss = status.loss(status.state.examination, index)?.clone();
                (Phase::Eliminating, Command::Eliminate(loss))
            }
            Request::Extend { sectors } => {
                if status.state.examination == 0 {
                    return Err(Failure::Changed);
                }
                if status.state.problems != 0 {
                    return Err(Failure::Request);
                }
                (Phase::Extending, Command::Extend(sectors))
            }
            Request::Close => {
                *status = Status {
                    count: status.count,
                    ..Status::default()
                };
                (Phase::Idle, Command::Close)
            }
            _ => return Err(Failure::Request),
        };
        // Una conferma vale solo per l'ultima cosa mostrata.
        status.state.preview = None;
        status.state.failure = None;
        status.state.phase = next;
        self.shared.must_stop.store(false, Ordering::Relaxed);
        let commands = self.commands.as_ref().ok_or(Failure::Request)?;
        commands.send(command).map_err(|_| Failure::Request)?;
        Ok(Reply::Done)
    }
}

impl Drop for Service {
    /// Un lavoro che scrive sul disco danneggiato arriva in fondo; gli altri si fermano.
    fn drop(&mut self) {
        self.shared.must_stop.store(true, Ordering::Relaxed);
        self.commands = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Status {
    fn loss(&self, examination: u32, index: u32) -> Result<&Loss, Failure> {
        if examination == 0 || examination != self.state.examination {
            return Err(Failure::Changed);
        }
        self.losses.get(index as usize).ok_or(Failure::Request)
    }

    fn next(&mut self) -> u32 {
        // Lo zero significa «nessuno».
        self.count = self.count.wrapping_add(1).max(1);
        self.count
    }
}

/// Disco le cui letture si possono interrompere.
struct Stoppable<'a, D> {
    disk: &'a mut D,
    must_stop: &'a AtomicBool,
}

impl<D: Disk> Disk for Stoppable<'_, D> {
    fn sectors(&self) -> u64 {
        self.disk.sectors()
    }

    fn is_read_only(&self) -> bool {
        self.disk.is_read_only()
    }

    fn block(&self) -> u32 {
        self.disk.block()
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        if self.must_stop.load(Ordering::Relaxed) {
            return Err(DiskError);
        }
        self.disk.read(sector, target)
    }

    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), DiskError> {
        Err(DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

/// Disco che sembra già lungo `sectors` settori, ma si può solo leggere fin dove arriva.
struct Longer<'a, D> {
    disk: &'a mut D,
    sectors: u64,
}

impl<D: Disk> Disk for Longer<'_, D> {
    fn sectors(&self) -> u64 {
        self.sectors
    }

    fn is_read_only(&self) -> bool {
        self.disk.is_read_only()
    }

    fn block(&self) -> u32 {
        self.disk.block()
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.disk.read(sector, target)
    }

    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), DiskError> {
        Err(DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

/// Secondi dal 1970.
fn now() -> u64 {
    let elapsed = SystemTime::UNIX_EPOCH.elapsed();
    elapsed.map_or(0, |time| time.as_secs())
}

fn date() -> Date {
    Date(Some(Duration::from_secs(now())))
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        match error {
            Error::Disk => Self::Disk,
            Error::Damaged => Self::Damaged,
            Error::Unsupported => Self::Unsupported,
            Error::ReadOnly => Self::ReadOnly,
            Error::Changed | Error::Unrepaired => Self::Changed,
            Error::Full => Self::Full,
            Error::Target(_) => Self::Destination,
        }
    }
}

struct Worker<P: Places> {
    places: P,
    disk: Option<P::Disk>,
    shared: Arc<Shared>,
    /// Rapporto delle eliminazioni su questo volume.
    report: Option<PathBuf>,
}

impl<P: Places> Worker<P> {
    fn run(mut self, commands: &Receiver<Command>) {
        while let Ok(command) = commands.recv() {
            self.perform(command);
        }
        self.release();
    }

    fn release(&mut self) {
        if self.disk.take().is_some() {
            self.places.release();
        }
        self.report = None;
    }

    fn perform(&mut self, command: Command) {
        let (result, must_examine) = match command {
            Command::Close => return self.release(),
            Command::Examine(target) => {
                self.release();
                match self.places.take(&target) {
                    Ok(disk) => self.disk = Some(disk),
                    Err(failure) => {
                        let mut status = self.shared.status();
                        status.state.failure = Some(failure);
                        status.state.phase = Phase::Idle;
                        return;
                    }
                }
                (Ok(()), true)
            }
            Command::Rescue(destination) => (self.rescue(&destination), false),
            Command::Repair => (self.repair(), true),
            Command::Preview(index) => {
                let result = self.preview(index);
                // Ciò che l'utente vedeva non corrisponde più.
                (result, result == Err(Failure::Changed))
            }
            Command::Eliminate(loss) => (self.eliminate(loss), true),
            Command::Extend(sectors) => {
                let result = self.extend(sectors);
                if self.disk.is_none() {
                    let mut status = self.shared.status();
                    status.state.failure = result.err();
                    status.state.phase = Phase::Idle;
                    return;
                }
                (result, true)
            }
        };
        let examined = if must_examine {
            self.shared.status().state.phase = Phase::Examining;
            self.examine()
        } else {
            Ok(())
        };
        let mut status = self.shared.status();
        // Un secondo errore di solito dipende dal primo.
        status.state.failure = result.and(examined).err();
        status.state.phase = Phase::Ready;
    }

    /// Lavoro che legge soltanto. Se è stato interrotto il risultato, anche buono, può non essere completo.
    fn read<T>(
        &mut self,
        work: impl FnOnce(&mut Stoppable<'_, P::Disk>) -> Result<T, Error>,
    ) -> Result<T, Failure> {
        let must_stop = &self.shared.must_stop;
        let disk = self.disk.as_mut().ok_or(Failure::Request)?;
        let result = work(&mut Stoppable { disk, must_stop });
        if must_stop.load(Ordering::Relaxed) {
            return Err(Failure::Stopped);
        }
        Ok(result?)
    }

    fn examine(&mut self) -> Result<(), Failure> {
        {
            let mut status = self.shared.status();
            status.losses.clear();
            let state = &mut status.state;
            (state.examination, state.problems, state.losses) = (0, 0, 0);
            state.is_short = false;
        }
        let (report, losses) = self.read(|disk| {
            let report = nova_ext4_check::examine(disk)?;
            let losses = if report.is_repairable() && !report.problems().contains(&Problem::Pending)
            {
                Losses::default()
            } else {
                nova_ext4_check::losses(disk, now)?
            };
            Ok((report, losses))
        })?;
        let backups = self.read(|disk| Ok(find_backups(disk)))?;
        let is_short = report.total() == 0
            && match self.read(|disk| {
                Ok(nova_ext4_check::is_short(disk)?
                    && nova_ext4_check::plan_growth(disk)?.is_some())
            }) {
                Err(Failure::Stopped) => return Err(Failure::Stopped),
                // Se non può crescere non manca nulla.
                is_short => is_short.unwrap_or(false),
            };
        let mut status = self.shared.status();
        let examination = status.next();
        let state = &mut status.state;
        state.examination = examination;
        state.problems = report.total().try_into().unwrap_or(u32::MAX);
        state.losses = losses.list.len() as u32;
        state.is_partial = losses.is_partial;
        state.is_pending = report.problems().contains(&Problem::Pending);
        state.is_short = is_short;
        state.backups = backups;
        status.losses = losses.list;
        Ok(())
    }

    fn rescue(&mut self, destination: &Destination) -> Result<(), Failure> {
        let folder = self.places.open(destination)?;
        let result = self.rescue_into(&folder);
        let closed = self.places.close();
        let rescue = result.and_then(|rescue| closed.map(|()| rescue))?;
        self.shared.status().state.rescue = Some(rescue);
        Ok(())
    }

    fn rescue_into(&mut self, parent: &Path) -> Result<Rescue, Failure> {
        let (partial, name) = create_folder(parent).map_err(|_| Failure::Destination)?;
        self.shared.status().folder = incomplete(&name);
        let shared = Arc::clone(&self.shared);
        let mut folder = Folder::new(partial.clone(), &shared.must_stop);
        let root = folder.root();
        let mut show = |bytes| shared.status().state.copied += bytes;
        let rescued =
            self.read(|disk| nova_ext4_check::rescue(disk, (&mut folder, root), now, &mut show))?;
        self.check_presence()?;
        // Solo ora si può credere completa.
        let renamed = fs::rename(&partial, parent.join(&name)).and_then(|()| sync(parent));
        renamed.map_err(|_| Failure::Destination)?;
        self.shared.status().folder = name;
        Ok(Rescue {
            files: rescued.files,
            folders: rescued.folders,
            bytes: rescued.bytes,
            to_check: rescued.items.len() as u64 + rescued.unlisted,
            too_large: rescued.too_large,
            is_whole: rescued.is_whole(),
        })
    }

    /// Il recupero prosegue anche dove non riesce a leggere: se il disco non c'è più va detto, invece di elencare tutti
    /// i file come danneggiati.
    fn check_presence(&mut self) -> Result<(), Failure> {
        let disk = self.disk.as_mut().ok_or(Failure::Request)?;
        // L'inizio del filesystem, già letto dall'esame.
        disk.read(0, &mut [0; 4096]).map_err(|_| Failure::Disk)
    }

    fn repair(&mut self) -> Result<(), Failure> {
        let disk = self.disk.as_mut().ok_or(Failure::Request)?;
        nova_ext4_check::repair(disk, now)?;
        Ok(())
    }

    /// Prima controlla che il filesystem possa crescere, e solo allora allunga la partizione.
    fn extend(&mut self, sectors: u64) -> Result<(), Failure> {
        if self
            .disk
            .as_ref()
            .is_none_or(|disk| sectors < disk.sectors())
        {
            return Err(Failure::Request);
        }
        let mut disk = self.disk.take().ok_or(Failure::Request)?;
        let growth = nova_ext4_check::plan_growth(&mut Longer {
            disk: &mut disk,
            sectors,
        });
        // Di un volume già lungo così si può solo ripetere, dopo un'interruzione.
        let is_useful = match growth {
            Ok(Some(_)) => Ok(true),
            Ok(None) if sectors == disk.sectors() => Ok(false),
            Ok(None) => Err(Failure::Request),
            Err(error) => Err(error.into()),
        };
        if is_useful != Ok(true) {
            self.disk = Some(disk);
            return is_useful.map(|_| ());
        }
        if sectors > disk.sectors() {
            disk = self.places.extend(disk, sectors)?;
        }
        let disk = self.disk.insert(disk);
        // Nel frattempo il volume non era di nessuno.
        if let Some(growth) = nova_ext4_check::plan_growth(disk)? {
            growth.apply(disk)?;
        }
        Ok(())
    }

    fn preview(&mut self, index: u32) -> Result<(), Failure> {
        let loss = self.shared.status().losses.get(index as usize).cloned();
        let loss = loss.ok_or(Failure::Request)?;
        let effect = self.read(|disk| nova_ext4_check::preview(disk, &loss, now))?;
        let mut status = self.shared.status();
        let ticket = status.next();
        status.state.preview = Some(Preview {
            index,
            ticket,
            effect,
        });
        Ok(())
    }

    /// Prima scrive nel rapporto che cosa sta per fare: se la corrente manca, si sa a che punto era.
    fn eliminate(&mut self, loss: Loss) -> Result<(), Failure> {
        self.write_report(&format!("{} Inizio: {loss}", date()))?;
        let disk = self.disk.as_mut().ok_or(Failure::Request)?;
        match nova_ext4_check::eliminate(disk, loss.confirm(), now) {
            Ok(operation) => {
                self.shared.status().state.eliminated += 1;
                let date = Date(Some(Duration::from_secs(operation.date)));
                self.write_report(&format!("{date} Eseguito: {operation}"))
            }
            Err(error) => {
                // L'errore del disco conta più di uno del rapporto.
                let _ = self.write_report(&format!("{} Non riuscito: {error:?}", date()));
                Err(error.into())
            }
        }
    }

    fn write_report(&mut self, line: &str) -> Result<(), Failure> {
        let write = |path: &Path| {
            let mut file = OpenOptions::new().append(true).open(path)?;
            writeln!(file, "{line}")?;
            file.sync_all()
        };
        let path = match &self.report {
            Some(path) => path.clone(),
            None => {
                let folder = self.places.reports();
                let (path, name) = create_report(&folder).map_err(|_| Failure::Report)?;
                self.shared.status().report = name;
                self.report = Some(path.clone());
                path
            }
        };
        write(&path).map_err(|_| Failure::Report)
    }
}

/// Cerca le copie di sicurezza nella cartella principale. Il disco non cambia.
fn find_backups(disk: &mut impl Disk) -> Backups {
    let mounted = Ext4FileSystem::mount(Overlay::new(disk), now);
    let (Ok(mut filesystem), Ok(name)) = (mounted, Name::new(BACKUPS.as_bytes())) else {
        return Backups::Unknown;
    };
    let root = filesystem.root();
    match filesystem.find(root, name) {
        Ok(_) => Backups::Present,
        Err(nova_vfs::Error::NotFound) => Backups::Absent,
        Err(_) => Backups::Unknown,
    }
}

fn incomplete(name: &str) -> String {
    format!("{name} (incompleto)")
}

/// Crea la cartella di un recupero, che fino alla fine ha un altro nome. Restituisce il suo percorso e il nome
/// definitivo.
fn create_folder(parent: &Path) -> io::Result<(PathBuf, String)> {
    for number in 1..=MAX_NAMES {
        let name = format!("Recupero {number}");
        if parent.join(&name).try_exists()? {
            continue;
        }
        let path = parent.join(incomplete(&name));
        match fs::create_dir(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            created => return created.map(|()| (path, name)),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Crea un rapporto vuoto. Restituisce percorso e nome.
fn create_report(folder: &Path) -> io::Result<(PathBuf, String)> {
    fs::create_dir_all(folder)?;
    for number in 1..=MAX_NAMES {
        let name = format!("Riparazione {number}.txt");
        let path = folder.join(&name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            created => {
                writeln!(created?, "Riparazione di un disco\n")?;
                return Ok((path, name));
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
