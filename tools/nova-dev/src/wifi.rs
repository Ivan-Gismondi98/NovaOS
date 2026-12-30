//! Router Wi-Fi vero per la macchina virtuale: un'altra macchina virtuale, con Linux e `hostapd`.
//!
//! Le due macchine non si vedono: questo programma porta i messaggi radio dall'una all'altra, e intanto controlla che
//! nulla di segreto passi in chiaro. Da una parte la scheda simulata da `drivers/nova-simulated-radio`, dall'altra la
//! porta seriale di `network/nova-wifi-router`. Nessun contatto con la rete del computer.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use nova_radio::simulated::{Joiner, split};
use nova_radio::{Envelope, MAX_FRAME};

use crate::qmp::{self, Qmp};
use crate::vm::option_value;
use crate::{Error, cargo, image, limine, network};

/// Pacchetti di Ubuntu 24.04, che contengono Linux e i programmi del router. Restano nell'archivio per tutta la vita di
/// quella versione. Non entrano nel repository né in NOVA OS: licenze in LICENSES/README.md.
const ARCHIVE: &str = "http://archive.ubuntu.com/ubuntu/pool/";
const PACKAGES: [(&str, &str); 8] = [
    (
        "main/l/linux-signed/linux-image-6.8.0-31-generic_6.8.0-31.31_amd64.deb",
        "fd2ed023c84163e62c73d3b7b613a9b004bd31e335641c23d42bd249e489fbe6",
    ),
    (
        "main/l/linux/linux-modules-6.8.0-31-generic_6.8.0-31.31_amd64.deb",
        "3f17f2c279257eb50e40da44390bdf8272c440ca078831c348773d1314b5c2fe",
    ),
    (
        "main/l/linux/linux-modules-extra-6.8.0-31-generic_6.8.0-31.31_amd64.deb",
        "8880451586278da0522a178ad54e940328447d80f47393a0e46185e1dd9dd879",
    ),
    (
        "main/b/busybox/busybox-static_1.36.1-6ubuntu3_amd64.deb",
        "9936a597976a42088f977bfb204b84f02615feb42bb732ff1fdb8bef5b5c13f4",
    ),
    (
        "universe/w/wpa/hostapd_2.10-21build4_amd64.deb",
        "ea27239c52a6d5c3bffa14a3acf89663c499def8303a8b9d436631591ccbe0bc",
    ),
    (
        "main/libn/libnl3/libnl-3-200_3.7.0-0.3build1_amd64.deb",
        "0afff6a14f55122757db02ff7e11ad58f128465fd796e2e33a0b0fe5b45a09ed",
    ),
    (
        "main/libn/libnl3/libnl-genl-3-200_3.7.0-0.3build1_amd64.deb",
        "5d2967002e3cf1603985c537a6cf1385c131fefc88651bca0164efb4f3b8405b",
    ),
    (
        "main/libn/libnl3/libnl-route-3-200_3.7.0-0.3build1_amd64.deb",
        "8abfa9a87f78dbba7edc19ef4cfcb16b70dde562bccc3ff7550bdd3a0487e358",
    ),
];
const KERNEL: &str = "boot/vmlinuz-6.8.0-31-generic";
const MODULES: &str = "lib/modules/6.8.0-31-generic/kernel";
/// File dei pacchetti, con il percorso dentro la macchina virtuale.
const FILES: [(&str, &str); 11] = [
    ("usr/bin/busybox", "bin/busybox"),
    ("usr/sbin/hostapd", "bin/hostapd"),
    ("crypto/ccm.ko.zst", "moduli/ccm.ko.zst"),
    ("crypto/cmac.ko.zst", "moduli/cmac.ko.zst"),
    ("lib/crypto/libarc4.ko.zst", "moduli/libarc4.ko.zst"),
    ("net/wireless/cfg80211.ko.zst", "moduli/cfg80211.ko.zst"),
    ("net/mac80211/mac80211.ko.zst", "moduli/mac80211.ko.zst"),
    (
        "drivers/net/wireless/virtual/mac80211_hwsim.ko.zst",
        "moduli/mac80211_hwsim.ko.zst",
    ),
    ("libnl-3.so.200", "lib/libnl-3.so.200"),
    ("libnl-genl-3.so.200", "lib/libnl-genl-3.so.200"),
    ("libnl-route-3.so.200", "lib/libnl-route-3.so.200"),
];
/// Librerie di `hostapd` già presenti su ogni Ubuntu.
const LIBRARIES: [&str; 4] = ["libssl.so.3", "libcrypto.so.3", "libm.so.6", "libc.so.6"];
const LINKER: &str = "ld-linux-x86-64.so.2";
const TARGET: &str = "x86_64-unknown-linux-musl";

/// Ciò che non deve mai passare in aria: password e testo di `userland/nova-wifi-test`.
const SECRETS: [&[u8]; 4] = [
    b"buongiorno a tutti",
    b"buonanotte a tutti",
    b"buonasera a tutti",
    b"testo che nessuno deve leggere",
];
/// Seconda scheda del computer, con il cavo. Il suo unico indirizzo utile lo offre QEMU.
pub(crate) const CARD: &str = "scheda-cavo";
/// Indirizzo dato dal costruttore alla scheda Wi-Fi simulata, che sente solo la rete per cui lo si sceglie.
pub(crate) const FACTORY: [u8; 6] = [0x52, 0x54, 0, 0x4e, 0x4f, 0x56];
/// Rete per cui la prova sceglie quell'indirizzo.
const CARD_NETWORK: &str = "NOVA tre";
/// Per quanto resta collegato il cavo quando NOVA OS lo chiede.
const CABLE_TIME: Duration = Duration::from_secs(4);
/// Canale delle reti del router.
const CHANNEL: u8 = 6;
/// Velocità senza numero di 802.11n, come in `network/nova-wifi-router`.
const BASIC: u8 = 0xff;
/// Velocità più alta di 802.11g, in decimi di Mbit/s.
const FASTEST_BASIC: u32 = 540;
/// Un messaggio di un gruppo ogni tanti arriva in ritardo, dopo alcuni di quelli successivi, come quando una scheda vera
/// ripete solo quello che è andato perso.
const LATE_ONE_IN: u64 = 20;
const LATE_BY: u32 = 3;
const REPORT: &str = "Radio: ";

/// Macchina virtuale del router, che si ferma quando non serve più.
pub(crate) struct Router {
    machine: Child,
    air: Arc<Mutex<Air>>,
    log: PathBuf,
}

impl Drop for Router {
    fn drop(&mut self) {
        // Se è già finita non resta nulla da chiudere.
        let _ = self.machine.kill();
        let _ = self.machine.wait();
    }
}

/// Messaggi passati.
#[derive(Default)]
struct Air {
    /// Verso la macchina con NOVA OS, quando è accesa.
    computer: Option<UnixStream>,
    /// Dal router e da NOVA OS.
    counts: [u64; 2],
    encrypted: u64,
    /// Computer e router dell'ultimo messaggio cifrato per un solo destinatario.
    link: Option<[[u8; 6]; 2]>,
    /// False chiusure inviate, e messaggi di controllo cifrati con cui NOVA OS chiede se sono vere.
    goodbyes: u64,
    questions: u64,
    /// Messaggi di dati dal router per NOVA OS, per velocità scelta da Linux.
    rates: BTreeMap<u8, u64>,
    /// Router e priorità per cui NOVA OS ha accettato gruppi, visti quando l'accordo è in chiaro, e messaggi arrivati così
    /// a una velocità di 802.11n.
    agreements: BTreeSet<([u8; 6], u8)>,
    grouped: u64,
    /// Il messaggio trattenuto, quanti ne deve ancora lasciar passare, e quanti sono stati trattenuti.
    late: Option<(Vec<u8>, u32)>,
    delayed: u64,
    leaks: Vec<String>,
    /// Indirizzi con cui NOVA OS è entrato in ogni rete, e con cui ha cercato quelle vicine.
    joined: BTreeMap<Vec<u8>, BTreeSet<[u8; 6]>>,
    searched: BTreeSet<[u8; 6]>,
    /// Indirizzo del router che ha dato il nome a ogni rete, e quelli a cui NOVA OS ha mostrato l'indirizzo del
    /// costruttore.
    routers: BTreeMap<[u8; 6], Vec<u8>>,
    shown: BTreeSet<[u8; 6]>,
}

impl Air {
    fn note(&mut self, sender: usize, frame: &[u8]) {
        self.counts[sender] += 1;
        self.note_agreement(sender, frame);
        self.encrypted += u64::from(is_encrypted(frame));
        self.questions += u64::from(sender == 1 && frame.starts_with(&[0xd0, 0x40]));
        if sender == 0
            && is_encrypted(frame)
            && let Some(([computer, router], _)) = frame[4..].as_chunks().0.split_first_chunk()
            && computer[0] & 1 == 0
        {
            self.link = Some([*computer, *router]);
        }
        if sender == 1
            && let Some((header, body)) = frame.split_first_chunk::<24>()
            && let (Some(&router), Some(&own)) =
                (header[4..].first_chunk(), header[10..].first_chunk())
        {
            match header[0] {
                // Prima del nome, che qui è sempre la prima voce, ci sono quattro byte.
                0 => {
                    let length = body.get(5).copied().unwrap_or_default();
                    let name = body.get(6..6 + usize::from(length)).unwrap_or_default();
                    self.routers.insert(router, name.into());
                    self.joined.entry(name.into()).or_default().insert(own);
                }
                0x40 => {
                    self.searched.insert(own);
                }
                _ => {}
            }
            if own == FACTORY {
                // Collegato a quella rete, il computer cerca le altre con lo stesso indirizzo. Prima non deve.
                if router != [0xff; 6] || self.shown.is_empty() {
                    self.shown.insert(router);
                }
            } else if own[0] & 2 == 0 {
                let text = format!("{REPORT}indirizzo di un costruttore trasmesso");
                self.leaks.push(text);
            }
        }
        if let Some(secret) = SECRETS.iter().find(|secret| contains(frame, secret)) {
            let secret = String::from_utf8_lossy(secret);
            self.leaks.push(format!("{REPORT}in chiaro \"{secret}\""));
        }
    }
}

impl Air {
    /// Ogni rete deve vedere un computer diverso, e sempre lo stesso.
    fn check_addresses(&self) -> Result<(), Error> {
        let mut all = BTreeSet::new();
        let mut total = 0;
        for (name, addresses) in &self.joined {
            let name = String::from_utf8_lossy(name);
            println!("{REPORT}{name}: {} indirizzi", addresses.len());
            // Alla seconda NOVA OS si presenta anche con l'indirizzo della scheda.
            // Una password sbagliata non si conserva, e neanche l'indirizzo. Con WPA3 la rete la rifiuta prima che il
            // computer chieda di entrare.
            let expected = if ["NOVA prova", CARD_NETWORK].contains(&&*name) {
                2
            } else {
                1
            };
            if addresses.len() != expected {
                return Err(format!("{name}: indirizzi {addresses:02x?}").into());
            }
            total += addresses.len();
            all.extend(addresses);
        }
        if self.joined.len() != 4 || all.len() != total {
            return Err(format!("indirizzi in comune: {:02x?}", self.joined).into());
        }
        let only_searched = self.searched.difference(&all).count();
        println!("{REPORT}{only_searched} indirizzi usati solo per cercare");
        if only_searched < 5 {
            return Err("ricerche con lo stesso indirizzo".into());
        }
        self.check_shown()
    }

    /// L'indirizzo della scheda si vede solo nella rete per cui la prova lo sceglie.
    fn check_shown(&self) -> Result<(), Error> {
        let mut shown = self.shown.iter().map(|router| self.routers.get(router));
        if shown.len() != 1
            || shown.next().flatten().map(Vec::as_slice) != Some(CARD_NETWORK.as_bytes())
        {
            return Err(format!("indirizzo della scheda mostrato a {:02x?}", self.shown).into());
        }
        Ok(())
    }
}

impl Air {
    /// Un messaggio del router e la velocità scelta da Linux. Vero se fa parte di un gruppo.
    fn note_rate(&mut self, frame: &[u8], rate: u8) -> bool {
        let Some((header, _)) = frame.split_first_chunk::<26>() else {
            return false;
        };
        if !is_encrypted(frame) || header[4] & 1 != 0 {
            return false;
        }
        *self.rates.entry(rate).or_default() += 1;
        let router = header[10..].first_chunk().copied().unwrap_or_default();
        let is_grouped = rate != BASIC
            && header[0] == 0x88
            && self.agreements.contains(&(router, header[24] & 0xf));
        self.grouped += u64::from(is_grouped);
        is_grouped
    }

    /// NOVA OS accetta, o il router chiude, un accordo per una priorità.
    fn note_agreement(&mut self, sender: usize, frame: &[u8]) {
        let Some((header, body)) = frame.split_first_chunk::<24>() else {
            return;
        };
        if header[..2] != [0xd0, 0] {
            return;
        }
        let router = header[16..].first_chunk().copied().unwrap_or_default();
        match (sender, body) {
            (1, [3, 1, _, 0, 0, wanted, ..]) => {
                self.agreements.insert((router, wanted >> 2 & 0xf));
            }
            (0, [3, 2, _, which, ..]) => {
                self.agreements.remove(&(router, which >> 4));
            }
            _ => {}
        }
    }

    /// I dati devono essere arrivati a gruppi, e a una velocità che senza 802.11n non esiste.
    fn check_rates(&self) -> Result<(), Error> {
        let mut fast = 0;
        for (&rate, count) in &self.rates {
            if rate == BASIC {
                println!("{REPORT}dal router alle velocità di base: {count} messaggi di dati");
                continue;
            }
            let speed = speed(rate);
            println!(
                "{REPORT}dal router a {},{} Mbit/s (802.11n, MCS {}{}): {count} messaggi di dati",
                speed / 10,
                speed % 10,
                rate & 0x7f,
                if rate & 0x80 != 0 {
                    ", pausa breve"
                } else {
                    ""
                }
            );
            if speed > FASTEST_BASIC {
                fast += count;
            }
        }
        println!(
            "{REPORT}{} messaggi a gruppi, {} consegnati in ritardo",
            self.grouped, self.delayed
        );
        if fast < 500 || self.grouped < 500 || self.delayed < 20 {
            return Err("802.11n non usato, o troppo poco".into());
        }
        Ok(())
    }
}

/// Dal registro del router, prima che spegnesse le reti.
fn repeated_segments(log: &str) -> Option<u64> {
    let (before, _) = log.split_once(" ripetuti")?;
    before.rsplit(' ').next()?.parse().ok()
}

/// Decimi di Mbit/s di una velocità di 802.11n su 20 MHz: numero, con il bit alto se la pausa tra i simboli è breve.
fn speed(rate: u8) -> u32 {
    const ONE_STREAM: [u32; 8] = [65, 130, 195, 260, 390, 520, 585, 650];
    let index = rate & 0x7f;
    let speed = ONE_STREAM[usize::from(index % 8)] * (u32::from(index / 8) + 1);
    if rate & 0x80 != 0 {
        speed * 10 / 9
    } else {
        speed
    }
}

/// Dati, protetti con le chiavi concordate.
fn is_encrypted(frame: &[u8]) -> bool {
    matches!(frame, [kind, flags, ..] if kind & 0x0c == 0x08 && flags & 0x40 != 0)
}

fn contains(frame: &[u8], text: &[u8]) -> bool {
    frame.windows(text.len()).any(|part| part == text)
}

/// Accende il router e attende NOVA OS sul socket della rete, in altri thread. `has_cable` vale se il computer ha anche
/// una scheda con il cavo.
pub(crate) fn start(
    directory: &Path,
    output: &Path,
    log: &Path,
    has_cable: bool,
) -> Result<Router, Error> {
    let [kernel, content] = prepare(output)?;
    let socket = directory.join("radio.sock");
    let radio = UnixListener::bind(&socket)?;
    let computer = UnixListener::bind(network::path(directory))?;
    let control = has_cable.then(|| qmp::path(directory));
    let log = log.with_extension("router.log");
    let mut arguments: Vec<String> = [
        "-machine",
        "q35",
        "-accel",
        "tcg",
        "-m",
        "512",
        "-display",
        "none",
        "-no-reboot",
        "-nodefaults",
        "-append",
        "console=ttyS0 quiet panic=-1",
    ]
    .map(Into::into)
    .into();
    for (name, value) in [
        ("-kernel", option_value(&kernel)?),
        ("-initrd", option_value(&content)?),
        ("-serial", format!("file:{}", option_value(&log)?)),
        ("-device", "virtio-serial-pci".into()),
        (
            "-chardev",
            format!("socket,id=radio,path={}", option_value(&socket)?),
        ),
        ("-device", "virtserialport,chardev=radio,name=radio".into()),
    ] {
        arguments.extend([name.into(), value]);
    }
    let machine = Command::new("qemu-system-x86_64")
        .args(arguments)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|error| format!("impossibile avviare il router: {error}"))?;
    let air = Arc::new(Mutex::new(Air::default()));
    let router = Router {
        machine,
        air: air.clone(),
        log,
    };
    thread::spawn(move || {
        if let Err(error) = connect(&radio, &computer, control.as_deref(), &air) {
            eprintln!("avviso: radio simulata interrotta: {error}");
        }
    });
    Ok(router)
}

impl Router {
    /// Controlla che in aria nulla di segreto sia passato in chiaro, e che l'indirizzo della scheda si sia visto
    /// solo dove l'utente lo ha scelto.
    pub(crate) fn check_page(&self) -> Result<(), Error> {
        self.check_air()?;
        lock(&self.air).check_shown()
    }

    fn check_air(&self) -> Result<(), Error> {
        let air = lock(&self.air);
        println!(
            "{REPORT}{} messaggi dal router e {} da NOVA OS, {} cifrati. Log del router: {}",
            air.counts[0],
            air.counts[1],
            air.encrypted,
            self.log.display()
        );
        if !air.leaks.is_empty() {
            return Err(air.leaks.join("\n").into());
        }
        // Almeno la richiesta di un indirizzo.
        if air.encrypted == 0 {
            return Err("nessun messaggio cifrato".into());
        }
        Ok(())
    }

    /// Lo stesso, dopo una connessione vera e una falsa chiusura.
    pub(crate) fn check(&self) -> Result<(), Error> {
        self.check_air()?;
        let air = lock(&self.air);
        air.check_addresses()?;
        air.check_rates()?;
        let repeated = repeated_segments(&fs::read_to_string(&self.log)?)
            .ok_or("il router non dice quanti dati ha ripetuto")?;
        println!("{REPORT}{repeated} segmenti TCP ripetuti dal router");
        // Senza rimettere in ordine i gruppi, quasi ogni messaggio in ritardo andrebbe perso.
        if repeated > air.delayed / 2 {
            return Err("messaggi a gruppi persi invece che rimessi in ordine".into());
        }
        // Se i dati non fossero passati da qui il controllo non varrebbe nulla.
        if air.encrypted < 1000 {
            return Err("troppo pochi messaggi cifrati".into());
        }
        if air.goodbyes == 0 || air.questions < air.goodbyes {
            let text = format!(
                "{} false chiusure, {} domande di conferma",
                air.goodbyes, air.questions
            );
            return Err(text.into());
        }
        Ok(())
    }
}

fn lock(air: &Mutex<Air>) -> std::sync::MutexGuard<'_, Air> {
    air.lock().unwrap_or_else(PoisonError::into_inner)
}

fn connect(
    radio: &UnixListener,
    computer: &UnixListener,
    control: Option<&Path>,
    air: &Arc<Mutex<Air>>,
) -> io::Result<()> {
    let (radio, _) = radio.accept()?;
    let from_router = radio.try_clone()?;
    let shared = air.clone();
    let path = control.map(Path::to_path_buf);
    thread::spawn(move || until_end(receive_from_router(from_router, path.as_deref(), &shared)));
    let (computer, _) = computer.accept()?;
    if let Some(control) = control {
        // NOVA OS impiega secondi ad arrivare alle schede: trova il cavo già scollegato.
        network::set_cable(&mut Qmp::connect(control)?, CARD, false)?;
    }
    lock(air).computer = Some(computer.try_clone()?);
    until_end(receive_from_computer(computer, radio, air));
    Ok(())
}

/// Una delle macchine si è spenta: non è un errore.
fn until_end(result: io::Result<()>) {
    if let Err(error) = result
        && !matches!(
            error.kind(),
            ErrorKind::UnexpectedEof | ErrorKind::BrokenPipe | ErrorKind::ConnectionReset
        )
    {
        eprintln!("avviso: radio simulata interrotta: {error}");
    }
}

/// Un messaggio radio per volta, dopo la sua lunghezza e la velocità scelta da Linux.
fn receive_from_router(
    mut radio: UnixStream,
    control: Option<&Path>,
    air: &Mutex<Air>,
) -> io::Result<()> {
    let mut data = vec![0; 1 << 16];
    loop {
        let mut length = [0; 2];
        radio.read_exact(&mut length)?;
        let message = &mut data[..u16::from_be_bytes(length).into()];
        radio.read_exact(message)?;
        let Some((&mut rate, message)) = message.split_first_mut() else {
            continue;
        };
        let Some((envelope, frame)) = Envelope::decode(message) else {
            continue;
        };
        let mut is_grouped = false;
        let goodbye;
        let mut air = lock(air);
        let (envelope, frame) = if !frame.is_empty() {
            air.note(0, frame);
            is_grouped = air.note_rate(frame, rate);
            (envelope, frame)
        } else if envelope.signal == 0 {
            if let Some(control) = control.map(Path::to_path_buf) {
                thread::spawn(move || until_end(plug(&control)));
            }
            continue;
        } else {
            // Come farebbe un estraneo: indirizzi giusti, nessuna chiave.
            let Some([computer, router]) = air.link else {
                continue;
            };
            air.goodbyes += 1;
            goodbye = [
                &[0xc0, 0, 0, 0],
                &computer[..],
                &router,
                &router,
                &[0, 0, 7, 0],
            ]
            .concat();
            let envelope = Envelope {
                channel: CHANNEL,
                signal: -40,
            };
            (envelope, &goodbye[..])
        };
        if frame.len() > MAX_FRAME {
            continue;
        }
        let mut packets = Vec::new();
        split(envelope, frame, |packet| {
            packets.extend((packet.len() as u32).to_be_bytes());
            packets.extend(packet);
        });
        air.pass(packets, is_grouped);
    }
}

impl Air {
    /// Consegna a NOVA OS un messaggio, già diviso in pacchetti. Ogni tanto ne trattiene uno di un gruppo.
    fn pass(&mut self, packets: Vec<u8>, is_grouped: bool) {
        if is_grouped && self.late.is_none() && self.grouped.is_multiple_of(LATE_ONE_IN) {
            self.delayed += 1;
            self.late = Some((packets, LATE_BY));
            return;
        }
        let mut ready = packets;
        // Non resta fermo a lungo: anche gli annunci delle reti contano.
        if let Some((late, wait)) = &mut self.late {
            *wait -= 1;
            if *wait == 0 {
                ready.append(late);
                self.late = None;
            }
        }
        if let Some(computer) = &mut self.computer
            && computer.write_all(&ready).is_err()
        {
            self.computer = None;
        }
    }
}

/// Collega il cavo per poco.
fn plug(control: &Path) -> io::Result<()> {
    let mut control = Qmp::connect(control)?;
    network::set_cable(&mut control, CARD, true)?;
    thread::sleep(CABLE_TIME);
    network::set_cable(&mut control, CARD, false)
}

/// Un pacchetto Ethernet per volta, dopo la sua lunghezza come vuole QEMU.
fn receive_from_computer(
    mut computer: UnixStream,
    mut radio: UnixStream,
    air: &Mutex<Air>,
) -> io::Result<()> {
    let mut joiner = Joiner::default();
    let mut data = vec![0; 1 << 16];
    loop {
        let mut length = [0; 4];
        computer.read_exact(&mut length)?;
        let length = u32::from_be_bytes(length) as usize;
        let packet = data.get_mut(..length).ok_or(ErrorKind::InvalidData)?;
        computer.read_exact(packet)?;
        if let Some((envelope, frame)) = joiner.add(packet) {
            lock(air).note(1, frame);
            let length = (Envelope::LENGTH + frame.len()) as u16;
            let start = [&length.to_be_bytes()[..], &envelope.encode()].concat();
            radio.write_all(&[&start, frame].concat())?;
        }
    }
}

/// Kernel e contenuto della macchina, pronti in `output`.
fn prepare(output: &Path) -> Result<[PathBuf; 2], Error> {
    let directory = output.join("router-wifi");
    let packages = directory.join("pacchetti");
    let extracted = directory.join("estratti");
    let complete = extracted.join("completi");
    if !complete.is_file() {
        fs::create_dir_all(&packages)?;
        for (path, fingerprint) in PACKAGES {
            let name = path.rsplit('/').next().unwrap_or(path);
            let file = packages.join(name);
            if !file.is_file() || limine::sha256(&file)? != fingerprint {
                eprintln!("Scarico {name}");
                // L'archivio di Ubuntu non ha una connessione cifrata: vale l'impronta.
                limine::download_with("=http", &format!("{ARCHIVE}{path}"), &file)?;
                limine::verify(&file, fingerprint)?;
            }
            image::execute(
                Command::new("dpkg-deb")
                    .arg("--extract")
                    .arg(&file)
                    .arg(&extracted),
            )?;
        }
        fs::write(&complete, "")?;
    }

    let mut archive = Archive::default();
    for folder in ["bin", "lib", "lib64", "moduli", "proc", "sys", "dev"] {
        archive.add(folder, None);
    }
    for (source, target) in FILES {
        let folder = match target.split_once('/') {
            Some(("moduli", _)) => MODULES,
            Some(("lib", _)) => "usr/lib/x86_64-linux-gnu",
            _ => "",
        };
        let content = read(&extracted.join(folder).join(source))
            // Alcuni pacchetti usano ancora la vecchia cartella.
            .or_else(|error| {
                let old = extracted.join("lib/x86_64-linux-gnu").join(source);
                read(&old).map_err(|_| error)
            })?;
        archive.add(target, Some(&content));
    }
    for name in LIBRARIES {
        let content = read(&Path::new("/lib/x86_64-linux-gnu").join(name))?;
        archive.add(&format!("lib/{name}"), Some(&content));
    }
    let linker = read(&Path::new("/lib64").join(LINKER))?;
    archive.add(&format!("lib64/{LINKER}"), Some(&linker));
    archive.add("init", Some(&read(&program(&directory)?)?));
    let content = directory.join("contenuto.cpio");
    fs::write(&content, archive.finish())?;
    Ok([extracted.join(KERNEL), content])
}

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|error| format!("{}: {error}", path.display()).into())
}

/// Compila `network/nova-wifi-router`, senza librerie esterne.
fn program(directory: &Path) -> Result<PathBuf, Error> {
    let name = "nova-wifi-router";
    let directory = directory.join("programma");
    image::execute(
        cargo::command()
            .args(["build", "--release", "--locked", "--quiet"])
            .args(["--package", name, "--target", TARGET])
            .arg("--target-dir")
            .arg(&directory)
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env("RUSTFLAGS", "-Ctarget-feature=+crt-static -Cstrip=symbols"),
    )?;
    Ok(directory.join(TARGET).join("release").join(name))
}

/// Archivio cpio, nel formato `newc` che Linux legge all'avvio.
#[derive(Default)]
struct Archive {
    data: Vec<u8>,
    count: u32,
}

impl Archive {
    /// Aggiunge un programma, o una cartella se manca il contenuto.
    fn add(&mut self, name: &str, content: Option<&[u8]>) {
        const FOLDER: u32 = 0o040_755;
        const PROGRAM: u32 = 0o100_755;
        let mode = if content.is_some() { PROGRAM } else { FOLDER };
        self.write(name, mode, content.unwrap_or_default());
    }

    fn write(&mut self, name: &str, mode: u32, content: &[u8]) {
        self.count += 1;
        let [name_length, length] = [name.len() + 1, content.len()].map(|length| length as u32);
        // Numero, tipo, proprietario e gruppo, collegamenti, data, lunghezza, quattro dispositivi, nome, controllo.
        let fields = [
            self.count,
            mode,
            0,
            0,
            1,
            0,
            length,
            0,
            0,
            0,
            0,
            name_length,
            0,
        ];
        self.data.extend(b"070701");
        for field in fields {
            self.data.extend(format!("{field:08x}").as_bytes());
        }
        self.data.extend(name.as_bytes());
        self.data.push(0);
        self.align();
        self.data.extend(content);
        self.align();
    }

    fn align(&mut self) {
        self.data.resize(self.data.len().next_multiple_of(4), 0);
    }

    fn finish(mut self) -> Vec<u8> {
        self.write("TRAILER!!!", 0, &[]);
        self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives_have_the_expected_layout() {
        let mut archive = Archive::default();
        archive.add("bin", None);
        archive.add("init", Some(b"ciao!"));
        let data = archive.finish();
        assert_eq!(data.len() % 4, 0);
        assert!(data.starts_with(b"07070100000001000041ed"));
        // Intestazione di 110 byte, nome con lo zero finale, allineamento.
        let second = &data[116..];
        assert!(second.starts_with(b"07070100000002000081ed"));
        assert_eq!(&second[54..62], b"00000005");
        assert_eq!(&second[94..102], b"00000005");
        assert_eq!(&second[110..124], b"init\0\0ciao!\0\0\0");
        assert!(contains(&data, b"TRAILER!!!\0"));
    }

    #[test]
    fn high_rates_and_groups_are_counted() {
        for (rate, expected) in [(0, 65), (5, 520), (7, 650), (0x87, 722), (15, 1300)] {
            assert_eq!(speed(rate), expected);
        }
        let mut data = [0; 40];
        data[..2].copy_from_slice(&[0x88, 0x42]);
        data[10] = 2;
        let mut agreement = [0; 33];
        agreement[0] = 0xd0;
        agreement[16] = 2;
        agreement[24..].copy_from_slice(&[3, 1, 7, 0, 0, 2, 0x10, 0, 0]);
        let mut air = Air::default();
        assert!(!air.note_rate(&data, 7), "nessun accordo");
        air.note_agreement(1, &agreement);
        assert!(air.note_rate(&data, 7));
        assert!(!air.note_rate(&data, BASIC));
        data[24] = 1;
        assert!(!air.note_rate(&data, 7), "un'altra priorità");
        assert_eq!((air.grouped, air.rates[&7]), (1, 3));
        assert!(air.check_rates().is_err());

        let log = "Router: pausa. TCP: 859 segmenti, 3 ripetuti\nRouter: reti accese";
        assert_eq!(repeated_segments(log), Some(3));
        assert_eq!(repeated_segments("Router: reti accese"), None);
    }

    #[test]
    fn secrets_in_the_air_are_noticed() {
        let mut air = Air::default();
        air.note(0, &[0x08, 0x42, 1, 2, 3]);
        air.note(1, &[0x80, 0, 1]);
        air.note(1, &[]);
        assert_eq!((air.counts, air.encrypted), ([1, 2], 1));
        assert!(air.leaks.is_empty());
        let from = |address: [u8; 6]| {
            let mut frame = [0; 24];
            frame[0] = 0x08;
            frame[10..16].copy_from_slice(&address);
            frame
        };
        air.note(1, &from([2, 1, 1, 1, 1, 1]));
        assert!(air.leaks.is_empty());
        let frame = [
            &from([2, 1, 1, 1, 1, 1])[..],
            b"testo che nessuno deve leggere",
        ]
        .concat();
        air.note(1, &frame);
        assert_eq!(air.leaks.len(), 1);
        air.note(1, &from([0, 1, 1, 1, 1, 1]));
        assert_eq!(air.leaks.len(), 2);
        air.note(1, &from(FACTORY));
        assert_eq!(air.shown.len(), 1);
    }
}
