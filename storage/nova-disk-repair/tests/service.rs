//! Il servizio con dischi in memoria, danneggiati e controllati dagli strumenti di Linux.

#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

use nova_disk_repair::protocol::{
    Backups, Destination, Failure, Kept, PathList, Phase, Reply, Request, State, Target,
};
use nova_disk_repair::{Places, Service};
use nova_ext4_check::Effect;
use nova_vfs::{Disk, DiskError, SECTOR};

const MIB: usize = 1 << 20;
/// Spazio in cui un volume si può allungare, in settori.
const LONGEST: u64 = (200 * MIB / SECTOR) as u64;
const TARGET: Target = Target {
    id: [1; 16],
    connection: 1,
};

/// Cartella temporanea, eliminata alla fine.
struct Temporary(PathBuf);

impl Temporary {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("nova-servizio-{}-{number}", process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(program: &str, arguments: &[&str], image: &Path) -> (bool, String) {
    let output = Command::new(program).args(arguments).arg(image).output();
    let output = output.unwrap_or_else(|error| panic!("{program}, da e2fsprogs: {error}"));
    let text = [output.stdout, output.stderr].concat();
    (
        output.status.success(),
        String::from_utf8_lossy(&text).into(),
    )
}

/// Un disco con `count` file uguali, e i comandi di `debugfs` che lo danneggiano.
fn disk(count: usize, commands: &str) -> Vec<u8> {
    let folder = Temporary::new();
    let content = folder.0.join("contenuto");
    fs::create_dir_all(content.join("casa")).unwrap();
    for index in 0..count {
        let name = format!("casa/file {index}");
        fs::write(content.join(name), vec![index as u8 | 1; 20_000]).unwrap();
    }
    let image = folder.0.join("disco");
    fs::write(&image, vec![0; 64 * MIB]).unwrap();
    let source = content.to_str().unwrap();
    let (is_ok, text) = run(
        "mke2fs",
        &["-q", "-F", "-t", "ext4", "-b", "1024", "-d", source],
        &image,
    );
    assert!(is_ok, "{text}");
    let script = folder.0.join("comandi");
    fs::write(&script, commands).unwrap();
    run("debugfs", &["-w", "-f", script.to_str().unwrap()], &image);
    fs::read(&image).unwrap()
}

/// Rende illeggibile l'elenco dei blocchi di un file.
fn damage(index: usize) -> String {
    format!("sif \"/casa/file {index}\" block[0] 0\n")
}

#[derive(Clone, Default)]
struct Memory {
    data: Arc<Mutex<Vec<u8>>>,
    is_removed: Arc<AtomicBool>,
    /// Scritture dopo le quali il disco sparisce. Zero significa mai.
    writes: Arc<AtomicUsize>,
    /// Ogni lettura attende: serve a interromperne una.
    is_slow: Arc<AtomicBool>,
}

impl Memory {
    fn new(data: Vec<u8>) -> Self {
        Self {
            data: Arc::new(Mutex::new(data)),
            ..Self::default()
        }
    }

    fn copy(&self) -> Vec<u8> {
        self.data.lock().unwrap().clone()
    }

    fn check(&self) -> Result<(), DiskError> {
        if self.is_removed.load(Ordering::Relaxed) {
            return Err(DiskError);
        }
        Ok(())
    }
}

impl Disk for Memory {
    fn sectors(&self) -> u64 {
        (self.data.lock().unwrap().len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.check()?;
        if self.is_slow.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(1));
        }
        let start = sector as usize * SECTOR;
        let data = self.data.lock().unwrap();
        target.copy_from_slice(data.get(start..start + target.len()).ok_or(DiskError)?);
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.check()?;
        if self.writes.load(Ordering::Relaxed) > 0
            && self.writes.fetch_sub(1, Ordering::Relaxed) == 1
        {
            self.is_removed.store(true, Ordering::Relaxed);
            return Err(DiskError);
        }
        let start = sector as usize * SECTOR;
        self.data.lock().unwrap()[start..start + source.len()].copy_from_slice(source);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.check()
    }
}

struct Fake {
    disk: Memory,
    folder: PathBuf,
}

impl Places for Fake {
    type Disk = Memory;

    fn take(&mut self, target: &Target) -> Result<Memory, Failure> {
        if *target != TARGET || self.disk.check().is_err() {
            return Err(Failure::Missing);
        }
        Ok(self.disk.clone())
    }

    fn extend(&mut self, disk: Memory, sectors: u64) -> Result<Memory, Failure> {
        disk.check().map_err(|_| Failure::Missing)?;
        if sectors > LONGEST {
            return Err(Failure::Request);
        }
        // Ciò che c'era prima nello spazio libero non deve contare.
        let mut data = disk.data.lock().unwrap();
        data.resize(sectors as usize * SECTOR, 0xa5);
        drop(data);
        Ok(disk)
    }

    fn release(&mut self) {}

    fn open(&mut self, destination: &Destination) -> Result<PathBuf, Failure> {
        match destination {
            Destination::Documents => Ok(self.folder.clone()),
            Destination::Volume(target) if *target == TARGET => Err(Failure::SameDisk),
            Destination::Volume(_) => Err(Failure::Missing),
        }
    }

    fn close(&mut self) -> Result<(), Failure> {
        Ok(())
    }

    fn reports(&self) -> PathBuf {
        self.folder.join("rapporti")
    }
}

struct Window {
    service: Service,
    disk: Memory,
    folder: Temporary,
}

impl Window {
    fn new(data: Vec<u8>) -> Self {
        let disk = Memory::new(data);
        let folder = Temporary::new();
        let places = Fake {
            disk: disk.clone(),
            folder: folder.0.clone(),
        };
        Self {
            service: Service::new(places).unwrap(),
            disk,
            folder,
        }
    }

    fn ask(&self, request: Request) -> Reply {
        self.service.answer(&request).unwrap()
    }

    fn state(&self) -> State {
        match self.ask(Request::State) {
            Reply::State(state) => state,
            other => panic!("{other:?}"),
        }
    }

    /// Avvia un lavoro e ne attende la fine.
    fn work(&self, request: Request) -> State {
        assert_eq!(self.ask(request), Reply::Done, "{request:?}");
        self.wait()
    }

    fn wait(&self) -> State {
        let start = Instant::now();
        loop {
            let state = self.state();
            if matches!(state.phase, Phase::Idle | Phase::Ready) {
                return state;
            }
            assert!(start.elapsed() < Duration::from_secs(120), "{state:?}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn text(&self, request: Request) -> String {
        match self.ask(request) {
            Reply::Text(text) => text,
            other => panic!("{other:?}"),
        }
    }

    fn path(&self, state: &State, index: u32) -> String {
        let reply = self.ask(Request::Path {
            examination: state.examination,
            index,
            list: PathList::Own,
            place: 0,
        });
        match reply {
            Reply::Path {
                is_whole: true,
                bytes,
            } => String::from_utf8(bytes).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    /// Prova a eliminare una perdita e restituisce il biglietto.
    fn preview(&self, state: &State, index: u32) -> u32 {
        let state = self.work(Request::Preview {
            examination: state.examination,
            index,
        });
        assert_eq!(state.failure, None);
        let preview = state.preview.unwrap();
        assert_eq!(preview.index, index);
        preview.ticket
    }

    fn report(&self) -> String {
        let name = self.text(Request::Report);
        fs::read_to_string(self.folder.0.join("rapporti").join(name)).unwrap()
    }

    fn e2fsck(&self) -> (bool, String) {
        let image = self.folder.0.join("controllo");
        fs::write(&image, self.disk.copy()).unwrap();
        run("e2fsck", &["-f", "-n"], &image)
    }
}

#[test]
fn every_elimination_needs_its_own_ticket() {
    let window = Window::new(disk(6, &(damage(1) + &damage(4))));
    let before = window.disk.copy();
    let state = window.work(Request::Examine(TARGET));
    assert_eq!((state.failure, state.losses), (None, 2));
    assert_eq!(state.backups, Backups::Absent);
    assert!(state.problems >= 2 && !state.is_pending && !state.is_partial);
    assert_eq!(window.path(&state, 0), "/casa/file 1");
    assert_eq!(window.path(&state, 1), "/casa/file 4");
    let Reply::Loss(entry) = window.ask(Request::Loss {
        examination: state.examination,
        index: 0,
    }) else {
        panic!("perdita assente");
    };
    let expected = Kept::Content {
        size: Some(20_000),
        readable: 0,
    };
    assert_eq!((entry.damage, entry.paths), (expected, [1, 0]));

    // Senza averla prima provata non si elimina nulla.
    let changed = Reply::Failed(Failure::Changed);
    for ticket in 0..5 {
        assert_eq!(window.ask(Request::Eliminate { ticket }), changed);
    }
    let first = window.preview(&state, 0);
    // Vale solo l'ultima mostrata.
    let second = window.preview(&state, 1);
    assert_eq!(window.ask(Request::Eliminate { ticket: first }), changed);
    assert!(window.disk.copy() == before, "il disco è cambiato");
    assert_eq!(window.text(Request::Report), "");

    let after = window.work(Request::Eliminate { ticket: second });
    assert_eq!(
        (after.failure, after.losses, after.eliminated),
        (None, 1, 1)
    );
    // Il biglietto è usato, e l'elenco di prima non vale più.
    assert_eq!(window.ask(Request::Eliminate { ticket: second }), changed);
    let old = Request::Preview {
        examination: state.examination,
        index: 0,
    };
    assert_eq!(window.ask(old), changed);
    assert_eq!(window.path(&after, 0), "/casa/file 1");

    let ticket = window.preview(&after, 0);
    let state = window.work(Request::Eliminate { ticket });
    assert_eq!((state.failure, state.losses), (None, 0));
    let state = window.work(Request::Repair);
    assert_eq!((state.failure, state.problems), (None, 0));
    let (is_clean, text) = window.e2fsck();
    assert!(is_clean, "{text}");
    let report = window.report();
    let lines: Vec<_> = report.lines().skip(2).collect();
    assert_eq!(lines.len(), 4, "{report}");
    for (line, expected) in lines.iter().zip([
        "Inizio: /casa/file 4",
        "Eseguito: /casa/file 4: ",
        "Inizio: /casa/file 1",
        "Eseguito: /casa/file 1: ",
    ]) {
        assert!(line.contains(expected), "{line}");
    }
}

#[test]
fn a_changed_disk_must_be_shown_again() {
    let window = Window::new(disk(3, &damage(1)));
    let state = window.work(Request::Examine(TARGET));
    let ticket = window.preview(&state, 0);
    // Qualcuno cambia un altro campo dello stesso file.
    let image = window.folder.0.join("altro");
    fs::write(&image, window.disk.copy()).unwrap();
    run(
        "debugfs",
        &["-w", "-R", "sif \"/casa/file 1\" block[1] 77"],
        &image,
    );
    let changed = fs::read(&image).unwrap();
    window.disk.data.lock().unwrap().clone_from(&changed);

    let after = window.work(Request::Eliminate { ticket });
    assert_eq!(after.failure, Some(Failure::Changed));
    assert_eq!((after.losses, after.eliminated), (1, 0));
    assert!(after.examination > state.examination);
    assert!(window.disk.copy() == changed, "il disco è cambiato");
    assert!(window.report().contains("Non riuscito: Changed"));
}

#[test]
fn readable_files_are_copied_elsewhere() {
    let window = Window::new(disk(5, &damage(2)));
    let before = window.disk.copy();
    assert_eq!(
        window.ask(Request::Rescue(Destination::Documents)),
        Reply::Failed(Failure::Request)
    );
    window.work(Request::Examine(TARGET));
    let state = window.work(Request::Rescue(Destination::Volume(TARGET)));
    assert_eq!(state.failure, Some(Failure::SameDisk));

    let state = window.work(Request::Rescue(Destination::Documents));
    assert_eq!(state.failure, None);
    let rescue = state.rescue.unwrap();
    assert_eq!((rescue.files, rescue.to_check), (5, 1));
    assert_eq!(rescue.bytes, 80_000);
    assert!(!rescue.is_whole && state.copied >= rescue.bytes);
    assert_eq!(window.text(Request::Folder), "Recupero 1");
    let folder = window.folder.0.join("Recupero 1");
    for index in [0, 1, 3, 4] {
        let content = fs::read(folder.join(format!("File/casa/file {index}"))).unwrap();
        assert!(content == vec![index as u8 | 1; 20_000], "file {index}");
    }
    let report = fs::read_to_string(folder.join("Rapporto.txt")).unwrap();
    assert!(report.contains("/casa/file 2"), "{report}");
    // Un altro recupero non tocca il precedente.
    window.work(Request::Rescue(Destination::Documents));
    assert_eq!(window.text(Request::Folder), "Recupero 2");
    assert!(folder.exists());
    assert!(window.disk.copy() == before, "il disco è cambiato");
}

#[test]
fn a_stopped_rescue_does_not_look_complete() {
    let window = Window::new(disk(40, &damage(2)));
    window.work(Request::Examine(TARGET));
    window.disk.is_slow.store(true, Ordering::Relaxed);
    let rescue = Request::Rescue(Destination::Documents);
    assert_eq!(window.ask(rescue), Reply::Done);
    while window.state().copied == 0 {
        thread::sleep(Duration::from_millis(1));
    }
    // Intanto risponde, ma non inizia altro.
    assert_eq!(window.ask(Request::Repair), Reply::Failed(Failure::Busy));
    assert_eq!(window.ask(Request::Stop), Reply::Done);
    let state = window.wait();
    assert_eq!(
        (state.failure, state.rescue),
        (Some(Failure::Stopped), None)
    );
    assert_eq!(window.text(Request::Folder), "Recupero 1 (incompleto)");
    assert!(!window.folder.0.join("Recupero 1").exists());

    // Lo stesso se il disco sparisce.
    window.disk.is_slow.store(true, Ordering::Relaxed);
    assert_eq!(window.ask(rescue), Reply::Done);
    while window.state().copied == 0 {
        thread::sleep(Duration::from_millis(1));
    }
    window.disk.is_removed.store(true, Ordering::Relaxed);
    let state = window.wait();
    assert_eq!((state.failure, state.rescue), (Some(Failure::Disk), None));
    assert_eq!(window.text(Request::Folder), "Recupero 2 (incompleto)");
    window.disk.is_removed.store(false, Ordering::Relaxed);

    // Un esame interrotto si può ripetere.
    assert_eq!(window.ask(Request::Examine(TARGET)), Reply::Done);
    assert_eq!(window.ask(Request::Stop), Reply::Done);
    let state = window.wait();
    assert_eq!(
        (state.failure, state.examination),
        (Some(Failure::Stopped), 0)
    );
    window.disk.is_slow.store(false, Ordering::Relaxed);
    let state = window.work(Request::Examine(TARGET));
    assert_eq!((state.failure, state.losses), (None, 1));
}

#[test]
fn a_removed_disk_can_be_repaired_later() {
    let data = disk(4, &damage(1));
    let mut writes = 1;
    loop {
        let window = Window::new(data.clone());
        let state = window.work(Request::Examine(TARGET));
        let ticket = window.preview(&state, 0);
        window.disk.writes.store(writes, Ordering::Relaxed);
        let state = window.work(Request::Eliminate { ticket });
        if state.failure.is_none() {
            assert!(writes > 1, "nessuna interruzione");
            break;
        }
        assert_eq!(state.failure, Some(Failure::Disk), "{writes}");
        assert_eq!((state.examination, state.eliminated), (0, 0));
        assert!(window.report().contains("Non riuscito: Disk"));
        let state = window.work(Request::Examine(TARGET));
        assert_eq!(
            (state.phase, state.failure),
            (Phase::Idle, Some(Failure::Missing))
        );

        // Ricollegato, si riparte dall'esame.
        window.disk.is_removed.store(false, Ordering::Relaxed);
        window.disk.writes.store(0, Ordering::Relaxed);
        let mut state = window.work(Request::Examine(TARGET));
        assert_eq!(state.failure, None, "{writes}");
        if state.losses > 0 {
            let ticket = window.preview(&state, 0);
            state = window.work(Request::Eliminate { ticket });
        }
        assert_eq!((state.failure, state.losses), (None, 0), "{writes}");
        window.work(Request::Repair);
        let (is_clean, text) = window.e2fsck();
        assert!(is_clean, "{writes}: {text}");
        writes += 1;
    }
}

#[test]
fn without_a_report_nothing_is_eliminated() {
    let window = Window::new(disk(3, &damage(1)));
    let before = window.disk.copy();
    // Al posto della cartella c'è un file.
    fs::write(window.folder.0.join("rapporti"), "").unwrap();
    let state = window.work(Request::Examine(TARGET));
    let ticket = window.preview(&state, 0);
    let state = window.work(Request::Eliminate { ticket });
    assert_eq!(
        (state.failure, state.eliminated),
        (Some(Failure::Report), 0)
    );
    assert!(window.disk.copy() == before, "il disco è cambiato");
}

#[test]
fn many_losses_are_read_one_at_a_time() {
    const COUNT: usize = 700;
    let mut commands = String::new();
    for index in 0..COUNT {
        write!(commands, "{}", damage(index)).unwrap();
    }
    commands.push_str("mkdir \"/Copie NOVA OS\"\n");
    let window = Window::new(disk(COUNT + 5, &commands));
    let state = window.work(Request::Examine(TARGET));
    assert_eq!((state.failure, state.losses), (None, COUNT as u32));
    assert_eq!(state.backups, Backups::Present);
    let mut paths: Vec<_> = (0..state.losses)
        .map(|index| window.path(&state, index))
        .collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), COUNT);
    let missing = Request::Loss {
        examination: state.examination,
        index: state.losses,
    };
    assert_eq!(window.ask(missing), Reply::Failed(Failure::Request));

    // Chiuso il volume non resta nulla.
    assert_eq!(window.ask(Request::Close), Reply::Done);
    assert_eq!(window.state(), State::default());
    let first = Request::Loss {
        examination: state.examination,
        index: 0,
    };
    assert_eq!(window.ask(first), Reply::Failed(Failure::Changed));
}

#[test]
fn an_intact_disk_has_nothing_to_confirm() {
    let window = Window::new(disk(3, ""));
    let state = window.work(Request::Examine(TARGET));
    assert_eq!((state.failure, state.problems, state.losses), (None, 0, 0));
    let other = Target {
        connection: 2,
        ..TARGET
    };
    let state = window.work(Request::Examine(other));
    assert_eq!(
        (state.phase, state.failure),
        (Phase::Idle, Some(Failure::Missing))
    );

    let window = Window::new(vec![0; MIB]);
    let state = window.work(Request::Examine(TARGET));
    assert_eq!(state.failure, Some(Failure::Damaged));
}

#[test]
fn files_with_common_parts_name_each_other() {
    let folder = Temporary::new();
    let image = folder.0.join("disco");
    fs::write(&image, disk(3, "")).unwrap();
    let (_, text) = run("debugfs", &["-R", "blocks \"/casa/file 2\""], &image);
    let block = text.split_whitespace().next().unwrap();
    // Il campo che dice dove inizia il contenuto.
    let command = format!("sif \"/casa/file 1\" block[5] {block}\n");
    let window = Window::new(disk(3, &command));
    let state = window.work(Request::Examine(TARGET));
    // Una conferma sola: separato uno, l'altro è già a posto.
    assert_eq!((state.failure, state.losses), (None, 1));
    let shared = Request::Path {
        examination: state.examination,
        index: 0,
        list: PathList::Shared,
        place: 0,
    };
    let Reply::Path { bytes, .. } = window.ask(shared) else {
        panic!("l'altro file non è indicato");
    };
    let mut both = [window.path(&state, 0), String::from_utf8(bytes).unwrap()];
    both.sort();
    assert_eq!(both, ["/casa/file 1", "/casa/file 2"]);
    let ticket = window.preview(&state, 0);
    let effect = window.state().preview.unwrap().effect;
    assert_eq!(effect, Effect::Separated);
    let state = window.work(Request::Eliminate { ticket });
    assert_eq!((state.failure, state.losses), (None, 0));
    window.work(Request::Repair);
    let (is_clean, text) = window.e2fsck();
    assert!(is_clean, "{text}");
}

#[test]
fn an_intact_volume_grows() {
    let window = Window::new(disk(20, ""));
    let extend = |sectors| Request::Extend { sectors };
    assert_eq!(window.ask(extend(LONGEST)), Reply::Failed(Failure::Request));
    let first = window.work(Request::Examine(TARGET));
    assert_eq!((first.failure, first.problems), (None, 0));

    // Più corto, o con troppo poco spazio in più: il volume resta preso.
    let length = window.disk.sectors();
    for sectors in [0, length - 2048] {
        let state = window.work(extend(sectors));
        assert_eq!((state.phase, state.problems), (Phase::Ready, 0));
        assert_eq!(state.failure, Some(Failure::Request), "{sectors}");
        assert_eq!(window.disk.sectors(), length);
    }
    let state = window.work(extend(LONGEST));
    assert_eq!((state.failure, state.problems), (None, 0));
    assert!(state.examination > first.examination);
    let (is_clean, text) = window.e2fsck();
    assert!(is_clean, "{text}");
    assert!(text.contains("/204800 blocks"), "{text}");
    // Ripetere non cambia nulla.
    let before = window.disk.copy();
    let state = window.work(extend(LONGEST));
    assert_eq!((state.failure, state.problems), (None, 0));
    assert!(window.disk.copy() == before);
    // Se la partizione non si può allungare il volume non è più preso.
    let state = window.work(extend(LONGEST + 2048));
    assert_eq!(
        (state.failure, state.phase),
        (Some(Failure::Request), Phase::Idle)
    );
}

#[test]
fn a_damaged_volume_does_not_grow() {
    let window = Window::new(disk(20, &damage(3)));
    window.work(Request::Examine(TARGET));
    let extend = Request::Extend { sectors: LONGEST };
    assert_eq!(window.ask(extend), Reply::Failed(Failure::Request));
}

#[test]
fn an_interrupted_extension_can_be_repeated() {
    let window = Window::new(disk(20, ""));
    window.work(Request::Examine(TARGET));
    window.disk.writes.store(12, Ordering::Relaxed);
    let extend = Request::Extend { sectors: LONGEST };
    assert_eq!(window.work(extend).failure, Some(Failure::Disk));
    window.disk.is_removed.store(false, Ordering::Relaxed);
    let state = window.work(Request::Examine(TARGET));
    assert!(state.problems > 0 && state.losses == 0, "{state:?}");
    assert!(!state.is_short);
    let state = window.work(Request::Repair);
    assert!(state.problems == 0 && state.is_short, "{state:?}");
    let state = window.work(extend);
    assert_eq!((state.failure, state.problems), (None, 0));
    assert!(!state.is_short);
    let (is_clean, text) = window.e2fsck();
    assert!(is_clean, "{text}");
}

#[test]
fn a_filesystem_shorter_than_its_volume_is_completed() {
    let window = Window::new(disk(20, ""));
    assert!(!window.work(Request::Examine(TARGET)).is_short);
    // La partizione è già lunga, il filesystem no.
    let mut data = window.disk.data.lock().unwrap();
    data.resize(LONGEST as usize * SECTOR, 0xa5);
    drop(data);
    let state = window.work(Request::Examine(TARGET));
    assert!(state.problems == 0 && state.is_short, "{state:?}");
    let state = window.work(Request::Extend { sectors: LONGEST });
    assert_eq!((state.failure, state.problems), (None, 0));
    assert!(!state.is_short);
    let (is_clean, text) = window.e2fsck();
    assert!(is_clean, "{text}");
    assert!(text.contains("/204800 blocks"), "{text}");
}
