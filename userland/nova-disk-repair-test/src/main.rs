//! Programma avviato come sessione, che ripara un disco esterno come farebbe la finestra. I dischi e i controlli su
//! Linux sono in `tools/nova-dev`, `repairs.rs`: vanno cambiati insieme.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    program::run().unwrap();
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

#[cfg(target_os = "nova")]
mod program {
    use std::error::Error;
    use std::fs;
    use std::io::Write as _;
    use std::mem::ManuallyDrop;
    use std::os::nova::{attach_folder, detach_folder, take_service};
    use std::path::Path;
    use std::thread::sleep;
    use std::time::Duration;

    use nova_disk_repair::client::{Repairs, command};
    use nova_disk_repair::protocol::{
        Destination, Failure, PROTOCOL, PathList, Phase, Reply, Request, State, Target,
    };
    use nova_external_disks::{
        Area, Disk, DiskState, ExternalDisks, Format, Label, Refusal, State as VolumeState, Volume,
    };
    use nova_rt::ipc::{Channel, Event, Handle, Message, wait};

    type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

    /// L'unica cartella che il servizio vede.
    const DOCUMENTS: &str = "/dati/documenti/riparazioni";
    const TIMEOUT: Duration = Duration::from_secs(60);
    const POLL: Duration = Duration::from_millis(5);
    /// Settori dei dischi: da riparare, su cui copiare, e troppo piccolo.
    const SIZES: [u64; 3] = [64 << 11, 48 << 11, 8 << 11];
    const MIB: u64 = 1 << 11;
    /// Settori del disco vuoto, da dividere, e del volume che vi si crea e poi si allunga.
    const EMPTY: u64 = 256 * MIB;
    const SHORT: u64 = 62 * MIB;
    const LONG: u64 = EMPTY - 2 * MIB;
    /// File danneggiati, nell'ordine in cui vengono trovati.
    const DAMAGED: [&str; 3] = [
        "/lavoro/perso 0.txt",
        "/lavoro/perso 1.txt",
        "/lavoro/perso 2.txt",
    ];

    struct Window {
        disks: ExternalDisks,
        event: Event,
        repairs: Repairs,
    }

    impl Window {
        fn volumes(&self) -> Result<Vec<Volume>> {
            let mut volumes = Vec::new();
            for index in 0.. {
                let volume = self.disks.volume(index);
                let Some(volume) = volume.map_err(|error| format!("{error:?}"))? else {
                    break;
                };
                volumes.push(volume);
            }
            Ok(volumes)
        }

        /// Attende che il volume di queste dimensioni ci sia, oppure no.
        fn wait_volume(&self, sectors: u64, is_present: bool) -> Result<Option<Volume>> {
            loop {
                let mut volumes = self.volumes()?.into_iter();
                let volume = volumes.find(|volume| volume.sectors == sectors);
                if volume.is_some() == is_present {
                    return Ok(volume);
                }
                wait(&[&self.event.0], Some(TIMEOUT)).map_err(|error| format!("{error:?}"))?;
            }
        }

        fn volume(&self, sectors: u64) -> Result<Volume> {
            Ok(self.wait_volume(sectors, true)?.ok_or("disco assente")?)
        }

        fn ask(&self, request: Request) -> Reply {
            self.repairs.ask(&request).expect("servizio interrotto")
        }

        fn state(&self) -> State {
            match self.ask(Request::State) {
                Reply::State(state) => state,
                other => panic!("{other:?}"),
            }
        }

        fn start(&self, request: Request) {
            assert_eq!(self.ask(request), Reply::Done, "{request:?}");
        }

        /// Attende la fine del lavoro.
        fn finish(&self) -> State {
            loop {
                let state = self.state();
                if matches!(state.phase, Phase::Idle | Phase::Ready) {
                    return state;
                }
                sleep(POLL);
            }
        }

        fn work(&self, request: Request) -> State {
            self.start(request);
            self.finish()
        }

        /// Attende che sia stato copiato qualcosa.
        fn wait_copied(&self) {
            loop {
                let state = self.state();
                assert_eq!(state.phase, Phase::Rescuing, "{state:?}");
                if state.copied > 0 {
                    return;
                }
                sleep(POLL);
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
                Reply::Path { bytes, .. } => String::from_utf8_lossy(&bytes).into(),
                other => panic!("{other:?}"),
            }
        }

        fn preview(&self, state: &State) -> u32 {
            let state = self.work(Request::Preview {
                examination: state.examination,
                index: 0,
            });
            assert_eq!(state.failure, None);
            state.preview.unwrap().ticket
        }
    }

    fn target(volume: &Volume) -> Target {
        Target {
            id: volume.id,
            connection: volume.connection,
        }
    }

    /// Un disco tolto mentre si copia: il recupero si ferma e lo dice, senza sembrare completo.
    fn lose_disks(window: &Window) -> Result {
        let [damaged, outside, _] = SIZES;
        for (sectors, name, failure) in [
            (outside, "su cui copiare", Failure::Destination),
            (damaged, "danneggiato", Failure::Disk),
        ] {
            let volume = target(&window.volume(outside)?);
            window.start(Request::Rescue(Destination::Volume(volume)));
            window.wait_copied();
            println!("Disco {name} da togliere");
            let state = window.finish();
            assert_eq!((state.failure, state.rescue), (Some(failure), None));
            assert!(window.text(Request::Folder).ends_with(" (incompleto)"));
            window.wait_volume(sectors, false)?;
            println!("Disco {name} tolto");
            window.volume(sectors)?;
        }
        Ok(())
    }

    /// Una conferma alla volta. Durante la prima il disco viene tolto.
    fn eliminate(window: &Window, mut state: State) -> Result<State> {
        let [damaged, ..] = SIZES;
        let ticket = window.preview(&state);
        let false_ticket = Request::Eliminate { ticket: ticket + 1 };
        assert_eq!(window.ask(false_ticket), Reply::Failed(Failure::Changed));
        window.start(Request::Eliminate { ticket });
        println!("Disco in eliminazione da togliere");
        // Può aver finito prima di essere tolto.
        let interrupted = window.finish();
        println!("Eliminazione con disco tolto: {:?}", interrupted.failure);
        window.wait_volume(damaged, false)?;
        // Il rapporto dice a che punto era.
        let report = Path::new(DOCUMENTS).join(window.text(Request::Report));
        let report = fs::read_to_string(report)?;
        assert!(
            report.contains(" Inizio: /lavoro/perso 0.txt\n"),
            "{report}"
        );
        let end = interrupted.failure.map_or("Eseguito", |_| "Non riuscito");
        assert!(report.contains(end), "{report}");
        println!("Disco in eliminazione tolto");
        state = window.work(Request::Examine(target(&window.volume(damaged)?)));
        assert_eq!(state.failure, None);

        while state.losses > 0 {
            let path = window.path(&state, 0);
            assert!(DAMAGED.contains(&path.as_str()), "{path}");
            let ticket = window.preview(&state);
            let before = state.losses;
            state = window.work(Request::Eliminate { ticket });
            assert_eq!((state.failure, state.losses), (None, before - 1));
            let again = window.ask(Request::Eliminate { ticket });
            assert_eq!(again, Reply::Failed(Failure::Changed));
            println!("Eliminato {path}");
        }
        Ok(state)
    }

    /// Disco vuoto quando il lavoro in corso è finito.
    fn wait_empty(window: &Window, state: DiskState) -> Result<Disk> {
        loop {
            for index in 0.. {
                let disk = window.disks.disk(index);
                let Some(disk) = disk.map_err(|error| format!("{error:?}"))? else {
                    break;
                };
                if (disk.sectors, disk.state) == (EMPTY, state) {
                    return Ok(disk);
                }
            }
            wait(&[&window.event.0], Some(TIMEOUT)).map_err(|error| format!("{error:?}"))?;
        }
    }

    /// Crea un volume ext4 in una parte del disco vuoto, vi scrive un file e lo allunga fino in fondo.
    fn extend(window: &Window) -> Result {
        let disks = &window.disks;
        let external = |error: nova_external_disks::Error| format!("{error:?}");
        let disk = wait_empty(window, DiskState::Unreadable)?;
        disks
            .prepare(&disk, Format::ExFat, &Label::default())
            .map_err(external)?;
        let whole = window.volume(LONG)?;
        assert_eq!(
            disks.room(&whole),
            Err(nova_external_disks::Error::Refused(Refusal::Unsupported))
        );
        disks.delete_volume(&whole).map_err(external)?;
        let area = Area {
            first: MIB,
            sectors: SHORT,
        };
        let disk = wait_empty(window, DiskState::Unreadable)?;
        let created = disks.create_volume(&disk, &area, Format::Ext4, &Label::default());
        created.map_err(external)?;
        let volume = window.volume(SHORT)?;
        assert_eq!(disks.room(&volume), Ok(LONG));

        let folder = ManuallyDrop::new(disks.open_to_change(&volume.id).map_err(external)?);
        attach_folder("/nuovo", folder.0.raw())?;
        fs::write("/nuovo/prima.txt", "scritto prima\n")?;
        detach_folder("/nuovo")?;
        // Finché qualcuno lo usa, la tabella non cambia.
        let busy = Err(nova_external_disks::Error::Refused(Refusal::Busy));
        assert_eq!(disks.extend(&volume, LONG), busy);
        disks.close(&volume.id).map_err(external)?;
        while window.volume(SHORT)?.state != VolumeState::Idle {
            sleep(POLL);
        }
        let request = Err(nova_external_disks::Error::Refused(Refusal::Request));
        for sectors in [0, SHORT - MIB, SHORT + 8, LONG + MIB, u64::MAX - MIB + 1] {
            assert_eq!(disks.extend(&volume, sectors), request, "{sectors}");
        }
        // Un'applicazione non ha il diritto.
        let application = disks.share().map_err(external)?;
        assert_eq!(application.extend(&volume, LONG), request);

        let state = window.work(Request::Examine(target(&volume)));
        assert_eq!((state.failure, state.problems), (None, 0));
        let state = window.work(Request::Extend { sectors: LONG });
        assert_eq!((state.failure, state.problems), (None, 0), "{state:?}");
        let long = window.volume(LONG)?;
        assert_eq!(long.id, volume.id);
        assert_eq!(disks.room(&long), Ok(LONG));
        window.work(Request::Close);
        while window.volume(LONG)?.state != VolumeState::Idle {
            sleep(POLL);
        }
        let folder = ManuallyDrop::new(disks.open_to_change(&long.id).map_err(external)?);
        attach_folder("/nuovo", folder.0.raw())?;
        assert_eq!(fs::read("/nuovo/prima.txt")?, b"scritto prima\n");
        // Più di quanto ci stesse prima.
        let mut file = fs::File::create("/nuovo/dopo.raw")?;
        for index in 0..70_u8 {
            file.write_all(&vec![index; 1 << 20])?;
        }
        file.sync_all()?;
        drop(file);
        detach_folder("/nuovo")?;
        disks.close(&long.id).map_err(external)?;
        while window.volume(LONG)?.state != VolumeState::Idle {
            sleep(POLL);
        }
        println!("Volume allungato e riempito");
        Ok(())
    }

    pub(crate) fn run() -> Result {
        let disks = take_service(nova_external_disks::SERVICE).and_then(Handle::from_raw);
        let disks = ExternalDisks(Channel(disks.ok_or("servizio assente")?));
        let event = disks.watch().map_err(|error| format!("{error:?}"))?;
        fs::create_dir_all(DOCUMENTS)?;
        // Senza il diritto di riparare il servizio non parte nemmeno.
        let application = disks.share().map_err(|error| format!("{error:?}"))?;
        assert!(command(&application, Path::new(DOCUMENTS)).is_err());
        drop(application);
        let (mut command, repairs) = command(&disks, Path::new(DOCUMENTS))?;
        let mut service = command.spawn()?;
        drop(command);
        let window = Window {
            disks,
            event,
            repairs,
        };
        let [damaged, outside, small] = SIZES;
        for size in SIZES {
            window.volume(size)?;
        }

        // Richieste errate o fuori ordine.
        let mut message = Message {
            protocol: PROTOCOL,
            kind: 99,
            ..Message::default()
        };
        window.repairs.0.send(&mut message, None).unwrap();
        let answer = window.repairs.0.receive(&mut [0; 64], Some(TIMEOUT));
        assert_eq!(answer.unwrap().length, 1);
        for request in [
            Request::Repair,
            Request::Eliminate { ticket: 1 },
            Request::Rescue(Destination::Documents),
        ] {
            let refused = Reply::Failed(Failure::Request);
            assert_eq!(window.ask(request), refused, "{request:?}");
        }

        let volume = window.volume(damaged)?;
        let old = target(&volume);
        let state = window.work(Request::Examine(old));
        assert_eq!(
            (state.failure, state.losses),
            (None, DAMAGED.len() as u32),
            "{state:?}"
        );
        for (index, expected) in (0..).zip(DAMAGED) {
            assert_eq!(window.path(&state, index), expected);
        }
        println!("Perdite trovate: {}", state.losses);
        // Intanto nessun altro lo usa.
        let busy = nova_external_disks::Error::Refused(Refusal::Busy);
        assert_eq!(window.disks.open(&volume.id).err(), Some(busy));

        let small = target(&window.volume(small)?);
        let state = window.work(Request::Rescue(Destination::Volume(old)));
        assert_eq!(
            (state.failure, state.rescue),
            (Some(Failure::SameDisk), None)
        );
        // Ciò che ci sta viene copiato lo stesso.
        let state = window.work(Request::Rescue(Destination::Volume(small)));
        assert_eq!(state.failure, None);
        let rescue = state.rescue.unwrap();
        assert!(rescue.too_large > 0 && !rescue.is_whole, "{rescue:?}");
        assert!(rescue.bytes > 3_000_000, "{rescue:?}");
        println!("Disco pieno, file esclusi: {}", rescue.too_large);
        lose_disks(&window)?;

        let state = window.work(Request::Examine(old));
        assert_eq!(state.failure, Some(Failure::Missing));
        let volume = target(&window.volume(damaged)?);
        let state = window.work(Request::Examine(volume));
        assert_eq!((state.failure, state.losses), (None, DAMAGED.len() as u32));
        let destination = target(&window.volume(outside)?);
        let rescued = window.work(Request::Rescue(Destination::Volume(destination)));
        assert_eq!(rescued.failure, None);
        let rescue = rescued.rescue.unwrap();
        assert_eq!(
            (rescue.to_check, rescue.too_large),
            (u64::from(state.losses), 0)
        );
        println!("Recuperati in: {}", window.text(Request::Folder));

        let state = eliminate(&window, state)?;
        assert!(state.problems > 0, "{state:?}");
        let state = window.work(Request::Repair);
        assert_eq!((state.failure, state.problems), (None, 0));
        let report = Path::new(DOCUMENTS).join(window.text(Request::Report));
        println!("{}", fs::read_to_string(report)?);
        window.work(Request::Close);
        extend(&window)?;
        drop(window.repairs);
        assert!(service.wait()?.success());
        println!("Riparazione provata");
        Ok(())
    }
}
