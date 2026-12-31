//! Disco degli scenari che usano i file: una partizione ext4 creata dagli strumenti di Linux, che al
//! termine ne controllano anche il contenuto.

use std::fs::{self, File};
use std::io::Read as _;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use nova_app_manifest::Processor;
use nova_backup::{Archive, Existing, RecoveryKey};
use nova_package::{SecretKey, hand_over};
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR, Size};
use nova_sdk::project::copy_folder;

use crate::architecture::Architecture;
use crate::desktop::Script;
use crate::std_library;
use crate::{
    Error, cargo, claude_code, crafts, disk, engine, image, intelligence, known_cards, linux,
    local_store, natural_voice, package, refresh, repository, sdk, writings,
};

const MIB: u64 = 1 << 20;
pub(crate) const DISK: u64 = 248 * MIB;
/// Partizione usata dalla prova.
pub(crate) const VOLUME: std::ops::Range<u64> = MIB..241 * MIB;
/// Byte del disco fuori da [`VOLUME`], qualunque sia la sua dimensione.
pub(crate) const REST: u64 = DISK - (VOLUME.end - VOLUME.start);
/// Partizione vicina, che non deve cambiare.
pub(crate) const NEIGHBOR: std::ops::Range<u64> = 241 * MIB..242 * MIB;
/// Identificatore della partizione, nella forma scritta tra i parametri di avvio.
pub(crate) const SYSTEM: &str = "00000000-0000-0000-0000-000000000001";
/// Spazio in più per il motore del browser.
const ENGINE: u64 = 400 * MIB;
pub(crate) const PATTERN: u8 = 0xa5;

// Gli stessi valori sono in userland/nova-test-program, `files.rs`: vanno cambiati insieme.
pub(crate) const FROM_LINUX: &str = "scritto da Linux\n";
pub(crate) const FROM_NOVA: &str = "scritto da NOVA OS\n";
const LARGE: usize = 3 << 20;
/// Dipende dai numeri usati da userland/nova-backup-test.
const RECOVERY: &str = "TSCW-SSJT-YEDF-CADT-ZFS7-R85T-1GD1-ZN1N-FVNG";
/// Lo scrive userland/nova-std-test, `files.rs`.
const FROM_STD: &str = "scritto con la libreria standard\n";

fn large_content() -> Vec<u8> {
    (0..LARGE).map(|index| (index / 7 % 251) as u8).collect()
}

fn content_path(directory: &Path) -> PathBuf {
    directory.join("contenuto")
}

fn volume_path(directory: &Path) -> PathBuf {
    directory.join("volume.img")
}

/// `programs` indica nome e file dei programmi da aggiungere.
pub(crate) fn create(directory: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    create_larger(directory, programs, 0)
}

/// Come [`create`], con un disco più grande di `extra` byte.
fn create_larger(directory: &Path, programs: &[(&str, PathBuf)], extra: u64) -> Result<(), Error> {
    let content = add_programs(directory, programs)?;
    let volume = volume_path(directory);
    format(&content, &volume, VOLUME.end - VOLUME.start + extra)?;

    let disk = File::create(disk::path(directory, 0))?;
    disk.set_len(DISK + extra)?;
    write_table(&disk, 1, extra)?;
    let length = VOLUME.end - VOLUME.start + extra;
    copy_used((&File::open(&volume)?, 0), (&disk, VOLUME.start), length)?;
    let neighbor = vec![PATTERN; (NEIGHBOR.end - NEIGHBOR.start) as usize];
    disk.write_all_at(&neighbor, NEIGHBOR.start + extra)?;
    Ok(())
}

/// Completa il contenuto del volume con le cartelle e i programmi che ci sono sempre.
pub(crate) fn add_programs(
    directory: &Path,
    programs: &[(&str, PathBuf)],
) -> Result<PathBuf, Error> {
    let content = content_path(directory);
    for folder in ["documenti", "dati", "programmi"] {
        fs::create_dir_all(content.join(folder))?;
    }
    for (name, program) in programs {
        // Si installa a parte: qui occuperebbe solo spazio.
        if *name != engine::NAME {
            fs::copy(program, content.join("programmi").join(name))?;
        }
    }
    fs::write(content.join("documenti/linux.txt"), FROM_LINUX)?;
    Ok(content)
}

/// Copia `length` byte in un file nuovo, senza le parti vuote: possono essere molti gibibyte, che così non occupano
/// spazio. Di ogni file si indica la posizione da cui cominciare.
pub(crate) fn copy_used(
    (source, first): (&File, u64),
    (target, start): (&File, u64),
    length: u64,
) -> Result<(), Error> {
    let mut part = vec![0; 1 << 20];
    let mut position = 0;
    while position < length {
        let count = part.len().min((length - position) as usize);
        let part = &mut part[..count];
        source.read_exact_at(part, first + position)?;
        if part.iter().any(|byte| *byte != 0) {
            target.write_all_at(part, start + position)?;
        }
        position += count as u64;
    }
    Ok(())
}

/// Sostituisce la tabella di [`create`] con una per un disco con settori da 4096 byte.
pub(crate) fn use_large_sectors(directory: &Path) -> Result<(), Error> {
    let disk = File::options().write(true).open(disk::path(directory, 0))?;
    let start = vec![0; VOLUME.start as usize];
    disk.write_all_at(&start, 0)?;
    disk.write_all_at(&start[..64 << 10], DISK - (64 << 10))?;
    write_table(&disk, 8, 0)
}

/// `block` indica quanti [`SECTOR`] contiene ogni settore del disco.
pub(crate) fn write_table(disk: &File, block: u32, extra: u64) -> Result<(), Error> {
    let volume = VOLUME.start..VOLUME.end + extra;
    let neighbor = NEIGHBOR.start + extra..NEIGHBOR.end + extra;
    let partitions = [(volume, 1), (neighbor, 2)].map(|(range, id)| Partition {
        kind: LINUX_DATA,
        id: Guid::new(id),
        first: range.start / SECTOR as u64,
        sectors: (range.end - range.start) / SECTOR as u64,
    });
    let sectors = (DISK + extra) / SECTOR as u64;
    let size = Size { sectors, block };
    nova_partition::create(size, Guid::new(3), &partitions, |sector, data| {
        disk.write_all_at(data, sector * SECTOR as u64)
    })
    .map_err(|error| format!("tabella delle partizioni non creata: {error:?}"))?;
    Ok(())
}

/// Crea un volume ext4 con il contenuto di una cartella.
pub(crate) fn format(content: &Path, volume: &Path, size: u64) -> Result<(), Error> {
    File::create(volume)?.set_len(size)?;
    image::execute(
        Command::new("mkfs.ext4")
            .args(["-q", "-F", "-b", "4096", "-d"])
            .arg(content)
            .arg(volume),
    )
}

/// Come [`format`], in una parte di un disco già creato: `first` e `size` sono in byte.
pub(crate) fn format_part(content: &Path, disk: &Path, first: u64, size: u64) -> Result<(), Error> {
    image::execute(
        Command::new("mkfs.ext4")
            .args(["-q", "-F", "-b", "4096", "-E", &format!("offset={first}")])
            .arg("-d")
            .arg(content)
            .arg(disk)
            .arg((size / 4096).to_string()),
    )
}

/// Come [`format`], con le impronte che servono a controllare il contenuto. Vedere `image::seal`.
pub(crate) fn format_sealed(content: &Path, volume: &Path, size: u64) -> Result<(), Error> {
    let length = nova_sealed_volume::content_length(size)
        .ok_or_else(|| format!("un volume di {size} byte non si può controllare"))?;
    format(content, volume, length)?;
    let mut data = fs::read(volume)?;
    data.resize(size as usize, 0);
    nova_sealed_volume::seal(&mut data).ok_or("impronte del volume non calcolate")?;
    Ok(fs::write(volume, data)?)
}

pub(crate) fn check_filesystem(volume: &Path) -> Result<(), Error> {
    image::execute(Command::new("e2fsck").arg("-fn").arg(volume))
}

/// Cartelle con il contenuto del volume del sistema e di quello dei dati, per la sessione dell'ospite.
pub(crate) fn separate_contents(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<[PathBuf; 2], Error> {
    add_services(directory, architecture)?;
    add_services(directory, architecture)?;
    let programs = ["sessione", "copie"].map(|name| Ok((name, find(programs, name)?.clone())));
    let programs: Vec<_> = programs.into_iter().collect::<Result<_, Error>>()?;
    separate(directory, &programs)
}

/// Come [`separate_contents`], per il sistema come lo riceverà chi lo usa.
pub(crate) fn separate_real(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<[PathBuf; 2], Error> {
    let programs = prepare_real(directory, programs, architecture)?;
    let [system, data] = separate(directory, &programs)?;
    for folder in [
        "programmi/sistema",
        "programmi/compatibilita",
        "programmi/intelligenza",
        "voce",
    ] {
        fs::rename(data.join(folder), system.join(folder))?;
    }
    Ok([system, data])
}

fn separate(directory: &Path, programs: &[(&str, PathBuf)]) -> Result<[PathBuf; 2], Error> {
    let data = content_path(directory);
    let system = directory.join("sistema");
    // Il punto in cui compaiono le applicazioni, che stanno tra i dati.
    fs::create_dir_all(system.join("programmi/applicazioni"))?;
    for (name, program) in programs {
        fs::copy(program, system.join("programmi").join(name))?;
    }
    for folder in ["servizi", "aggiornamenti", "sfondi", "suoni"] {
        fs::rename(data.join(folder), system.join(folder))?;
    }
    Ok([system, data])
}

/// Scelte dei permessi incomplete, che il servizio deve mettere da parte.
const DAMAGED_CHOICES: &str = "nova-permessi 1\n1000 standard editor rete";

/// Come [`create`], con i servizi dichiarati nel repository e altri quattro che il sistema deve
/// escludere.
pub(crate) fn create_system(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let services = content_path(directory).join("servizi");
    for (name, declaration) in [
        ("errato", "pagine = molte\n"),
        ("orfano", "pagine = 100\ndipendenze = assente\n"),
        ("enorme", "pagine = 100000000\n"),
        ("vuoto", "pagine = 100\n"),
    ] {
        fs::create_dir_all(services.join(name))?;
        fs::write(services.join(name).join("servizio.txt"), declaration)?;
    }
    add_services(directory, architecture)?;
    fs::write(
        content_path(directory).join("permessi/scelte.txt"),
        DAMAGED_CHOICES,
    )?;
    create(directory, programs)
}

/// Come [`create`], con il programma che prova gli accessi al posto di quelli del sistema.
pub(crate) fn create_identity(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    // Il secondo utente trova preferenze dei suoni che il servizio non sa leggere.
    let sounds = content_path(directory).join("preferenze-suoni");
    fs::create_dir_all(&sounds)?;
    fs::write(sounds.join("1001.txt"), DAMAGED_SOUNDS)?;
    create_with_test(directory, programs, "prova-identita", architecture)
}

const DAMAGED_SOUNDS: &str = "nova-suoni 1\nprofilo inventato\n";

/// Come [`create`], con il programma delle copie automatiche e quello che lo prova.
pub(crate) fn create_backups(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    add_services(directory, architecture)?;
    let [test, agent] = [
        find(programs, "prova-copie-automatiche")?,
        find(programs, "copie")?,
    ];
    create(
        directory,
        &[("sessione", test.clone()), ("copie", agent.clone())],
    )
}

/// Come [`create`], con il programma che ripara i dischi e quello che lo prova.
pub(crate) fn create_repairs(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    add_services(directory, architecture)?;
    let test = find(programs, "prova-riparazione")?;
    let repair = find(programs, "riparazione-dischi")?;
    create(
        directory,
        &[
            ("sessione", test.clone()),
            ("riparazione-dischi", repair.clone()),
        ],
    )
}

/// Come [`create`], con il motore del browser e il programma che lo prova. Con `is_real` è quello vero, altrimenti uno che
/// si comporta male.
pub(crate) fn create_engine(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    is_real: bool,
    architecture: Architecture,
) -> Result<(), Error> {
    add_services(directory, architecture)?;
    add_translator(directory, &linux::translator(architecture)?)?;
    let folder = content_path(directory).join("programmi");
    let extra = if is_real {
        link_engine(&folder.join("motore"))?;
        ENGINE
    } else {
        copy_fake_engine(&folder.join("motore-finto"))?;
        0
    };
    let test = find(programs, "prova-motore")?;
    let programs = ["accesso", "sessione"].map(|name| (name, test.clone()));
    create_larger(directory, &programs, extra)
}

/// Solo collegamenti: sono centinaia di MiB, e nessuno li cambia.
fn link_engine(target: &Path) -> Result<(), Error> {
    let source = engine::folder()?.join(engine::ENGINE);
    image::execute(Command::new("cp").arg("-al").arg(source).arg(target))
}

fn copy_fake_engine(target: &Path) -> Result<(), Error> {
    let target = target.join("usr/bin");
    fs::create_dir_all(&target)?;
    fs::copy(linux::fake_engine()?, target.join("nova-engine"))?;
    Ok(())
}

/// Installa NOVA Browser, con il motore vero o con quello che si comporta male.
fn install_browser(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    script: Script,
) -> Result<(), Error> {
    let is_real = !matches!(
        script,
        Script::BrowserFaults
            | Script::BrowserHistory
            | Script::BrowserHidden
            | Script::BrowserMemory
    );
    let folder = content_path(directory)
        .join("programmi/applicazioni")
        .join(engine::NAME);
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(nova_app_manifest::FILE), engine::manifest()?)?;
    fs::copy(
        find(programs, engine::NAME)?,
        folder.join(nova_app_manifest::PROGRAM),
    )?;
    let target = folder.join(engine::ENGINE);
    if is_real {
        link_engine(&target)?;
    } else {
        copy_fake_engine(&target)?;
    }
    if !matches!(script, Script::Real | Script::BrowserReal) {
        // Mai nel sistema da usare: con questa autorità chiunque potrebbe mettersi al posto di un sito.
        fs::write(
            folder.join("autorita-di-prova.der"),
            nova_net_simulator::tls::AUTHORITY,
        )?;
    }
    package::seal(&folder, &SecretKey::new(&[1; 32]))?;
    add_translator(directory, &linux::translator(Architecture::X86_64)?)
}

/// Ciò che è passato dalla scheda di rete mentre si usava NOVA Browser.
pub(crate) fn network_dump(directory: &Path) -> PathBuf {
    directory.join("rete.pcap")
}

/// NOVA Browser non deve aver chiesto nulla alla rete, nemmeno il nome di un sito.
pub(crate) fn check_browser(directory: &Path) -> Result<(), Error> {
    let dump = fs::read(network_dump(directory))?;
    // Il sistema chiede almeno un indirizzo: senza, la prova non guarderebbe nulla.
    if !dump
        .windows(CARD_ADDRESS.len())
        .any(|part| part == CARD_ADDRESS)
    {
        return Err("la scheda di rete non ha trasmesso nulla".into());
    }
    let text = dump.to_ascii_lowercase();
    for name in ["esempio", "example", "tempo"] {
        if text.windows(name.len()).any(|part| part == name.as_bytes()) {
            return Err(format!("NOVA Browser ha chiesto «{name}» alla rete").into());
        }
    }
    Ok(())
}

/// La cronologia di mario c'è ancora, e nulla sul disco dice quali pagine contiene. Anna non ne ha.
pub(crate) fn check_history(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let folder = |user| format!("/utenti/{user}/applicazioni/standard/nova-browser");
    let history = read_file(&volume, &format!("{}/cronologia", folder(1000)))?;
    if history.is_empty() {
        return Err("la cronologia di mario non è stata conservata".into());
    }
    let choices = read_file(&volume, &format!("{}/scelte.txt", folder(1000)))?;
    for data in [&history, &choices] {
        for page in ["ricette", "Dolci", "nova.invalid"] {
            if data.windows(page.len()).any(|part| part == page.as_bytes()) {
                return Err(format!("«{page}» si legge sul disco").into());
            }
        }
    }
    expect_file(&volume, &format!("{}/cronologia", folder(1001)), b"")
}

/// La password usata in una pagina non si legge sul disco: né nell'archivio, né in ciò che conserva il browser.
pub(crate) fn check_passwords(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let folder = "/utenti/1000/applicazioni/standard";
    for name in [
        "rustyvault/password.vault",
        "nova-browser/cronologia",
        "nova-browser/scelte.txt",
    ] {
        let data = read_file(&volume, &format!("{folder}/{name}"))?;
        for secret in ["zattera", "cavallo batteria"] {
            if data
                .windows(secret.len())
                .any(|part| part == secret.as_bytes())
            {
                return Err(format!("«{secret}» si legge in {name}").into());
            }
        }
    }
    Ok(())
}

/// NOVA Browser deve aver conservato i programmi con cui il motore disegna, e cifrati: chiusi, non dicono nulla di sé.
pub(crate) fn check_engine_programs(directory: &Path) -> Result<(), Error> {
    /// In byte. Prepararne solo una parte lascerebbe lente le prime pagine.
    const LEAST: usize = 100_000;
    let path = "/utenti/1000/applicazioni/standard/nova-browser/programmi";
    let programs = read_file(&extract(directory)?, path)?;
    if programs.len() < LEAST {
        return Err(format!("programmi del motore: {} byte conservati", programs.len()).into());
    }
    if programs.windows(4).any(|part| part == b"\x7fELF") {
        return Err("i programmi del motore non sono cifrati".into());
    }
    Ok(())
}

/// Lo stesso valore è in `vm.rs`.
const CARD_ADDRESS: [u8; 6] = [0x52, 0x54, 0x00, 0x4e, 0x4f, 0x56];

/// La prima pagina deve coincidere con quella attesa, tranne piccole differenze di calcolo tra processori.
pub(crate) fn check_engine(directory: &Path, output: &Path) -> Result<(), Error> {
    let image = read_file(&extract(directory)?, "/utenti/1000/motore.rgba")?;
    engine::check_image(&image, output)
}

/// Come [`create`], con il programma che prova la VPN, e due servizi che si interrompono a comando.
pub(crate) fn create_vpn(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    add_services(directory, architecture)?;
    let services = content_path(directory).join("servizi");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    copy_program(
        &architecture
            .system_programs(&root)
            .join("nova-faulty-network-service"),
        &services.join("rete/programma"),
    )?;
    fs::copy(
        find(programs, "guasto-vpn")?,
        services.join("vpn/programma"),
    )?;
    let test = find(programs, "prova-vpn")?;
    create(
        directory,
        &["accesso", "sessione"].map(|name| (name, test.clone())),
    )
}

/// Come [`create`], con il programma che prova il Wi-Fi: un ospite non riceve il servizio, quindi crea un utente.
pub(crate) fn create_wifi(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    add_services(directory, architecture)?;
    let test = find(programs, "prova-wifi")?;
    create(
        directory,
        &["accesso", "sessione"].map(|name| (name, test.clone())),
    )
}

/// Come [`create`], con un programma che apre finestre al posto della sessione.
pub(crate) fn create_windows(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    session: &str,
    architecture: Architecture,
) -> Result<(), Error> {
    let program = find(programs, session)?;
    add_services(directory, architecture)?;
    create(directory, &[("sessione", program.clone())])
}

/// Come [`create_windows`], con un riconoscimento dei gesti che si interrompe a comando.
pub(crate) fn create_interaction(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let program = find(programs, "prova-interazione")?;
    add_services(directory, architecture)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    copy_program(
        &architecture
            .system_programs(&root)
            .join("nova-faulty-gesture-manager"),
        &content_path(directory).join("servizi/gesti/programma"),
    )?;
    create(directory, &[("sessione", program.clone())])
}

/// Come [`create_interaction`], con un amministratore che può autorizzare le schede.
pub(crate) fn create_hotplug(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let program = find(programs, "prova-interazione")?;
    add_services(directory, architecture)?;
    create(
        directory,
        &["accesso", "sessione"].map(|name| (name, program.clone())),
    )
}

/// Come [`create_hotplug`], con il programma che prova le schede ricordate e il loro elenco.
pub(crate) fn create_known_cards(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let program = find(programs, "prova-schede")?;
    add_services(directory, architecture)?;
    fs::write(
        content_path(directory)
            .join(nova_device_access::FOLDER)
            .join(nova_device_access::FILE),
        known_cards::LIST,
    )?;
    create(
        directory,
        &["accesso", "sessione"].map(|name| (name, program.clone())),
    )
}

/// Come [`create_identity`], con il programma che prova i permessi e un'applicazione installata.
pub(crate) fn create_permissions(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let application = content_path(directory).join("programmi/applicazioni/editor");
    fs::create_dir_all(&application)?;
    let manifest = "# Applicazione di prova\n\
                    identificativo = editor\n\
                    nome = Editor\n\
                    versione = 1.0.0\n\
                    editore = NOVA OS\n\
                    permesso = documenti: Aprire i tuoi file\n\
                    permesso = modifica-documenti: Salvare i tuoi file\n\
                    permesso = rete: Controllare gli aggiornamenti\n\
                    permesso = rete-locale: Trovare le stampanti\n\
                    permesso = connessioni-in-ingresso: Ricevere file dagli altri tuoi computer\n\
                    permesso = microfono: Dettare un testo\n\
                    permesso = schermo: Aggiungere immagini dello schermo\n\
                    permesso = notifiche: Avvisarti alla fine di una stampa\n";
    write_manifest(&application, manifest, architecture)?;
    fs::copy(
        find(programs, "prova-permessi")?,
        application.join("programma"),
    )?;
    package::seal(&application, &SecretKey::new(&[1; 32]))?;
    // Il primo utente trova un file che nessuna password può aprire.
    let secrets = content_path(directory).join("segreti");
    fs::create_dir_all(&secrets)?;
    fs::write(secrets.join("1000.txt"), "nova-segreti 1\nchiave 00\n")?;
    create_with_test(directory, programs, "prova-permessi", architecture)
}

/// Come [`create_identity`], con il programma che prova i pacchetti e quelli che installa.
pub(crate) fn create_packages(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let program = find(programs, "prova-pacchetti")?;
    let packages = content_path(directory).join("programmi/pacchetti");
    fs::create_dir_all(&packages)?;
    let owner = SecretKey::new(&[1; 32]);
    let stranger = SecretKey::new(&[2; 32]);
    let heir = SecretKey::new(&[3; 32]);
    let create = |file: &str, name: &str, version: &str, key, rest: &str| -> Result<_, Error> {
        let folder = directory.join("pacchetti").join(file);
        fs::create_dir_all(folder.join("risorse/immagini"))?;
        let manifest = format!(
            "identificativo = {name}\nnome = {name}\nversione = {version}\neditore = Prova\n{rest}"
        );
        write_manifest(&folder, &manifest, architecture)?;
        if name == "editor" {
            fs::copy(program, folder.join(nova_app_manifest::PROGRAM))?;
            // Uno solo supera la memoria con cui arriva un pacchetto: gli altri rallenterebbero la prova.
            let length = if version == "1.0.0" { 3 << 20 } else { 10_000 };
            let large: Vec<u8> = (0..length).map(|index| (index % 251) as u8).collect();
            fs::write(folder.join("risorse/immagini/grande"), large)?;
            fs::write(folder.join("risorse/vuoto"), "")?;
        } else {
            fs::write(folder.join(nova_app_manifest::PROGRAM), "nessuno")?;
        }
        let output = packages.join(format!("{file}.nova"));
        package::write(&folder, key, &output)?;
        Ok(output)
    };
    let needs = "richiede = motore 1.0.0\n";
    create("motore-1", "motore", "1.0.0", &owner, "")?;
    create("editor-1", "editor", "1.0.0", &owner, needs)?;
    create("editor-2", "editor", "2.0.0", &owner, needs)?;
    create("editor-estraneo", "editor", "3.0.0", &stranger, needs)?;
    // La nuova chiave è autorizzata da quella del proprietario, che dopo non vale più.
    let change = hand_over("editor", &owner, &heir.public());
    create(
        "editor-3",
        "editor",
        "3.0.0",
        &heir,
        &format!("{needs}{change}\n"),
    )?;
    // Non è per questo computer.
    let other = other_processor(architecture);
    create("altro-processore", "altrove", "1.0.0", &owner, &other)?;
    create("editor-vecchia-chiave", "editor", "4.0.0", &owner, needs)?;
    let altered = create("editor-alterato", "editor", "2.1.0", &owner, needs)?;
    let mut content = fs::read(&altered)?;
    *content.last_mut().ok_or("pacchetto vuoto")? ^= 1;
    fs::write(&altered, content)?;
    create_with_test(directory, programs, "prova-pacchetti", architecture)
}

/// Come [`create_identity`], con la sessione del sistema, una scrivania di prova e applicazioni già
/// installate.
pub(crate) fn create_applications(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let test = find(programs, "prova-pacchetti")?;
    for (name, version, task, rest) in [
        ("motore", "1.4.0", "servire", ""),
        (
            "breve",
            "1.0.0",
            "finire",
            "richiede = motore 1.2.0\npermesso = documenti: Aprire i tuoi file\n",
        ),
        ("lunga", "1.0.0", "attendere", ""),
        ("alterata", "1.0.0", "finire", ""),
        ("non-firmata", "1.0.0", "finire", ""),
        ("incompleta", "1.0.0", "finire", "richiede = motore 2.0.0\n"),
        ("per-linux", "1.0.0", "finire", "ambiente = linux\n"),
    ] {
        let folder = content_path(directory)
            .join("programmi/applicazioni")
            .join(name);
        fs::create_dir_all(folder.join("risorse"))?;
        let manifest = format!(
            "identificativo = {name}\nnome = {name}\nversione = {version}\neditore = Prova\n{rest}"
        );
        write_manifest(&folder, &manifest, architecture)?;
        fs::write(folder.join("risorse/compito"), task)?;
        let program = folder.join(nova_app_manifest::PROGRAM);
        fs::copy(test, &program)?;
        if name != "non-firmata" {
            package::seal(&folder, &SecretKey::new(&[1; 32]))?;
        }
        if name == "alterata" {
            let mut content = fs::read(&program)?;
            *content.last_mut().ok_or("programma vuoto")? ^= 1;
            fs::write(&program, content)?;
        }
    }
    create_with_desktop(directory, programs, "prova-pacchetti", architecture)
}

/// La vera sessione, con un'applicazione che usa la rete, e i servizi di rete e audio che si interrompono a comando.
pub(crate) fn create_restored(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    const NAME: &str = "collegata";
    let desktop = with_desktop(directory, programs, "prova-pacchetti", architecture)?;
    let content = content_path(directory);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (service, program) in [
        ("rete", "nova-faulty-network-service"),
        ("audio", "nova-faulty-audio-service"),
    ] {
        copy_program(
            &architecture.system_programs(&root).join(program),
            &content.join("servizi").join(service).join("programma"),
        )?;
    }
    let folder = content.join("programmi/applicazioni").join(NAME);
    fs::create_dir_all(folder.join("risorse"))?;
    write_manifest(
        &folder,
        &format!(
            "identificativo = {NAME}\nnome = Collegata\nversione = 1.0.0\neditore = Prova\n\
             permesso = rete: Provare la rete\n"
        ),
        architecture,
    )?;
    fs::write(folder.join("risorse/compito"), "collegarsi")?;
    fs::copy(
        find(programs, "prova-pacchetti")?,
        folder.join(nova_app_manifest::PROGRAM),
    )?;
    package::seal(&folder, &SecretKey::new(&[1; 32]))?;
    create(directory, &desktop)
}

/// Come [`create_applications`], con i soli pacchetti delle applicazioni create con il kit. L'utente ha già acceso
/// l'intelligenza artificiale, con il modello delle prove.
pub(crate) fn create_kit(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let content = content_path(directory);
    intelligence::add(&content, find(programs, "intelligenza")?, architecture)?;
    intelligence::install_trial(&content)?;
    let choices = content.join("utenti/1000/intelligenza");
    fs::create_dir_all(&choices)?;
    fs::write(choices.join("scelta.txt"), "accesa\nprova\n")?;
    let packages = content_path(directory).join("programmi/pacchetti");
    fs::create_dir_all(&packages)?;
    sdk::create_packages(directory, &packages, architecture)?;
    create_with_desktop(directory, programs, "prova-pacchetti", architecture)
}

/// Come [`create_applications`], con pacchetti di caratteri. Non sono caratteri veri: nessuno qui li interpreta. Li
/// controlla userland/nova-packages-test, `fonts.rs`, che ha gli stessi valori.
pub(crate) fn create_fonts(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    const LENGTH: usize = (12 << 20) + 5;
    let content = content_path(directory);
    let installed = content.join("programmi/applicazioni");
    let manifest = |name: &str, version: u8, rest: &str| {
        format!(
            "identificativo = {name}\nnome = {name}\nversione = {version}.0.0\neditore = Prova\n{rest}"
        )
    };
    let test = find(programs, "prova-pacchetti")?;
    for (name, task) in [
        ("lettrice", "caratteri"),
        ("custode", "conservare"),
        ("attesa", "attendere"),
    ] {
        let folder = installed.join(name);
        fs::create_dir_all(folder.join("risorse"))?;
        write_manifest(&folder, &manifest(name, 1, ""), architecture)?;
        fs::write(folder.join("risorse/compito"), task)?;
        fs::copy(test, folder.join(nova_app_manifest::PROGRAM))?;
        package::seal(&folder, &SecretKey::new(&[1; 32]))?;
    }
    let write = |folder: &Path, name: &str, version: u8| -> Result<(), Error> {
        let font: Vec<u8> = (0..LENGTH)
            .map(|position| (position % 251) as u8 ^ version)
            .collect();
        fs::create_dir_all(folder)?;
        let text = manifest(name, version, "tipo = caratteri\n");
        write_manifest(folder, &text, architecture)?;
        fs::write(folder.join(nova_package::FONT), font)?;
        fs::write(folder.join(nova_package::FONT_LICENSE), "Prova\n")?;
        Ok(())
    };
    // Si guasta dopo l'installazione.
    let damaged = installed.join("guasti");
    write(&damaged, "guasti", 1)?;
    package::seal(&damaged, &system_key())?;
    let file = damaged.join(nova_package::FONT);
    let mut font = fs::read(&file)?;
    font[LENGTH / 2] ^= 1;
    fs::write(file, font)?;

    let packages = content.join("programmi/pacchetti");
    fs::create_dir_all(&packages)?;
    let stranger = SecretKey::new(&[1; 32]);
    for (file, version, key) in [
        ("caratteri-1", 1, &system_key()),
        ("caratteri-2", 2, &system_key()),
        ("caratteri-estranei", 1, &stranger),
        ("caratteri-alterati", 1, &system_key()),
        ("caratteri-incompleti", 1, &system_key()),
    ] {
        let folder = directory.join("pacchetti").join(file);
        write(&folder, "coreano", version)?;
        let output = packages.join(format!("{file}.nova"));
        package::write(&folder, key, &output)?;
        let mut data = fs::read(&output)?;
        match file {
            "caratteri-alterati" => {
                let middle = data.len() / 2;
                data[middle] ^= 1;
            }
            "caratteri-incompleti" => data.truncate(data.len() - 1000),
            _ => continue,
        }
        fs::write(output, data)?;
    }
    create_with_desktop(directory, programs, "prova-pacchetti", architecture)
}

/// Come [`create_applications`], con i caratteri cinesi, giapponesi e coreani e un'applicazione che li usa.
pub(crate) fn create_writings(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    writings::install(&content_path(directory), find(programs, "prova-scritture")?)?;
    create_with_desktop(directory, programs, "prova-pacchetti", architecture)
}

/// La vera sessione, con la scrivania di prova.
fn create_with_desktop(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    test: &str,
    architecture: Architecture,
) -> Result<(), Error> {
    create(
        directory,
        &with_desktop(directory, programs, test, architecture)?,
    )
}

/// Aggiunge i servizi e restituisce i programmi di una sessione, con accesso e scrivania di prova.
fn with_desktop<'a>(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    test: &str,
    architecture: Architecture,
) -> Result<Vec<(&'a str, PathBuf)>, Error> {
    let test = find(programs, test)?;
    add_services(directory, architecture)?;
    let session = find(programs, "sessione")?;
    Ok(vec![
        ("accesso", test.clone()),
        ("scrivania", test.clone()),
        ("sessione", session.clone()),
    ])
}

/// Aggiunge ai documenti di mario alcune versioni da installare.
pub(crate) fn add_versions(content: &Path, files: &[(&str, &[u8])]) -> Result<(), Error> {
    let documents = content.join("utenti/1000/documenti");
    for (name, data) in files {
        let path = documents.join(name);
        fs::write(&path, data)?;
        File::open(path)?.set_modified(UNIX_EPOCH + DOCUMENTS_TIME)?;
    }
    Ok(())
}

/// Come [`create_applications`], con applicazioni per Linux: una con le librerie, una che le usa e una che
/// offre una cartella già usata. `linux` contiene i programmi per Linux.
pub(crate) fn create_linux_applications(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    linux: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    const NETWORK: &str = "permesso = rete: Provare la rete\n\
                           permesso = rete-locale: Raggiungere il router\n\
                           permesso = connessioni-in-ingresso: Rispondere ad altri programmi\n";
    let needs = "richiede = libreria-c 2.39.0\n";
    let (loader, folder, others) = match architecture {
        Architecture::X86_64 => ("ld-linux-x86-64.so.2", "lib64", "lib/x86_64-linux-gnu"),
        Architecture::Arm64 => ("ld-linux-aarch64.so.1", "lib", "lib/aarch64-linux-gnu"),
    };
    let libraries = [
        (loader, folder),
        ("libc.so.6", others),
        ("libgcc_s.so.1", others),
    ];
    let test: [(&str, &str); 2] = [("dash", "bin"), ("prova-linux-dinamica", "usr/bin")];
    for (name, version, rest, script, files) in [
        ("libreria-c", "2.39.0", "", None, &libraries[..]),
        (
            "prova-linux",
            "1.0.0",
            &format!("{needs}{NETWORK}"),
            Some(LINUX_SCRIPT),
            &test,
        ),
        (
            "attesa",
            "1.0.0",
            needs,
            Some("#!/bin/dash\necho In attesa\nread nulla < /dev/zero\n"),
            &test[..1],
        ),
        (
            "doppia",
            "1.0.0",
            needs,
            Some("#!/bin/dash\n"),
            &[("dash", "bin"), ("libc.so.6", "lib")],
        ),
    ] {
        let folder = content_path(directory)
            .join("programmi/applicazioni")
            .join(name);
        for (file, target) in files {
            let target = folder.join(nova_app_manifest::ROOT).join(target);
            fs::create_dir_all(&target)?;
            copy_program(find(linux, file)?, &target.join(file))?;
        }
        fs::create_dir_all(&folder)?;
        let manifest = format!(
            "identificativo = {name}\nnome = {name}\nversione = {version}\neditore = Prova\n\
             ambiente = linux\n{rest}"
        );
        write_manifest(&folder, &manifest, architecture)?;
        if let Some(script) = script {
            fs::write(folder.join(nova_app_manifest::PROGRAM), script)?;
        }
        package::seal(&folder, &SecretKey::new(&[1; 32]))?;
    }
    add_translator(directory, find(linux, "linux")?)?;
    create_with_desktop(directory, programs, "prova-pacchetti", architecture)
}

/// Come sopra, con una sola applicazione che contiene programmi di Ubuntu e quello di prova. Con `has_sound` anche quelli
/// che suonano, e può chiedere il microfono.
pub(crate) fn create_linux_tools(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    linux: &[(&str, PathBuf)],
    script: &str,
    has_sound: bool,
    architecture: Architecture,
) -> Result<(), Error> {
    const TEST: &str = "prova-linux";
    let folder = content_path(directory).join("programmi/applicazioni/strumenti");
    let root = folder.join(nova_app_manifest::ROOT);
    linux::copy_tools(&root)?;
    let microphone = if has_sound {
        linux::copy_sound_tools(&root)?;
        "permesso = microfono: Registrare\n"
    } else {
        ""
    };
    copy_program(find(linux, TEST)?, &root.join("usr/bin").join(TEST))?;
    fs::write(folder.join(nova_app_manifest::PROGRAM), script)?;
    let manifest = format!(
        "identificativo = strumenti\nnome = Strumenti\nversione = 1.0.0\neditore = Prova\n\
         ambiente = linux\npermesso = rete: Provare la rete\n\
         permesso = connessioni-in-ingresso: Offrire pagine\n{microphone}"
    );
    write_manifest(&folder, &manifest, architecture)?;
    package::seal(&folder, &SecretKey::new(&[1; 32]))?;
    add_translator(directory, find(linux, "linux")?)?;
    create_with_desktop(directory, programs, "prova-pacchetti", architecture)
}

/// Ciò che esegue i programmi per Linux.
pub(crate) fn add_translator(directory: &Path, translator: &Path) -> Result<(), Error> {
    let folder = content_path(directory).join("programmi/compatibilita");
    fs::create_dir_all(&folder)?;
    fs::copy(translator, folder.join("linux"))?;
    Ok(())
}

/// Al primo avvio la rete è negata, al secondo è concessa.
const LINUX_SCRIPT: &str = r#"#!/bin/dash
set -eu
[ "$HOME $PWD $#" = "/dati /dati 0" ]
for folder in /segreto /documenti /programmi/applicazioni /applicazione/nuovo /usr/nuovo; do
    if mkdir "$folder" 2>/dev/null || [ -e "$folder" ]; then
        echo "Accesso inatteso: $folder"
        exit 1
    fi
done
echo temporaneo > /tmp/prova.txt
if [ -e avviata.txt ]; then
    echo "Shell avviata: secondo avvio"
    exec prova-linux-dinamica rete 10.0.2.2
fi
echo "Shell avviata: primo avvio"
echo si > avviata.txt
prova-linux-dinamica rete-negata
exit 5
"#;

/// Come [`create_windows`], con la sessione del sistema, una scrivania di prova e un'applicazione che legge
/// appunti e schermo.
pub(crate) fn create_sharing(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let test = find(programs, "prova-condivisione")?;
    let folder = content_path(directory).join("programmi/applicazioni/lettore");
    fs::create_dir_all(&folder)?;
    let manifest = "identificativo = lettore\n\
                    nome = Lettore\n\
                    versione = 1.0.0\n\
                    editore = Prova\n\
                    permesso = schermo: Aggiungere immagini dello schermo\n\
                    permesso = appunti: Incollare ciò che copi altrove\n";
    write_manifest(&folder, manifest, architecture)?;
    fs::copy(test, folder.join(nova_app_manifest::PROGRAM))?;
    package::seal(&folder, &SecretKey::new(&[1; 32]))?;
    create_with_desktop(directory, programs, "prova-condivisione", architecture)
}

/// Cartella pubblicata dal server di prova.
pub(crate) fn repository_path(directory: &Path) -> PathBuf {
    directory.join("archivio")
}

/// File delle applicazioni grandi di [`create_repository`].
const MANY: usize = 300;

/// Quattro kibibyte: così in ogni pezzo scaricato ci sono decine di file, come in un'applicazione vera.
fn large_file(name: &str, file: usize) -> String {
    format!("{name} {file:0>4096}")
}

/// Come [`create_identity`], con un'applicazione installata e un archivio che ne ha una versione successiva.
pub(crate) fn create_repository(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let owner = SecretKey::new(&[1; 32]);
    let write = |folder: &Path, name: &str, version: &str, rest: &str| -> Result<(), Error> {
        fs::create_dir_all(folder)?;
        let manifest = format!(
            "identificativo = {name}\nnome = {name}\nversione = {version}\neditore = Prova\n{rest}"
        );
        write_manifest(folder, &manifest, architecture)?;
        fs::write(folder.join(nova_app_manifest::PROGRAM), version)?;
        Ok(())
    };
    let installed = content_path(directory).join("programmi/applicazioni/editor");
    write(&installed, "editor", "1.0.0", "")?;
    package::seal(&installed, &owner)?;

    let archive = repository_path(directory);
    fs::create_dir_all(&archive)?;
    for (name, version, rest) in [
        ("motore", "1.5.0", ""),
        ("disegno", "1.0.0", "richiede = motore 1.0.0\n"),
        ("editor", "1.1.0", ""),
        ("editor", "2.0.0", ""),
        // Più recente, ma non per questo computer.
        ("editor", "3.0.0", &other_processor(architecture)),
    ] {
        let file = format!("{name}-{version}");
        let folder = directory.join("pacchetti").join(&file);
        write(&folder, name, version, rest)?;
        package::write(&folder, &owner, &archive.join(format!("{file}.nova")))?;
    }
    // Abbastanza file perché gli scaricamenti si alternino.
    for number in 1..=3 {
        let name = format!("grande-{number}");
        let folder = directory.join("pacchetti").join(&name);
        write(&folder, &name, "1.0.0", "")?;
        for file in 0..MANY {
            let part = folder.join(format!("risorse/{}", file / 40));
            fs::create_dir_all(&part)?;
            fs::write(part.join(format!("{file}.txt")), large_file(&name, file))?;
        }
        package::write(&folder, &owner, &archive.join(format!("{name}.nova")))?;
    }
    let manager = SecretKey::new(&[3; 32]);
    repository::write(&archive, "Prova", 1, &manager)?;
    let programs_folder = content_path(directory).join("programmi");
    let source = format!("http://10.0.2.100/archivio {}\n", manager.public());
    fs::write(programs_folder.join("archivio.txt"), source)?;
    create_with_test(directory, programs, "prova-pacchetti", architecture)
}

/// Come [`create_system`], con un servizio audio che si guasta a comando.
pub(crate) fn create_sound_fault(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    add_services(directory, architecture)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    copy_program(
        &architecture
            .system_programs(&root)
            .join("nova-faulty-audio-service"),
        &content_path(directory).join("servizi/audio/programma"),
    )?;
    let session = find(programs, "prova-guasto-audio")?;
    create(directory, &[("sessione", session.clone())])
}

fn create_with_test(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    test: &str,
    architecture: Architecture,
) -> Result<(), Error> {
    let program = find(programs, test)?;
    add_services(directory, architecture)?;
    create(
        directory,
        &["accesso", "sessione"].map(|name| (name, program.clone())),
    )
}

/// Riga del manifesto di un'applicazione che su `architecture` non si può usare.
fn other_processor(architecture: Architecture) -> String {
    let other = match architecture {
        Architecture::X86_64 => Architecture::Arm64,
        Architecture::Arm64 => Architecture::X86_64,
    };
    format!("processore = {}\n", other.processor().name())
}

/// Il manifesto di un'applicazione compilata per `architecture`, se non dichiara già un processore. Quello di x86-64 si
/// può sottintendere; caratteri e modelli non ne hanno uno.
fn manifest_for(text: &str, architecture: Architecture) -> String {
    let mut lines = text.lines();
    let is_known = lines.any(|line| {
        ["tipo = caratteri", "tipo = modello"].contains(&line) || line.starts_with("processore")
    });
    let processor = architecture.processor();
    if is_known || processor == Processor::default() {
        text.into()
    } else {
        format!("{}\nprocessore = {}\n", text.trim_end(), processor.name())
    }
}

/// Scrive [`manifest_for`] nella cartella dell'applicazione.
fn write_manifest(folder: &Path, text: &str, architecture: Architecture) -> Result<(), Error> {
    let text = manifest_for(text, architecture);
    fs::write(folder.join(nova_app_manifest::FILE), text)?;
    Ok(())
}

pub(crate) fn find<'a>(programs: &'a [(&str, PathBuf)], test: &str) -> Result<&'a PathBuf, Error> {
    let program = programs.iter().find(|(name, _)| *name == test);
    let (_, program) = program.ok_or_else(|| format!("programma {test} assente"))?;
    Ok(program)
}

/// Suoni di sistema e loro catalogo.
pub(crate) const SOUNDS: &str = "assets/audio";

/// Firma le versioni del sistema.
pub(crate) fn system_key() -> SecretKey {
    SecretKey::new(&[4; 32])
}

/// Aggiunge i servizi del sistema e le cartelle che usano.
fn add_services(directory: &Path, architecture: Architecture) -> Result<(), Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let content = content_path(directory);
    for (name, package) in [
        ("registro", "services/nova-audit"),
        ("identita", "services/nova-identity"),
        ("permessi", "services/nova-permission-engine"),
        ("segreti", "services/nova-secrets-service"),
        ("gesti", "services/nova-gesture-manager"),
        ("preferenze", "services/nova-preferences-service"),
        ("pacchetti", "applications/nova-package-service"),
        ("rete", "network/nova-network-service"),
        ("audio", "audio/nova-audio-service"),
        ("suoni", "audio/nova-sound-manager"),
        ("aggiornamenti", "services/nova-update-service"),
        ("orologio", "services/nova-clock-service"),
    ] {
        let package = Path::new(package);
        let binary = package.file_name().unwrap_or_default();
        let service = content.join("servizi").join(name);
        fs::create_dir_all(&service)?;
        fs::create_dir_all(content.join(name))?;
        let declaration = root.join(package).join("servizio.txt");
        fs::copy(declaration, service.join("servizio.txt"))?;
        let program = architecture.system_programs(&root).join(binary);
        let copy = service.join("programma");
        copy_program(&program, &copy)?;
        // Senza `build.rs` il linker non usa la disposizione di NOVA OS, e a volte va bene lo stesso.
        nova_elf::Program::parse_for(&fs::read(&copy)?, 0, architecture.machine())
            .map_err(|error| format!("il servizio {name} non si può avviare: {error:?}"))?;
    }
    for (name, directory, program) in [
        (
            "display",
            "graphics/nova-graphics-server",
            std_library::graphics_server(architecture),
        ),
        (
            "vpn",
            "network/nova-vpn-service",
            std_library::vpn(architecture),
        ),
        (
            "wifi",
            "network/nova-wifi-service",
            std_library::wifi(architecture),
        ),
        (
            nova_clock_protocol::network::FOLLOWER,
            "services/nova-network-time",
            std_library::network_time(architecture),
        ),
        (
            nova_net_protocol::names::TRANSLATOR,
            "network/nova-encrypted-names",
            std_library::encrypted_names(architecture),
        ),
    ] {
        let service = content.join("servizi").join(name);
        fs::create_dir_all(&service)?;
        let declaration = root.join(directory).join("servizio.txt");
        fs::copy(declaration, service.join("servizio.txt"))?;
        fs::copy(program, service.join("programma"))?;
    }
    copy_folder(
        &root.join("docs/design/wallpapers"),
        &content.join("sfondi"),
    )?;
    for folder in [
        "utenti",
        "programmi/applicazioni",
        "diagnostica",
        "preferenze-suoni",
        "schede",
        "autorita",
    ] {
        fs::create_dir_all(content.join(folder))?;
    }
    copy_folder(&root.join(SOUNDS), &content.join("suoni"))?;
    let key = system_key().public().to_string();
    fs::write(content.join("aggiornamenti/chiave.txt"), key)?;
    Ok(())
}

/// Controlla la partizione con gli strumenti di Linux e tutto il resto del disco.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (path, expected) in [
        ("/documenti/linux.txt", FROM_LINUX.as_bytes()),
        ("/documenti/nova.txt", FROM_NOVA.as_bytes()),
        ("/documenti/grande.bin", &large_content()),
    ] {
        expect_file(&volume, path, expected)?;
    }
    // Eliminato dalla prova.
    expect_file(&volume, "/temporaneo", b"")
}

/// Come [`check`], per i file scritti tramite il gestore dei volumi.
pub(crate) fn check_managed(directory: &Path) -> Result<(), Error> {
    expect_managed(&extract(directory)?)
}

/// File lasciati nel volume dalle prove del gestore.
pub(crate) fn expect_managed(volume: &Path) -> Result<(), Error> {
    for (path, expected) in [
        ("/documenti/linux.txt", FROM_LINUX),
        ("/documenti/nova.txt", FROM_NOVA),
        ("/documenti/ultimo.txt", FROM_NOVA),
        ("/documenti/prova", ""),
    ] {
        expect_file(volume, path, expected.as_bytes())?;
    }
    Ok(())
}

/// Come [`check`], per i file dei programmi.
pub(crate) fn check_programs(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    expect_file(&volume, "/dati/std.txt", FROM_STD.as_bytes())?;
    // Creati da programmi che non ne avevano il diritto, oppure eliminati.
    for path in [
        "/programmi/nuovo",
        "/segreto",
        "/dati/segreto",
        "/dati/lavoro",
    ] {
        expect_file(&volume, path, b"")?;
    }
    check_backup(directory, &volume)
}

pub(crate) const SHELL_DIRECTORY: &str = "terminal/nova-brush";

/// Come [`create`], con la sola shell, i suoi script e un programma che non deve poter avviare.
pub(crate) fn create_shell(directory: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    let data = content_path(directory).join("dati");
    copy_scripts(&data)?;
    fs::copy(find(programs, "hexyl")?, data.join("hexyl"))?;
    let needed: Vec<_> = ["brush", "hexyl"]
        .map(|name| find(programs, name).map(|program| (name, program.clone())))
        .into_iter()
        .collect::<Result<_, _>>()?;
    create(directory, &needed)
}

fn copy_scripts(target: &Path) -> Result<(), Error> {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(SHELL_DIRECTORY)
        .join("tests");
    fs::create_dir_all(target.join("script"))?;
    for name in ["tutti.sh", "differenze.sh", "differenze.txt"] {
        fs::copy(tests.join(name), target.join(name))?;
    }
    for file in fs::read_dir(tests.join("script"))? {
        let file = file?;
        fs::copy(file.path(), target.join("script").join(file.file_name()))?;
    }
    Ok(())
}

/// Gli script danno gli stessi risultati con la `bash` di questo computer.
pub(crate) fn check_shell(directory: &Path) -> Result<(), Error> {
    const BASH: &str = "/usr/bin/bash";
    let volume = extract(directory)?;
    let reference = directory.join("bash");
    copy_scripts(&reference)?;
    let mut scripts: Vec<_> = fs::read_dir(reference.join("script"))?
        .map(|file| Ok(file?.path()))
        .collect::<Result<_, Error>>()?;
    scripts.retain(|script| {
        script
            .extension()
            .is_some_and(|extension| extension == "sh")
    });
    scripts.sort();
    for script in scripts {
        let name = script.file_stem().ok_or("script senza nome")?;
        let name = name.to_str().ok_or("nome non valido")?;
        let output = Command::new(BASH)
            .arg(format!("script/{name}.sh"))
            .current_dir(&reference)
            .env_clear()
            .envs([("PATH", "/usr/bin"), ("LC_ALL", "C.UTF-8")])
            .env("SHELL_DI_PROVA", BASH)
            .output()
            .map_err(|error| format!("impossibile avviare bash: {error}"))?;
        let code = output.status.code().ok_or("bash interrotta")?;
        let mut expected = output.stdout;
        expected.extend(format!("stato {code}\n").bytes());
        expect_file(&volume, &format!("/dati/esiti-{name}.txt"), &expected)?;
        println!("Come bash: {name}");
    }
    let differences = fs::read(reference.join("differenze.txt"))?;
    expect_file(&volume, "/dati/esiti-differenze.txt", &differences)
}

/// Le copie fatte da NOVA OS si aprono anche su Linux, con la sola chiave di recupero.
fn check_backup(directory: &Path, volume: &Path) -> Result<(), Error> {
    let output = Command::new("debugfs")
        .args(["-R", &format!("rdump /dati/copie {}", directory.display())])
        .arg(volume)
        .output()
        .map_err(|error| format!("impossibile avviare debugfs: {error}"))?;
    let recovery = RecoveryKey::parse(RECOVERY).ok_or("chiave di recupero errata")?;
    let mut archive = Archive::open(&directory.join("copie"), &recovery)
        .map_err(|error| format!("{error}: {}", String::from_utf8_lossy(&output.stderr)))?;
    let copies = archive.copies()?;
    let [copy] = copies.as_slice() else {
        return Err(format!("copie inattese: {copies:?}").into());
    };
    let found = archive.check()?;
    if !(found.copies.is_empty() && found.files.is_empty()) {
        return Err(format!("copia alterata: {found:?}").into());
    }
    let target = directory.join("ripristinati");
    archive.restore(copy.id, None, &target, Existing::Keep)?;
    if fs::read(target.join("origine/nota.txt"))? != b"Latte, pane e uova\n" {
        return Err("contenuto inatteso nella copia".into());
    }
    Ok(())
}

/// I programmi per Linux hanno scritto solo dove potevano.
pub(crate) fn check_linux(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (path, expected) in [
        ("/documenti/linux.txt", FROM_LINUX),
        ("/dati/linux.txt", "scritto da un programma per Linux\n"),
        ("/dati/lavoro", ""),
        ("/programmi/nuovo", ""),
        ("/segreto", ""),
    ] {
        expect_file(&volume, path, expected.as_bytes())?;
    }
    Ok(())
}

/// Come [`create`], con ciò che serve al prototipo grafico.
pub(crate) fn create_graphics(directory: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    let design = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design");
    let resources = content_path(directory).join("programmi/risorse");
    copy_folder(&design.join("wallpapers"), &resources.join("wallpapers"))?;
    create(directory, programs)
}

/// Il prototipo grafico per Linux: `arguments` sono il comando di Cargo e ciò che lo segue.
pub(crate) fn reference_program(arguments: &[&str]) -> Result<(), Error> {
    graphics_command(arguments, &["--package", "nova-ui-prototype"])
}

/// Come [`reference_program`], per un programma che disegna le finestre attese. Usa le stesse funzioni
/// matematiche del servizio, per risultati identici.
pub(crate) fn reference_windows(example: &str, arguments: &[&str]) -> Result<(), Error> {
    let options = ["--package", "nova-compositor", "--example", example];
    let features = ["--no-default-features", "--features", "libm"];
    graphics_command(arguments, &[&options[..], &features].concat())
}

/// Come [`create_identity`], con il programma che prova le preferenze, un servizio che si interrompe a comando e un
/// file rovinato.
pub(crate) fn create_preferences(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let content = content_path(directory);
    fs::create_dir_all(content.join("preferenze"))?;
    fs::write(content.join("preferenze/1001.txt"), DAMAGED_PREFERENCES)?;
    // I servizi si aggiungono prima del volume, quindi il loro posto va preparato qui.
    add_services(directory, architecture)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    copy_program(
        &architecture
            .system_programs(&root)
            .join("nova-faulty-preferences-service"),
        &content.join("servizi/preferenze/programma"),
    )?;
    let program = find(programs, "prova-preferenze")?;
    create(
        directory,
        &["accesso", "sessione"].map(|name| (name, program.clone())),
    )
}

const COSMIC: &str = "aspetto = scuro\ntema-scuro = cosmic\n";
const RIGHT_BUTTONS: &str = "aspetto = scuro\ntema-scuro = cosmic\npulsanti-finestre = destra\n";
/// Diverso da quello iniziale, che il browser usa quando non legge le preferenze.
const NEW_YORK: &str = "fuso-orario = America/New_York\n";
const LARGER: &str = "aspetto = scuro\ntema-scuro = cosmic\ningrandimento = 150%\n";
const GLASS: &str = "aspetto = scuro\ntema-scuro = cosmic\ntrasparenza = accesa\n";
const READER: &str = "aspetto = scuro\ntema-scuro = deep-blue\ncontrasto = aumentato\ntesto = 200%\n\
                      lettore-schermo = acceso\n";
/// L'anello di una pressione prolungata avanza solo a ogni grado: le immagini attese non dipendono dall'istante.
const STILL: &str = "movimento = ridotto\n";
const DEEP_BLUE: &str = "aspetto = scuro\ntema-scuro = deep-blue\ntesto = 150%\n";

/// Come in `graphics/nova-desktop-test`, `examples/scrivania/main.rs`.
const SIDE: &str = "aspetto = scuro\ntema-scuro = deep-blue\ndock = lato\ntesto = 150%\n";

/// Manifesto delle impostazioni, come nel volume del sistema.
const SETTINGS: &str = include_str!("../../../graphics/rusty-settings/applicazione.txt");
/// Manifesto di RustyPhotos.
const PHOTOS: &str = include_str!("../../../graphics/rusty-photos/applicazione.txt");
/// Manifesto di RustyStore.
const STORE: &str = include_str!("../../../graphics/rusty-store/applicazione.txt");
/// Manifesto di RustyVault.
const VAULT: &str = include_str!("../../../graphics/rusty-vault/applicazione.txt");
/// Manifesto di RustyDisks.
const DISKS: &str = include_str!("../../../graphics/rusty-disks/applicazione.txt");
/// Manifesto di RustyFiles.
const FILES: &str = include_str!("../../../graphics/rusty-files/applicazione.txt");
/// Manifesto di RustyShot.
const SHOT: &str = include_str!("../../../graphics/rusty-shot/applicazione.txt");
/// Manifesto di RustySecurity.
const SECURITY: &str = include_str!("../../../graphics/rusty-security/applicazione.txt");
/// Operazioni già registrate quando comincia lo scenario `rustysecurity`.
const PAST_OPERATIONS: &str =
    include_str!("../../../graphics/nova-desktop-test/examples/scrivania/registro.txt");
/// Manifesto di RustyMonitor.
const ASSISTANT: &str = include_str!("../../../graphics/nova-assistant/applicazione.txt");
const MONITOR: &str = include_str!("../../../graphics/rusty-monitor/applicazione.txt");
/// Manifesto della shell in RustyTerminal.
const TERMINAL: &str = include_str!("../../../terminal/nova-brush/applicazione.txt");
/// Documenti di mario e di anna. Li conosce anche `graphics/nova-desktop-test`, `examples/scrivania/files.rs`.
pub(crate) const DOCUMENTS: [(&str, &str); 5] = [
    ("Ricette/pane.txt", "Farina\nAcqua\nLievito\n"),
    ("Viaggi/Lisbona/orari.txt", "Tram 28, ogni 10 minuti\n"),
    ("Viaggi/spese.csv", "voce;euro\ntreno;42\n"),
    ("bilancio.csv", "mese;euro\ngennaio;120\n"),
    (
        "lettera.txt",
        "Gentile Anna,\n\nti scrivo per raccontarti del viaggio a Lisbona.\n\nA presto,\nMario\n",
    ),
];
/// Fotografia che si aggiunge ai documenti.
const PHOTO: (&str, &[u8]) = (
    "Viaggi/Lisbona/panorama.jpg",
    include_bytes!("../../../graphics/nova-pictures/tests/immagini/panorama.jpg"),
);
/// Per lo scenario `pdfcraft`.
const LETTER: (&str, &[u8]) = ("lettera.pdf", include_bytes!("../tests/lettera.pdf"));
/// Per lo scenario `scelta-file`: un suono, e un file che ha solo il nome di un suono.
const CHOICES: [(&str, &[u8]); 2] = [
    (
        "Suoni/campanello.wav",
        include_bytes!("../../../assets/audio/system/notifications/NOVA_Chime.wav"),
    ),
    ("Suoni/rovinato.wav", b"non un suono\n"),
];
/// Per lo scenario `impostazioni-vpn`.
const VPN: (&str, &[u8]) = (
    "Casa.conf",
    include_bytes!("../../../graphics/nova-desktop-test/examples/scrivania/Casa.conf"),
);
/// Immagini dello scenario `rustyphotos`. L'ultima modificata è la prima.
const PICTURES: [(&str, &[u8]); 3] = [
    (
        "Immagini/Fiordo.jpg",
        include_bytes!("../../../docs/design/wallpapers/pure.jpg"),
    ),
    (
        "Immagini/Notte.jpg",
        include_bytes!("../../../docs/design/wallpapers/cosmic.jpg"),
    ),
    (
        "Immagini/Schermo 1.png",
        include_bytes!("../../../graphics/nova-pictures/tests/immagini/colori.png"),
    ),
];
/// Data dei documenti: il 20 dicembre 2026.
const DOCUMENTS_TIME: Duration = Duration::from_secs(1_797_760_800);

/// Li conosce anche `graphics/nova-desktop-test`, `examples/scrivania/services.rs`.
const RECIPE_PERMISSIONS: &str = "permesso = rete: Cerca ricette nuove.\n\
                                  permesso = microfono: Scrive le ricette sotto dettatura.\n";

/// Senza il permesso per gli appunti, perché Ctrl+V deve funzionare lo stesso.
const CRAFT_CHOICES: [&str; 5] = [
    "documenti consenti",
    "modifica-documenti consenti",
    "appunti nega",
    "microfono nega",
    "rete consenti",
];

const VSCODIUM_SETTINGS: &str = r#"{"workbench.startupEditor": "none", "workbench.reduceMotion": "on",
"chat.disableAIFeatures": true, "workbench.secondarySideBar.defaultVisibility": "hidden",
"git.enableSmartCommit": true}"#;
/// Un'estensione che lascia una traccia: un file nella cartella aperta.
const EXTENSION: [(&str, &str); 2] = [
    (
        "package.json",
        r#"{"name": "saluto", "displayName": "Saluto", "publisher": "prova", "version": "1.0.0",
"engines": {"vscode": "^1.100.0"}, "main": "./saluto.js", "activationEvents": ["onStartupFinished"]}"#,
    ),
    (
        "saluto.js",
        r#"const vscode = require("vscode");
exports.activate = () => {
  const folder = vscode.workspace.workspaceFolders[0].uri;
  const file = vscode.Uri.joinPath(folder, "estensione.txt");
  return vscode.workspace.fs.writeFile(file, Buffer.from("Ciao dall'estensione"));
};
"#,
    ),
];
const CLAUDE_CODE_SETTINGS: &str = r#"{"hasCompletedOnboarding":true,"theme":"light"}"#;
const CLAUDE_CODE_CHOICES: &str = "nova-permessi 1\n\
                                   1000 standard claude-code rete nega\n\
                                   1000 standard claude-code documenti consenti\n\
                                   1000 standard claude-code modifica-documenti consenti\n";

const NO_POWER_SOUNDS: &str = "nova-suoni 1\nprofilo personalizzato\nvolume 100\nmuto no\nbase standard\n\
                               spento alimentazione.avvio\nspento alimentazione.spegnimento\n";
/// I suoni di sistema si sovrappongono alla voce, come dice la decisione 0172: qui la registrazione deve contenere solo
/// le frasi.
const MUTED_SOUNDS: &str = "nova-suoni 1\nprofilo standard\nvolume 100\nmuto sì\nbase standard\n";
/// Quelli della sospensione, e quello di blocco che non si deve sentire. Gli altri si sovrapporrebbero.
const SLEEP_SOUNDS: &str = "nova-suoni 1\nprofilo personalizzato\nvolume 100\nmuto no\nbase standard\n\
                            acceso sessione.sospensione\nacceso sessione.risveglio\nspento sessione.sblocco\n";
const EVERY_SOUND: &str = "nova-suoni 1\nprofilo completo\nvolume 100\nmuto no\nbase standard\n";

/// Come [`create_applications`], con la scrivania di prova e due applicazioni che sono lo stesso programma.
pub(crate) fn create_desktop(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    script: Script,
    architecture: Architecture,
) -> Result<(), Error> {
    let others = match script {
        Script::Real => add_prepared(directory, programs, architecture)?,
        _ => 0,
    };
    let programs = prepare_desktop(directory, programs, script, architecture)?;
    let extra = match script {
        Script::Browser
        | Script::BrowserSites
        | Script::BrowserPasswords
        | Script::BrowserReal
        | Script::BrowserVideo => ENGINE,
        Script::Craft(index) => crafts::space(index),
        Script::CodeWork => crafts::space(crafts::VSCODIUM),
        Script::ClaudeCode => claude_code::SPACE,
        Script::Tools => TOOLS_SPACE,
        Script::Real => natural_voice::SPACE + others,
        Script::NaturalVoice | Script::SlowVoice => natural_voice::SPACE,
        _ => 0,
    };
    create_larger(directory, &programs, extra)
}

/// Aggiunge NOVA Browser, se questo computer ha preparato il motore. Restituisce se lo ha fatto.
pub(crate) fn add_browser(directory: &Path, programs: &[(&str, PathBuf)]) -> Result<bool, Error> {
    if engine::folder().is_err() {
        println!("Senza NOVA Browser: per averlo, prima cargo nova engine --test.");
        return Ok(false);
    }
    install_browser(directory, programs, Script::Real)?;
    Ok(true)
}

/// Applicazioni che si preparano a parte, se sono pronte. Restituisce i byte che servono in più.
fn add_prepared(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<u64, Error> {
    let mut others = STORE_SPACE;
    if add_browser(directory, programs)? {
        others += ENGINE;
    }
    // Anche se ora l'archivio è vuoto: i pacchetti si possono preparare dopo.
    add_translator(directory, &linux::translator(architecture)?)?;
    Ok(others)
}

/// Aggiorna i programmi del disco di [`create_desktop`]. Utenti, file e applicazioni scaricate restano.
pub(crate) fn update_desktop(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let new = directory.join("nuovo");
    if new.exists() {
        fs::remove_dir_all(&new)?;
    }
    fs::create_dir_all(&new)?;
    add_prepared(&new, programs, architecture)?;
    let programs = prepare_desktop(&new, programs, Script::Real, architecture)?;
    let content = add_programs(&new, &programs)?;
    refresh::refresh(directory, &content)?;
    fs::remove_dir_all(new)?;
    Ok(())
}

/// Come [`create_desktop`], per un disco con due versioni del sistema.
pub(crate) fn separate_desktop(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    script: Script,
    architecture: Architecture,
) -> Result<[PathBuf; 2], Error> {
    let programs = prepare_desktop(directory, programs, script, architecture)?;
    let [system, data] = separate(directory, &programs)?;
    let folder = "programmi/sistema";
    fs::rename(data.join(folder), system.join(folder))?;
    Ok([system, data])
}

/// Prepara servizi, applicazioni e scelte degli utenti, e restituisce gli altri programmi.
fn prepare_desktop<'a>(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    script: Script,
    architecture: Architecture,
) -> Result<Vec<(&'a str, PathBuf)>, Error> {
    if script == Script::Real {
        let others = prepare_real(directory, programs, architecture)?;
        add_local_store(&content_path(directory))?;
        return Ok(others);
    }
    let content = content_path(directory);
    for name in ["appunti", "ricette"] {
        let folder = content.join("programmi/applicazioni").join(name);
        fs::create_dir_all(&folder)?;
        let title = if script == Script::Writings && name == "appunti" {
            writings::NOTES.into()
        } else {
            format!("{}{}", name[..1].to_uppercase(), &name[1..])
        };
        let mut manifest =
            format!("identificativo = {name}\nnome = {title}\nversione = 1.0.0\neditore = Prova\n");
        let has_permissions = matches!(
            script,
            Script::Settings
                | Script::Network
                | Script::Names
                | Script::Packages
                | Script::Permissions
                | Script::Shell
                | Script::Writings
                | Script::SharedClipboard
                | Script::ClipboardHistory
        );
        if name == "ricette" {
            // Altrove si avvierebbe solo dopo le domande.
            if has_permissions {
                manifest += RECIPE_PERMISSIONS;
            }
        } else if matches!(script, Script::Notifications | Script::Heard) {
            manifest += "permesso = notifiche: Ricorda ciò che scrivi.\n";
        }
        write_manifest(&folder, &manifest, architecture)?;
        fs::copy(
            find(programs, "prova-scrivania")?,
            folder.join(nova_app_manifest::PROGRAM),
        )?;
        package::seal(&folder, &SecretKey::new(&[1; 32]))?;
    }
    install_system(&content, programs, "impostazioni", SETTINGS)?;
    fs::create_dir_all(content.join("preferenze"))?;
    let craft_favorite;
    let (themes, favorites) = match script {
        Script::Desktop => (
            &[(1001, COSMIC), (1002, DEEP_BLUE)][..],
            "preferita = appunti\npreferita = ricette\n",
        ),
        Script::Previews => (
            &[(1001, COSMIC)][..],
            "preferita = appunti\npreferita = ricette\n",
        ),
        Script::FullScreen => (
            &[(1001, SIDE)][..],
            "preferita = appunti\npreferita = ricette\n",
        ),
        Script::Dock => {
            install_files(&content, programs)?;
            (
                &[(1001, SIDE)][..],
                "preferita = rustyfiles\npreferita = appunti\n",
            )
        }
        Script::Launcher => (&[(1001, DEEP_BLUE)][..], ""),
        Script::Finder => (
            &[(1001, COSMIC), (1002, DEEP_BLUE)][..],
            "preferita = appunti\n",
        ),
        Script::Documents => {
            install_files(&content, programs)?;
            install_system(&content, programs, "rustyphotos", PHOTOS)?;
            add_pictures(&content)?;
            let root = content.join("utenti/1002/documenti");
            create_documents(&root, &[])?;
            create_pictures(&root)?;
            let favorites = "preferita = rustyfiles\npreferita = rustyphotos\n";
            (&[(1001, COSMIC), (1002, DEEP_BLUE)][..], favorites)
        }
        Script::Settings => (&[(1001, GLASS)][..], ""),
        Script::Network
        | Script::Wifi
        | Script::NetworkTime
        | Script::Names
        | Script::Shortcuts
        | Script::Zoom => (&[(1001, DEEP_BLUE)][..], ""),
        Script::Files => {
            install_files(&content, programs)?;
            (&[(1001, DEEP_BLUE)][..], "preferita = rustyfiles\n")
        }
        Script::Repairs => {
            install_files(&content, programs)?;
            install_repairs(&content, programs)?;
            add_reader(&content, architecture)?;
            let favorites = "preferita = rustyfiles\npreferita = rustydisks\n";
            (&[(1001, READER)][..], favorites)
        }
        Script::Security | Script::Protected => {
            install_system(&content, programs, "rustysecurity", SECURITY)?;
            add_reader(&content, architecture)?;
            let folder = content.join("registro");
            fs::create_dir_all(&folder)?;
            fs::write(folder.join("operazioni.txt"), PAST_OPERATIONS)?;
            let favorites = "preferita = rustysecurity\npreferita = appunti\n";
            (&[(1001, READER)][..], favorites)
        }
        Script::Photos => {
            install_files(&content, programs)?;
            install_system(&content, programs, "rustyphotos", PHOTOS)?;
            add_pictures(&content)?;
            let favorites = "preferita = rustyfiles\npreferita = rustyphotos\n";
            (&[(1001, DEEP_BLUE)][..], favorites)
        }
        Script::Store => {
            install_system(&content, programs, "rustystore", STORE)?;
            publish_packages(directory, programs, architecture)?;
            (&[(1001, DEEP_BLUE)][..], "preferita = rustystore\n")
        }
        Script::Vault => {
            install_system(&content, programs, "rustyvault", VAULT)?;
            install_documents(&content, &[])?;
            install_chooser(&content, programs)?;
            (&[(1001, DEEP_BLUE)][..], "preferita = rustyvault\n")
        }
        Script::VaultCopy => {
            install_system(&content, programs, "rustyvault", VAULT)?;
            install_documents(&content, &[])?;
            install_chooser(&content, programs)?;
            add_vault_copies(directory, &content)?;
            (&[][..], "preferita = rustyvault\n")
        }
        Script::Monitor => {
            install_system(&content, programs, "rustymonitor", MONITOR)?;
            let favorites = "preferita = rustymonitor\npreferita = appunti\n";
            (&[(1001, DEEP_BLUE)][..], favorites)
        }
        Script::Advice => {
            install_system(&content, programs, "rustymonitor", MONITOR)?;
            install_terminal(&content, programs)?;
            install_documents(&content, &[])?;
            let favorites = "preferita = rustyterminal\npreferita = rustymonitor\n";
            (&[(1001, DEEP_BLUE)][..], favorites)
        }
        Script::Shot | Script::FullMemory => {
            install_system(&content, programs, "rustyshot", SHOT)?;
            install_documents(&content, &[])?;
            install_chooser(&content, programs)?;
            let favorites = "preferita = rustyshot\npreferita = appunti\n";
            (&[(1001, DEEP_BLUE)][..], favorites)
        }
        Script::Browser
        | Script::BrowserSites
        | Script::BrowserPasswords
        | Script::BrowserReal
        | Script::BrowserVideo
        | Script::BrowserFaults
        | Script::BrowserHistory
        | Script::BrowserHidden
        | Script::BrowserMemory => {
            let is_real = !matches!(
                script,
                Script::BrowserFaults
                    | Script::BrowserHistory
                    | Script::BrowserHidden
                    | Script::BrowserMemory
            );
            install_browser(directory, programs, script)?;
            if script == Script::BrowserSites {
                install_documents(&content, &[])?;
                install_chooser(&content, programs)?;
            }
            if script == Script::BrowserPasswords {
                install_system(&content, programs, "rustyvault", VAULT)?;
                install_password_chooser(&content, programs)?;
                (
                    &[][..],
                    "preferita = nova-browser\npreferita = rustyvault\n",
                )
            } else if script == Script::BrowserSites {
                let looks = &[(1000, NEW_YORK), (1001, LARGER)][..];
                (looks, "preferita = nova-browser\n")
            } else if is_real {
                (&[(1001, LARGER)][..], "preferita = nova-browser\n")
            } else {
                let favorites = "preferita = nova-browser\npreferita = appunti\n";
                (&[(1001, DEEP_BLUE)][..], favorites)
            }
        }
        Script::LinuxWindows | Script::Exchange => {
            let folder = content.join("programmi/applicazioni/finestre");
            linux::copy_window(&folder)?;
            let mut manifest = String::from(
                "identificativo = finestre\nnome = Finestre\nversione = 1.0.0\n\
                 editore = Prova\nambiente = linux\nfinestre = sì\n",
            );
            let mut favorites = "preferita = finestre\n";
            if script == Script::Exchange {
                install_files(&content, programs)?;
                manifest += "permesso = documenti: Apre i documenti che le lasci.\n";
                let choices = content.join("permessi");
                fs::create_dir_all(&choices)?;
                let choice = "nova-permessi 1\n1000 standard finestre documenti consenti\n";
                fs::write(choices.join("scelte.txt"), choice)?;
                favorites = "preferita = rustyfiles\npreferita = finestre\n";
            }
            write_manifest(&folder, &manifest, architecture)?;
            package::seal(&folder, &SecretKey::new(&[1; 32]))?;
            add_translator(directory, &linux::translator(architecture)?)?;
            (&[(1001, DEEP_BLUE)][..], favorites)
        }
        Script::Craft(_) | Script::CodeWork => {
            let index = match script {
                Script::Craft(index) => index,
                _ => crafts::VSCODIUM,
            };
            // Il disco contiene collegamenti agli stessi file: la cartella occupa quasi mezzo gibibyte.
            let craft = &crafts::CRAFTS[index];
            let source = craft.folder()?;
            let folder = content.join("programmi/applicazioni").join(craft.name);
            image::execute(Command::new("cp").arg("-al").arg(source).arg(folder))?;
            install_chooser(&content, programs)?;
            if index == crafts::PDFCRAFT {
                install_documents(&content, &[LETTER])?;
            }
            if index >= crafts::RSCODE {
                install_documents(&content, &[])?;
            }
            if script == Script::CodeWork {
                prepare_code_work(&content.join("utenti/1000/documenti"), directory)?;
            }
            let choices = content.join("permessi");
            fs::create_dir_all(&choices)?;
            let lines =
                CRAFT_CHOICES.map(|choice| format!("1000 standard {} {choice}\n", craft.name));
            fs::write(
                choices.join("scelte.txt"),
                format!("nova-permessi 1\n{}", lines.concat()),
            )?;
            add_translator(directory, &linux::translator(architecture)?)?;
            if index == crafts::VSCODIUM {
                // Con il processore imitato la barra che si muove finché la pagina iniziale non è pronta occupa tutto il
                // tempo, e la pagina non lo è mai.
                let home = format!(
                    "utenti/1000/applicazioni/standard/{}/codium/User",
                    craft.name
                );
                let home = content.join(home);
                fs::create_dir_all(&home)?;
                fs::write(home.join("settings.json"), VSCODIUM_SETTINGS)?;
            }
            craft_favorite = format!("preferita = {}\n", craft.name);
            (&[(1001, DEEP_BLUE)][..], craft_favorite.as_str())
        }
        Script::ClaudeCode => {
            claude_code::install(&content)?;
            // Come dopo il primo uso: senza rete la prima configurazione non può proseguire.
            let home = content.join("utenti/1000/applicazioni/standard/claude-code");
            fs::create_dir_all(&home)?;
            fs::write(home.join(".claude.json"), CLAUDE_CODE_SETTINGS)?;
            let choices = content.join("permessi");
            fs::create_dir_all(&choices)?;
            fs::write(choices.join("scelte.txt"), CLAUDE_CODE_CHOICES)?;
            add_translator(directory, &linux::translator(architecture)?)?;
            add_terminal(&content, programs)?;
            (&[(1001, DEEP_BLUE)][..], "preferita = claude-code\n")
        }
        Script::Shell | Script::SharedClipboard | Script::ClipboardHistory => {
            install_terminal(&content, programs)?;
            install_documents(&content, &[])?;
            (&[(1001, DEEP_BLUE)][..], "preferita = rustyterminal\n")
        }
        Script::Writings => {
            install_terminal(&content, programs)?;
            install_documents(&content, &writings::DOCUMENTS)?;
            writings::install_fonts(&content)?;
            (&[(1001, DEEP_BLUE)][..], "preferita = rustyterminal\n")
        }
        Script::Tools => {
            install_tools(directory, programs, true)?;
            (&[(1001, DEEP_BLUE)][..], "preferita = strumenti\n")
        }
        Script::Terminal => {
            install_tools(directory, programs, false)?;
            (&[(1001, DEEP_BLUE)][..], "preferita = strumenti\n")
        }
        Script::Zone => (&[(1001, "aspetto = automatico\n")][..], ""),
        Script::Permissions => (&[(1001, DEEP_BLUE)][..], "preferita = ricette\n"),
        Script::Gestures => (
            &[(1000, STILL), (1001, DEEP_BLUE)][..],
            "preferita = appunti\npreferita = ricette\n",
        ),
        Script::Notifications
        | Script::Controls
        | Script::Layout
        | Script::Login
        | Script::Reader
        | Script::Voice
        | Script::NaturalVoice
        | Script::SlowVoice
        | Script::Idle
        | Script::Suspension(_)
        | Script::Setup
        | Script::SpokenSetup
        | Script::OldSetup
        | Script::EncryptedSetup
        | Script::Repair
        | Script::EncryptedRepair
        | Script::Real => (
            &[(1001, DEEP_BLUE)][..],
            "preferita = appunti\npreferita = ricette\n",
        ),
        Script::VirtualDesktops => (
            &[(1001, DEEP_BLUE), (1002, RIGHT_BUTTONS)][..],
            "preferita = appunti\npreferita = ricette\n",
        ),
        Script::Heard => {
            install_files(&content, programs)?;
            let folder = content.join("preferenze-suoni");
            fs::create_dir_all(&folder)?;
            fs::write(folder.join("1000.txt"), EVERY_SOUND)?;
            let favorites = "preferita = rustyfiles\npreferita = appunti\n";
            (&[(1001, DEEP_BLUE)][..], favorites)
        }
        Script::Quiet => {
            let folder = content.join("preferenze-suoni");
            fs::create_dir_all(&folder)?;
            fs::write(folder.join("1000.txt"), NO_POWER_SOUNDS)?;
            // Al primo avvio valgono le scelte dell'ultimo utente.
            fs::write(folder.join("ultimo.txt"), "1000\n")?;
            (&[(1001, DEEP_BLUE)][..], "")
        }
        Script::Copies => {
            install_documents(&content, &[])?;
            (&[(1001, DEEP_BLUE)][..], "")
        }
        Script::Vpn => {
            install_documents(&content, &[VPN])?;
            install_chooser(&content, programs)?;
            (&[(1001, DEEP_BLUE)][..], "")
        }
        Script::Assistant | Script::Tidy => {
            install_system(&content, programs, "nova-assistant", ASSISTANT)?;
            install_files(&content, programs)?;
            if script == Script::Assistant {
                intelligence::add(&content, find(programs, "intelligenza")?, architecture)?;
                intelligence::install_trial(&content)?;
            }
            let favorites = "preferita = nova-assistant\npreferita = rustyfiles\n";
            (&[(1001, DEEP_BLUE)][..], favorites)
        }
        Script::Intelligence => {
            install_documents(&content, &[])?;
            intelligence::add(&content, find(programs, "intelligenza")?, architecture)?;
            intelligence::install_trial(&content)?;
            (&[(1001, DEEP_BLUE)][..], "")
        }
        Script::Updates | Script::Search | Script::Cards => {
            install_documents(&content, &[])?;
            (&[(1001, DEEP_BLUE)][..], "")
        }
        Script::Packages => {
            install_documents(&content, &[])?;
            install_chooser(&content, programs)?;
            add_packages(directory, &content, programs, architecture)?;
            (&[(1001, DEEP_BLUE)][..], "")
        }
        Script::Sounds => (&[(1001, COSMIC), (1002, DEEP_BLUE)][..], ""),
        Script::FileChoice => {
            install_documents(&content, &CHOICES)?;
            install_chooser(&content, programs)?;
            (&[(1001, DEEP_BLUE)][..], "")
        }
    };
    let write = |name: String, text: &str| {
        let path = content.join("preferenze").join(name);
        fs::write(path, format!("versione = 1\n{text}"))
    };
    for (user, text) in themes {
        write(format!("{user}.txt"), text)?;
    }
    for user in 1000..=1002 {
        write(format!("{user}-applicazioni.txt"), favorites)?;
    }
    if script == Script::Zone {
        let folder = content.join("orologio");
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("correzione.txt"), DATE_CORRECTION)?;
    }
    if script == Script::Names {
        let folder = content.join("permessi");
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("firewall.txt"), names_file("altro.prova"))?;
    }
    if script == Script::BrowserHidden {
        let folder = content.join("permessi");
        fs::create_dir_all(&folder)?;
        fs::write(
            folder.join("firewall.txt"),
            names_file(nova_net_simulator::tls::VALID),
        )?;
    }
    if matches!(
        script,
        Script::NetworkTime | Script::Names | Script::BrowserHidden
    ) {
        let folder = content.join("autorita");
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("prova.der"), nova_net_simulator::tls::AUTHORITY)?;
    }
    if script == Script::NetworkTime {
        let folder = content.join("orologio");
        fs::create_dir_all(&folder)?;
        // Scelto prima della prova: non risponde.
        fs::write(folder.join("rete.txt"), "server = annunci.prova\n")?;
    }
    if !matches!(
        script,
        Script::Login
            | Script::EncryptedSetup
            | Script::Reader
            | Script::Voice
            | Script::NaturalVoice
            | Script::SlowVoice
            | Script::Idle
            | Script::Suspension(_)
    ) {
        if script == Script::Copies {
            fs::copy(find(programs, "copie")?, content.join("programmi/copie"))?;
        }
        let mut chosen = with_desktop(directory, programs, "prova-scrivania", architecture)?;
        if matches!(script, Script::Updates | Script::Search) {
            for name in ["scelta-file", "ricerca-aggiornamenti"] {
                chosen.push((name, find(programs, name)?.clone()));
            }
        }
        return Ok(chosen);
    }
    add_services(directory, architecture)?;
    if script == Script::Idle {
        write(
            "1000.txt".into(),
            "blocco-automatico = 1\nspegni-schermo = 1\n",
        )?;
    }
    if matches!(script, Script::Suspension(_)) {
        write("1000.txt".into(), DEEP_BLUE)?;
        let folder = content.join("preferenze-suoni");
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("1000.txt"), SLEEP_SOUNDS)?;
    }
    if script == Script::Reader {
        write("1000.txt".into(), READER)?;
        add_reader(&content, architecture)?;
    }
    let limits = match script {
        Script::NaturalVoice => Some(EVERY_SPEED),
        Script::SlowVoice => Some(NO_PATIENCE),
        _ => None,
    };
    if script == Script::Voice || limits.is_some() {
        // In emulazione la voce naturale prepara una frase in più tempo di quello dopo cui lo schermo si blocca.
        let preferences = format!("{READER}blocco-automatico = mai\nspegni-schermo = mai\n");
        write("1000.txt".into(), &preferences)?;
        let folder = content.join("preferenze-suoni");
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("1000.txt"), MUTED_SOUNDS)?;
        // Al primo avvio valgono le scelte dell'ultimo utente.
        fs::write(folder.join("ultimo.txt"), "1000\n")?;
        add_voice(&content, architecture)?;
    }
    if limits.is_some() {
        natural_voice::add(&content, limits)?;
    }
    let content = [
        ("accesso", "prova-accesso"),
        ("scrivania", "prova-scrivania"),
        ("sessione", "sessione"),
    ]
    .map(|(name, program)| Ok((name, find(programs, program)?.clone())));
    content.into_iter().collect()
}

/// Aggiunge un lettore dello schermo che scrive nel registro ciò che direbbe.
fn add_reader(content: &Path, architecture: Architecture) -> Result<(), Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = content.join("servizi/lettore");
    fs::create_dir_all(&service)?;
    fs::copy(
        root.join("services/nova-screen-reader/servizio.txt"),
        service.join("servizio.txt"),
    )?;
    copy_program(
        &architecture
            .system_programs(&root)
            .join("nova-written-reader"),
        &service.join("programma"),
    )
}

/// Usa la voce naturale anche in emulazione: comincia quando la frase è pronta per intero.
const EVERY_SPEED: &str = "velocita = 0\nattesa = 1500000\nanticipo = 1500000\n";
/// Chiede ogni frase alla voce naturale, che non arriva mai in tempo.
const NO_PATIENCE: &str = "velocita = 0\nattesa = 0\n";

/// Aggiunge il lettore dello schermo con la voce del sistema.
fn add_voice(content: &Path, architecture: Architecture) -> Result<(), Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = content.join("servizi/lettore");
    fs::create_dir_all(&service)?;
    fs::copy(
        root.join(std_library::VOICE_DIRECTORY).join("servizio.txt"),
        service.join("servizio.txt"),
    )?;
    fs::copy(std_library::voice(architecture), service.join("programma"))?;
    let data = content.join("voce");
    let data = data.to_str().ok_or("percorso temporaneo non valido")?;
    voice_example("dati", &[data])
}

/// Esegue un esempio di `voice/nova-voice`. Un programma a parte, come sul sistema: `cargo nova` non contiene codice con
/// la sua licenza.
pub(crate) fn voice_example(name: &str, arguments: &[&str]) -> Result<(), Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    image::execute(
        cargo::command()
            .args(["run", "--release", "--locked", "--quiet", "--example", name])
            .arg("--manifest-path")
            .arg(root.join(std_library::VOICE_DIRECTORY).join("Cargo.toml"))
            .arg("--target-dir")
            .arg(root.join("target/nova/voce"))
            .arg("--")
            .args(arguments),
    )
}

/// Aggiunge a RustyStore l'archivio di questo computer. Riguarda solo la macchina virtuale di `cargo nova desktop`: altrove
/// quell'indirizzo sarebbe di qualcun altro.
fn add_local_store(content: &Path) -> Result<(), Error> {
    let store = content.join("programmi/sistema/rustystore");
    fs::write(
        store.join(nova_app_manifest::FILE),
        format!("{STORE}{}", local_store::PERMISSION),
    )?;
    // Il primo utente trova l'archivio già aggiunto.
    let home = content.join("utenti/1000/applicazioni/standard/rustystore");
    fs::create_dir_all(&home)?;
    fs::write(home.join("archivi.txt"), local_store::settings())?;
    Ok(())
}

/// Il sistema come lo riceverà chi lo usa: nessun utente e nessun programma di prova.
/// Prepara servizi e applicazioni, e restituisce gli altri programmi.
fn prepare_real<'a>(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<Vec<(&'a str, PathBuf)>, Error> {
    let content = content_path(directory);
    let applications = [
        ("impostazioni", SETTINGS),
        ("nova-assistant", ASSISTANT),
        ("rustydisks", DISKS),
        ("rustyfiles", FILES),
        ("rustymonitor", MONITOR),
        ("rustyphotos", PHOTOS),
        ("rustysecurity", SECURITY),
        ("rustyshot", SHOT),
        ("rustystore", STORE),
        ("rustyvault", VAULT),
    ];
    for (name, manifest) in applications {
        install_system(&content, programs, name, manifest)?;
    }
    add_terminal(&content, programs)?;
    install_terminal(&content, programs)?;
    add_services(directory, architecture)?;
    add_voice(&content, architecture)?;
    natural_voice::add(&content, None)?;
    intelligence::add(&content, find(programs, "intelligenza")?, architecture)?;
    let content = [
        ("accesso", "accesso-di-sistema"),
        ("scrivania", "scrivania-di-sistema"),
        ("sessione", "sessione"),
        ("copie", "copie"),
        ("ricerca-aggiornamenti", "ricerca-aggiornamenti"),
        ("scelta-file", "scelta-file"),
        ("scelta-password", "scelta-password"),
        ("riparazione-dischi", "riparazione-dischi"),
    ]
    .map(|(name, program)| Ok((name, find(programs, program)?.clone())));
    content.into_iter().collect()
}

/// Installa un'applicazione del sistema, che ha lo stesso nome del suo programma.
fn install_system(
    content: &Path,
    programs: &[(&str, PathBuf)],
    name: &str,
    manifest: &str,
) -> Result<(), Error> {
    let folder = content.join("programmi/sistema").join(name);
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(nova_app_manifest::FILE), manifest)?;
    fs::copy(
        find(programs, name)?,
        folder.join(nova_app_manifest::PROGRAM),
    )?;
    Ok(())
}

/// Byte in più nel disco per le applicazioni da scaricare. Il file ne occupa solo quando si usano.
const STORE_SPACE: u64 = 8 << 30;
/// Byte in più nel disco per git, Python e le loro librerie.
const TOOLS_SPACE: u64 = 128 << 20;
/// Comandi della shell.
const SHELL_COMMANDS: [&str; 15] = [
    "brush", "cat", "cp", "date", "head", "ls", "mkdir", "mv", "rm", "rmdir", "sleep", "sort",
    "tail", "touch", "wc",
];

/// La shell di NOVA OS e la finestra in cui si usa.
fn install_terminal(content: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    let folder = content.join("programmi/sistema/rustyterminal");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(nova_app_manifest::FILE), TERMINAL)?;
    fs::copy(
        find(programs, "brush")?,
        folder.join(nova_app_manifest::PROGRAM),
    )?;
    // I comandi che la shell può avviare: lei stessa, per eseguire uno script.
    let commands = folder.join("comandi");
    fs::create_dir_all(&commands)?;
    for name in SHELL_COMMANDS {
        fs::copy(find(programs, name)?, commands.join(name))?;
    }
    add_terminal(content, programs)
}

/// La finestra di tutti i programmi che si usano da un terminale.
fn add_terminal(content: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    let folder = content.join("programmi/compatibilita");
    fs::create_dir_all(&folder)?;
    fs::copy(find(programs, "terminale")?, folder.join("terminale"))?;
    Ok(())
}

/// Installa un'applicazione per Linux che si usa da un terminale, e ciò che serve per eseguirla. Con `is_large` contiene
/// anche git e Python, dichiara più memoria e può chiedere la rete.
fn install_tools(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    is_large: bool,
) -> Result<(), Error> {
    let content = content_path(directory);
    let folder = content.join("programmi/applicazioni/strumenti");
    let root = folder.join(nova_app_manifest::ROOT);
    let more = if is_large {
        linux::copy_shell_with_tools(&root)?;
        "memoria = 512\npermesso = rete: Scaricare ciò che chiedi.\n"
    } else {
        linux::copy_shell(&root)?;
        ""
    };
    fs::write(folder.join(nova_app_manifest::PROGRAM), linux::SHELL)?;
    let manifest = format!(
        "identificativo = strumenti\nnome = Strumenti\nversione = 1.0.0\neditore = Prova\n\
         ambiente = linux\nterminale = sì\n{more}"
    );
    fs::write(folder.join(nova_app_manifest::FILE), manifest)?;
    package::seal(&folder, &SecretKey::new(&[1; 32]))?;
    add_translator(directory, &linux::translator(Architecture::X86_64)?)?;
    add_terminal(&content, programs)
}

/// RustyDisks, e il servizio che ripara per suo conto.
fn install_repairs(content: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    install_system(content, programs, "rustydisks", DISKS)?;
    let service = "riparazione-dischi";
    let path = content.join("programmi").join(service);
    fs::copy(find(programs, service)?, path)?;
    Ok(())
}

fn install_files(content: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    install_system(content, programs, "rustyfiles", FILES)?;
    install_documents(content, &[])
}

/// Aggiunge la finestra di sistema per scegliere i file.
fn install_chooser(content: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    let program = find(programs, "scelta-file")?;
    fs::copy(program, content.join("programmi/scelta-file"))?;
    Ok(())
}

/// Aggiunge la finestra di sistema per consegnare una password.
fn install_password_chooser(content: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    let program = find(programs, "scelta-password")?;
    fs::copy(program, content.join("programmi/scelta-password"))?;
    Ok(())
}

/// Ultima versione dell'applicazione installata nello scenario `impostazioni-applicazioni`.
const DIARY: &str = "identificativo = diario\nnome = Diario\nversione = 1.1.0\neditore = Prova\n\
                     descrizione = Una pagina per ogni giorno.\n\
                     permesso = notifiche: Ricorda di scrivere.\n";

/// Mette tra i documenti di mario le applicazioni da installare, e due da rifiutare: una con la firma alterata e una
/// con il contenuto cambiato. Le legge anche `graphics/nova-desktop-test`, `examples/scrivania/files.rs`.
fn add_packages(
    directory: &Path,
    content: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let chosen = directory.join("scelte");
    fs::create_dir_all(&chosen)?;
    let old = DIARY.replace("1.1.0", "1.0.0");
    let (old, _) = old.split_once("permesso").ok_or("manifesto errato")?;
    let small = old
        .replace("diario", "cambiata")
        .replace("Diario", "Cambiata");
    let test = find(programs, "prova-scrivania")?;
    let mut files = Vec::new();
    for (file, manifest, program) in [
        ("cambiata.nova", &*small, None),
        ("diario.nova", old, Some(test)),
        ("diario-nuovo.nova", DIARY, Some(test)),
    ] {
        let folder = directory.join("pacchetti").join(file);
        fs::create_dir_all(&folder)?;
        write_manifest(&folder, manifest, architecture)?;
        let target = folder.join(nova_app_manifest::PROGRAM);
        match program {
            Some(program) => drop(fs::copy(program, target)?),
            None => fs::write(target, "nessuno")?,
        }
        let output = chosen.join(file);
        package::write(&folder, &SecretKey::new(&[1; 32]), &output)?;
        files.push((file, fs::read(output)?));
    }
    // L'ultimo byte del programma.
    if let Some(last) = files[0].1.last_mut() {
        *last ^= 1;
    }
    // Il primo della firma, che nel pacchetto più piccolo precede i 7 del programma.
    let mut forged = files[0].1.clone();
    let signature = forged.len() - 7 - nova_package::SIGNATURE;
    forged[signature] ^= 1;
    files.push(("alterata.nova", forged));
    for file in ["alterata.nova", "cambiata.nova"] {
        let data = files.iter().find(|(name, _)| *name == file);
        fs::write(chosen.join(file), &data.ok_or("file assente")?.1)?;
    }
    let files: Vec<_> = files.iter().map(|(name, data)| (*name, &**data)).collect();
    add_versions(content, &files)
}

/// Password principale e contenuto dell'archivio di RustyVault negli scenari. Li scrive l'utente in
/// `graphics/nova-desktop-test`, `examples/scrivania/main.rs`.
const VAULT_PASSWORD: &str = "cavallo batteria graffetta";
const VAULT_ENTRY: [&str; 3] = ["posta", "mario", "zattera verde fiume"];
const VAULT_FILE: &str = "applicazioni/standard/rustyvault/password.vault";
/// Una copia buona e una con un byte cambiato. I nomi sono anche in `examples/scrivania/files.rs`.
const VAULT_COPY: &str = "Password di RustyVault.vault";
const DAMAGED_VAULT_COPY: &str = "Copia rovinata.vault";

/// Mette tra i documenti di mario un archivio fatto su un altro computer, cioè qui, e lo stesso alterato.
fn add_vault_copies(directory: &Path, content: &Path) -> Result<(), Error> {
    use nova_password_archive::{Archive, Entry, RecoveryKey, Text};
    let mut source = File::open("/dev/urandom")?;
    let mut random = |target: &mut [u8]| source.read_exact(target);
    let recovery = RecoveryKey::generate(&mut random)?;
    let mut archive = Archive::create(VAULT_PASSWORD, &recovery, &mut random)?;
    let [title, user, password] = VAULT_ENTRY.map(|text| Text::new(text.into()));
    archive.entries.push(Entry {
        title,
        user,
        password,
        ..Entry::default()
    });
    let good = archive.write(&mut random)?;
    let mut damaged = good.clone();
    if let Some(last) = damaged.last_mut() {
        *last ^= 1;
    }
    let chosen = directory.join("scelte");
    fs::create_dir_all(&chosen)?;
    let files = [
        (VAULT_COPY, good.as_slice()),
        (DAMAGED_VAULT_COPY, damaged.as_slice()),
    ];
    for (name, data) in files {
        fs::write(chosen.join(name), data)?;
    }
    add_versions(content, &files)
}

/// Applicazioni dello scenario `rustystore`, con il loro manifesto. La prima è già installata nella versione precedente.
const PUBLISHED: [(&str, &str); 3] = [
    (
        "appunti",
        "identificativo = appunti\nnome = Appunti\nversione = 1.1.0\neditore = Prova\n",
    ),
    (
        "disegno",
        "identificativo = disegno\nnome = Disegno\nversione = 1.0.0\neditore = Prova\n\
         descrizione = Forme e colori\nrichiede = motore 1.0.0\n\
         permesso = notifiche: Avvisa quando finisce.\n",
    ),
    (
        "motore",
        "identificativo = motore\nnome = Motore\nversione = 1.0.0\neditore = Prova\n",
    ),
];

/// Prepara l'archivio, e la chiave che l'utente deve scrivere. Li legge anche `graphics/nova-desktop-test`,
/// `examples/scrivania/store.rs`.
fn publish_packages(
    directory: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<(), Error> {
    let archive = repository_path(directory);
    fs::create_dir_all(&archive)?;
    let program = find(programs, "prova-scrivania")?;
    for (name, manifest) in PUBLISHED {
        let folder = directory.join("pacchetti").join(name);
        fs::create_dir_all(&folder)?;
        write_manifest(&folder, manifest, architecture)?;
        fs::copy(program, folder.join(nova_app_manifest::PROGRAM))?;
        let output = archive.join(format!("{name}.nova"));
        package::write(&folder, &SecretKey::new(&[1; 32]), &output)?;
    }
    let manager = SecretKey::new(&[3; 32]);
    repository::write(&archive, "Prova", 1, &manager)?;
    fs::write(directory.join("chiave.txt"), manager.public().to_string())?;
    Ok(())
}

/// Documenti di mario e di anna, con altri in cartelle proprie.
fn install_documents(content: &Path, more: &[(&str, &[u8])]) -> Result<(), Error> {
    for user in ["1000", "1001"] {
        create_documents(&content.join("utenti").join(user).join("documenti"), more)?;
    }
    Ok(())
}

fn create_documents(root: &Path, more: &[(&str, &[u8])]) -> Result<(), Error> {
    let texts = DOCUMENTS.map(|(path, text)| (path, text.as_bytes()));
    let more = more.iter().copied();
    for (path, data) in texts.into_iter().chain([PHOTO]).chain(more.clone()) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().ok_or("cartella assente")?)?;
        fs::write(path, data)?;
    }
    // Le cartelle dopo i file, che ne cambiano la data.
    let folders = ["Ricette", "Viaggi/Lisbona", "Viaggi"];
    let files = DOCUMENTS.map(|(path, _)| path);
    let more = more.flat_map(|(path, _)| [path].into_iter().chain(path.split('/').next()));
    for path in files
        .into_iter()
        .chain([PHOTO.0])
        .chain(more)
        .chain(folders)
    {
        let file = File::open(root.join(path))?;
        file.set_modified(UNIX_EPOCH + DOCUMENTS_TIME)?;
    }
    Ok(())
}

/// Aggiunge le immagini ai documenti dei due utenti.
fn add_pictures(content: &Path) -> Result<(), Error> {
    for user in ["1000", "1001"] {
        create_pictures(&content.join("utenti").join(user).join("documenti"))?;
    }
    Ok(())
}

fn create_pictures(root: &Path) -> Result<(), Error> {
    let folder = root.join("Immagini");
    fs::create_dir_all(&folder)?;
    for (index, (path, data)) in (0..).zip(PICTURES) {
        let path = root.join(path);
        fs::write(&path, data)?;
        let time = DOCUMENTS_TIME - Duration::from_secs(60 * index);
        File::open(path)?.set_modified(UNIX_EPOCH + time)?;
    }
    File::open(folder)?.set_modified(UNIX_EPOCH + DOCUMENTS_TIME)?;
    Ok(())
}

/// Restano le scelte permanenti: il microfono, che mario ha concesso fino all'uscita, si chiederà di nuovo.
pub(crate) fn check_first_start(directory: &Path) -> Result<(), Error> {
    expect_file(
        &extract(directory)?,
        "/permessi/scelte.txt",
        b"nova-permessi 1\n\
          1000 standard ricette rete consenti\n\
          1001 standard ricette rete nega\n\
          1001 standard ricette microfono nega\n",
    )
}

/// Le scelte del primo utente sono sul disco. Le notifiche no.
pub(crate) fn check_notifications(directory: &Path) -> Result<(), Error> {
    expect_file(
        &extract(directory)?,
        "/preferenze/1000-notifiche.txt",
        b"versione = 1\nnon-disturbare = attivo\nsilenziata = appunti\n",
    )
}

/// Sul disco ci sono solo le modifiche del dock confermate.
pub(crate) fn check_layout(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let read = |path: String| -> Result<String, Error> {
        Ok(String::from_utf8(read_file(&volume, &path)?)?)
    };
    let hidden = "\nnascosto = sistema\nnascosto = data\nnascosto = preferite\n\
        ordine = ocun pr stve\nbarra = basso\n";
    for (user, dock, size, first, last) in [
        (1000, "tema", "80%", "ricette", hidden),
        (1001, "lato", "110%", "appunti", "\n"),
    ] {
        let look = read(format!("/preferenze/{user}.txt"))?;
        if !look.ends_with(&format!(
            "\ndock = {dock}\ndimensione-dock = {size}\npulsanti-finestre = sinistra\nlettore-schermo = spento\nblocco-automatico = 10\nspegni-schermo = 15\ningrandimento = 100%\nfuso-orario = Europe/Rome\nenergia = equilibrato\n"
        )) {
            return Err(format!("dock dell'utente {user} inatteso:\n{look}").into());
        }
        let applications = read(format!("/preferenze/{user}-applicazioni.txt"))?;
        let starts = applications.starts_with(&format!("versione = 1\npreferita = {first}\n"));
        if !starts
            || !applications.ends_with(last)
            || (last == "\n"
                && (applications.contains("nascosto") || applications.contains("ordine")))
        {
            return Err(format!("preferite dell'utente {user} inattese:\n{applications}").into());
        }
    }
    Ok(())
}

/// Ogni utente trova nei propri documenti le immagini che ha salvato, e solo quelle.
pub(crate) fn check_shots(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (user, shown, part) in [
        (1000, "mario-menu", None),
        (1001, "anna-scartata", Some("330,236,328,176")),
    ] {
        let folder = format!("/utenti/{user}/documenti/Immagini");
        let saved = read_file(&volume, &format!("{folder}/Schermo 1.png"))?;
        let path = directory.join("schermata.png");
        fs::write(&path, saved)?;
        crate::desktop::compare_shot(directory, &path, shown, part)?;
        expect_file(&volume, &format!("{folder}/Schermo 2.png"), b"")?;
    }
    let saved = read_file(&volume, "/utenti/1000/documenti/Viaggi/Schermo 2.png")?;
    let path = directory.join("schermata.png");
    fs::write(&path, saved)?;
    crate::desktop::compare_shot(directory, &path, "mario-chiusa", None)?;
    Ok(())
}

/// Il file dato da un sito è nella cartella scelta da mario, intero e con il nome che gli ha dato.
pub(crate) fn check_download(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let folder = "/utenti/1000/documenti/Viaggi";
    let path = format!("{folder}/Ricevuta perché 2.txt");
    expect_file(&volume, &path, nova_net_simulator::sites::RECEIPT)
}

/// Copia i documenti di un utente in una cartella nuova.
pub(crate) fn documents(directory: &Path, user: &str) -> Result<PathBuf, Error> {
    let volume = extract(directory)?;
    let target = directory.join(format!("documenti-{user}"));
    fs::create_dir_all(&target)?;
    let request = format!("rdump /utenti/{user}/documenti {}", target.display());
    image::execute(Command::new("debugfs").args(["-R", &request]).arg(&volume))?;
    Ok(target.join("documenti"))
}

/// I gesti scelti da ognuno sono sul disco: tornare al profilo Standard con la tastiera non li cancella.
pub(crate) fn check_gestures(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let speed = "velocita-puntatore = 50%\n";
    let others = "titolo = doppio-clic:sinistro riduci-finestra\npressione = launcher\n\
                  pressione-lunga = notifiche\n";
    // Il ripristino con la tastiera vale solo fino alla fine della sessione.
    let own = "gesto-in = impostazioni swipe:3:su launcher\n";
    for (user, scroll, double_click, movement, speed, operation, others) in [
        (
            1000,
            "attivo",
            1450,
            "movimento = 275%\n",
            speed,
            "launcher",
            others,
        ),
        (1001, "spento", 500, "", "", "notifiche", own),
    ] {
        let expected = format!(
            "versione = 1\n\
             profilo = standard\n\
             scorrimento-naturale = {scroll}\n\
             doppio-clic = {double_click}\n\
             {movement}\
             {speed}\
             gesto = swipe:3:su {operation}\n\
             {others}"
        );
        let path = format!("/preferenze/{user}-gesti.txt");
        expect_file(&volume, &path, expected.as_bytes())?;
    }
    // Salvato prima delle altre scelte, e senza quelle personali.
    let profile = "versione = 1\n\
                   profilo = standard\n\
                   scorrimento-naturale = spento\n\
                   doppio-clic = 500\n\
                   gesto = swipe:3:su launcher\n";
    let path = "/utenti/1000/documenti/Profili/ufficio.txt";
    expect_file(&volume, path, profile.as_bytes())
}

/// Ogni utente conserva solo le scorciatoie che ha cambiato.
pub(crate) fn check_shortcuts(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (user, keyboard, shortcut) in [
        (1000, "tastiera = americana\n", "launcher ctrl+alt+tasto:b"),
        (1001, "tastiera = spagnola\n", "impostazioni nessuna"),
    ] {
        let expected = format!(
            "versione = 1\n\
             profilo = standard\n\
             scorrimento-naturale = spento\n\
             doppio-clic = 500\n\
             {keyboard}\
             tasti = {shortcut}\n"
        );
        let path = format!("/preferenze/{user}-gesti.txt");
        expect_file(&volume, &path, expected.as_bytes())?;
    }
    Ok(())
}

/// Ogni utente conserva il proprio ingrandimento.
pub(crate) fn check_zoom(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (user, zoom) in [(1000, "125%"), (1001, "200%")] {
        let path = format!("/preferenze/{user}.txt");
        let text = String::from_utf8(read_file(&volume, &path)?)?;
        if !text.contains(&format!("\ningrandimento = {zoom}\n")) {
            return Err(format!("ingrandimento dell'utente {user} inatteso").into());
        }
    }
    Ok(())
}

/// L'orologio è già avanti di due ore: la data deve essere giusta fin dall'avvio.
const DATE_CORRECTION: &str = "secondi = 7200\n";

/// Ogni utente conserva il proprio fuso orario. La data regolata dal primo resta per tutti.
pub(crate) fn check_zone(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (user, zone) in [(1000, "Asia/Tokyo"), (1001, "Pacific/Auckland")] {
        let path = format!("/preferenze/{user}.txt");
        let text = String::from_utf8(read_file(&volume, &path)?)?;
        if !text.ends_with(&format!("\nfuso-orario = {zone}\nenergia = equilibrato\n")) {
            return Err(format!("fuso orario dell'utente {user} inatteso").into());
        }
    }
    let text = String::from_utf8(read_file(&volume, "/orologio/correzione.txt")?)?;
    let seconds = text
        .trim()
        .strip_prefix("secondi = ")
        .map(str::parse::<u64>);
    // Dal 26 dicembre alle 09:30 al 28 alle 15:20, meno il tempo trascorso dall'accensione.
    const MOST: u64 = (2 * 24 * 60 + 5 * 60 + 50) * 60;
    if !matches!(seconds, Some(Ok(seconds)) if (MOST - 6 * 60..=MOST).contains(&seconds)) {
        return Err(format!("correzione della data inattesa: {text}").into());
    }
    let changes = read_operations(&volume)?;
    let expected = "orologio data-modificata mario riuscita";
    if changes.iter().filter(|change| *change == expected).count() != 2 {
        return Err(format!("modifiche della data inattese: {changes:#?}").into());
    }
    Ok(())
}

/// La data è stata corretta una volta sola, da un server, e quello scelto per ultimo resta.
pub(crate) fn check_network_time(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    expect_file(&volume, "/orologio/rete.txt", b"server = tls.prova\n")?;
    let text = String::from_utf8(read_file(&volume, "/orologio/correzione.txt")?)?;
    let seconds = text
        .trim()
        .strip_prefix("secondi = ")
        .map(str::parse::<i64>);
    // Il server parte qualche istante prima della macchina virtuale.
    if !matches!(seconds, Some(Ok(seconds)) if (seconds - 7200).abs() <= 5) {
        return Err(format!("correzione della data inattesa: {text}").into());
    }
    let mut changes = read_operations(&volume)?;
    changes.retain(|change| change.starts_with("orologio "));
    let mut expected = vec!["orologio ora-di-rete mario riuscita"; 5];
    expected.push("orologio data-modificata ora-di-rete riuscita");
    if changes != expected {
        return Err(format!("modifiche della data inattese: {changes:#?}").into());
    }
    Ok(())
}

/// Il file delle protezioni, con il solo server dei nomi. L'indirizzo è quello del router simulato.
fn names_file(server: &str) -> String {
    format!("nova-firewall 1\nnomi 10.0.2.2 {server}\n")
}

/// Il server scelto vale anche al prossimo avvio, e il registro dice chi l'ha cambiato.
pub(crate) fn check_names(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let server = names_file(nova_net_simulator::tls::VALID);
    expect_file(&volume, "/permessi/firewall.txt", server.as_bytes())?;
    let mut changes = read_operations(&volume)?;
    changes.retain(|change| change.starts_with("permessi "));
    let expected = [
        "permessi amministrazione-firewall mario riuscita",
        // Prima quello con il certificato revocato, poi quello vero.
        "permessi nomi-cifrati rete riuscita",
        "permessi nomi-cifrati rete riuscita",
    ];
    if changes != expected {
        return Err(format!("modifiche inattese: {changes:#?}").into());
    }
    Ok(())
}

/// Ciò che i due utenti hanno fatto è sul disco, ognuno nella propria cartella.
pub(crate) fn check_files(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (path, expected) in [
        (
            "/utenti/1000/documenti/Relazione finale.txt",
            "scritto da un altro sistema\n",
        ),
        // Estratti da un archivio creato con RustyFiles.
        (
            "/utenti/1000/documenti/Viaggi (2)/spese.csv",
            DOCUMENTS[2].1,
        ),
        (
            "/utenti/1000/documenti/Viaggi (2)/Lisbona/orari.txt",
            DOCUMENTS[1].1,
        ),
        // Eliminato per sempre.
        ("/utenti/1000/documenti/bilancio.csv", ""),
        // Spostata sulla chiavetta.
        ("/utenti/1000/documenti/lettera.txt", ""),
        ("/utenti/1000/documenti/.cestino/1/elemento", ""),
        // Eliminata, ripristinata e poi trascinata in una cartella.
        ("/utenti/1001/documenti/lettera.txt", ""),
        ("/utenti/1001/documenti/Viaggi/lettera.txt", DOCUMENTS[4].1),
        // Nel Cestino.
        ("/utenti/1001/documenti/bilancio.csv", ""),
        ("/utenti/1001/documenti/.cestino/1/elemento", DOCUMENTS[3].1),
    ] {
        expect_file(&volume, path, expected.as_bytes())?;
    }
    Ok(())
}

/// Dopo un riordino annullato e uno confermato: i documenti sono al posto nuovo, tutti e uguali, e il registro li elenca.
pub(crate) fn check_tidy(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let documents = "/utenti/1000/documenti";
    for (path, expected) in [
        ("bilancio.csv", ""),
        ("lettera.txt", ""),
        ("Testi/bilancio.csv", DOCUMENTS[3].1),
        ("Testi/lettera.txt", DOCUMENTS[4].1),
        // Questo riordino è stato proposto, ma non confermato.
        ("Viaggi/spese.csv", DOCUMENTS[2].1),
        ("Ricette/pane.txt", DOCUMENTS[0].1),
    ] {
        expect_file(&volume, &format!("{documents}/{path}"), expected.as_bytes())?;
    }
    let folders = list(&volume, documents)?;
    let record = String::from_utf8(read_file(&volume, &format!("{documents}/.riordini.txt"))?)?;
    let moves = "  bilancio.csv -> Testi/bilancio.csv\n  lettera.txt -> Testi/lettera.txt\n";
    let count = record.matches(moves).count();
    let lines = record.lines().count();
    if (count, lines) != (2, 6) || folders.iter().any(|name| name.contains("dicembre")) {
        return Err(format!("riordino inatteso: {folders:?}\n{record}").into());
    }
    Ok(())
}

/// Righe scritte da mario nello scenario `shell-dal-vivo`.
const SHELL_HISTORY: &str = "echo prova riuscita\n\
                             echo read > leggi\n\
                             brush leggi\n\
                             while true; do true; done\n\
                             echo ciao > nota.txt\n\
                             mkdir prove vecchie\n\
                             cp lettera.txt bozza.txt\n\
                             cp bozza.txt prove\n\
                             mv prove/bozza.txt prove/copia.txt\n\
                             rm bozza.txt\n\
                             rm -r vecchie\n\
                             ls\n\
                             cat prove/copia.txt\n\
                             sleep 300\n\
                             head -n 1 lettera.txt; tail -n 1 lettera.txt; sort bilancio.csv; wc -l lettera.txt\n\
                             date > ora.txt; wc -l ora.txt; mkdir vuota; rmdir vuota; rm ora.txt\n\
                             appunti\n\
                             wordcraft\n\
                             rustyshot\n\
                             exit\n\
                             while true; do true; done\n";

/// Ciò che gli utenti hanno chiesto alla shell è sul disco, e un comando senza permesso non ha lasciato nulla.
pub(crate) fn check_shell_files(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (path, expected) in [
        ("/utenti/1000/documenti/leggi", "read\n"),
        ("/utenti/1000/documenti/nota.txt", "ciao\n"),
        // Copiato, spostato e poi eliminato nella cartella di partenza.
        ("/utenti/1000/documenti/prove/copia.txt", DOCUMENTS[4].1),
        ("/utenti/1000/documenti/lettera.txt", DOCUMENTS[4].1),
        ("/utenti/1001/documenti/lettera.txt", DOCUMENTS[4].1),
        (
            "/utenti/1000/applicazioni/standard/rustyterminal/cronologia",
            SHELL_HISTORY,
        ),
    ] {
        expect_file(&volume, path, expected.as_bytes())?;
    }
    let expected: [(&str, &[&str]); 3] = [
        // Senza `bozza.txt` e la cartella `vecchie`, che mario ha eliminato, e senza file incompleti.
        (
            "1000/documenti",
            &[
                "Ricette",
                "Viaggi",
                "bilancio.csv",
                "leggi",
                "lettera.txt",
                "nota.txt",
                "prove",
            ],
        ),
        ("1000/documenti/prove", &["copia.txt"]),
        // Senza ciò che anna non poteva creare.
        (
            "1001/documenti",
            &["Ricette", "Viaggi", "bilancio.csv", "lettera.txt"],
        ),
    ];
    for (folder, expected) in expected {
        let mut names = list(&volume, &format!("/utenti/{folder}"))?;
        names.sort();
        if names != expected {
            return Err(format!("contenuto inatteso in {folder}: {names:?}").into());
        }
    }
    Ok(())
}

/// Le scelte fatte nelle impostazioni sono sul disco, ognuna per il suo utente.
pub(crate) fn check_settings(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let expected = |color: &str, dark: &str, transparency: &str, dock: &str, energy: &str| {
        format!(
            "versione = 1\n\
             tema-chiaro = pure\n\
             tema-scuro = {dark}\n\
             aspetto = scuro\n\
             chiaro-dalle = 07:00\n\
             scuro-dalle = 19:00\n\
             colore = {color}\n\
             contrasto = normale\n\
             testo = 100%\n\
             movimento = completo\n\
             trasparenza = {transparency}\n\
             dock = {dock}\n\
             dimensione-dock = 100%\n\
             pulsanti-finestre = sinistra\n\
             lettore-schermo = spento\nblocco-automatico = 10\nspegni-schermo = 15\ningrandimento = 100%\nfuso-orario = Europe/Rome\nenergia = {energy}\n"
        )
    };
    let mario = expected("#1a7f37", "deep-blue", "auto", "lato", "efficienza");
    let anna = expected("tema", "cosmic", "accesa", "basso", "prestazioni");
    let choices = "nova-permessi 1\n\
                   1000 standard ricette rete consenti\n\
                   1000 standard ricette microfono nega\n";
    for (path, expected) in [
        ("/preferenze/1000.txt", &*mario),
        ("/preferenze/1001.txt", &*anna),
        ("/permessi/scelte.txt", choices),
    ] {
        expect_file(&volume, path, expected.as_bytes())?;
    }
    let accounts = String::from_utf8(read_file(&volume, "/identita/account.txt")?)?;
    let users: Vec<&str> = accounts
        .lines()
        .filter(|line| line.starts_with("utente "))
        .filter_map(|line| line.split_once(" argon2id"))
        .map(|(user, _)| user)
        .collect();
    let expected = [
        "utente 1000 mario amministratore",
        "utente 1001 anna standard",
        "utente 1003 sara amministratore",
    ];
    if users != expected {
        return Err(format!("utenti inattesi: {users:?}").into());
    }
    // Anna ha cambiato la password al secondo tentativo.
    let operations = read_operations(&volume)?;
    let mut attempts = operations
        .iter()
        .rev()
        .filter(|operation| operation.starts_with("identita password-modificata anna "));
    let last = [attempts.next(), attempts.next()].map(|operation| operation.map(String::as_str));
    let expected = [
        Some("identita password-modificata anna riuscita"),
        Some("identita password-modificata anna fallita"),
    ];
    if last != expected {
        return Err(format!("cambio della password inatteso: {operations:#?}").into());
    }
    Ok(())
}

/// Come [`check_settings`], per la rete: chi la protegge ha riscritto la password.
pub(crate) fn check_network(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    // L'indirizzo è quello del router simulato.
    let expected = "nova-firewall 1\n\
                    privata 02:00:00:00:00:01\n\
                    blocca standard/ricette uscita * * * *\n";
    expect_file(&volume, "/permessi/firewall.txt", expected.as_bytes())?;
    let operations = read_operations(&volume)?;
    for expected in [
        "permessi amministrazione-firewall mario riuscita",
        "permessi rete-privata rete riuscita",
        "permessi firewall-blocca ricette riuscita",
    ] {
        if !operations.iter().any(|operation| operation == expected) {
            return Err(format!("manca «{expected}» da {operations:#?}").into());
        }
    }
    Ok(())
}

/// Il suono scelto da mario, copiato tra le sue preferenze. I suoi documenti restano com'erano.
pub(crate) fn check_file_choice(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let choices: &[u8] =
        b"nova-suoni 1\nprofilo standard\nvolume 100\nmuto no\nbase standard\nsostituito rete.persa\n";
    expect_file(&volume, "/preferenze-suoni/1000.txt", choices)?;
    expect_file(
        &volume,
        "/preferenze-suoni/1000/rete.persa.wav",
        CHOICES[0].1,
    )?;
    for (path, content) in CHOICES {
        expect_file(&volume, &format!("/utenti/1000/documenti/{path}"), content)?;
    }
    Ok(())
}

/// I documenti ripristinati stanno in una cartella nuova, il file scelto da solo in un'altra, e quelli di prima sono
/// uguali.
pub(crate) fn check_restored(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let documents = "/utenti/1000/documenti";
    let folder = format!("{documents}/Ripristinati");
    let copies = list(&volume, &folder)?;
    let [copy, single] = copies.as_slice() else {
        return Err(format!("cartelle ripristinate inattese: {copies:?}").into());
    };
    if !copy.starts_with("Copia del ") {
        return Err(format!("nome inatteso: {copy}").into());
    }
    let files = list(&volume, &format!("{folder}/{single}"))?;
    if *single != format!("{copy} (2)") || files != ["spese.csv"] {
        return Err(format!("in {single}: {files:?}").into());
    }
    let texts = DOCUMENTS.map(|(path, text)| (path, text.as_bytes()));
    for (path, content) in texts.into_iter().chain([PHOTO]) {
        expect_file(&volume, &format!("{documents}/{path}"), content)?;
        expect_file(&volume, &format!("{folder}/{copy}/{path}"), content)?;
        if path == "Viaggi/spese.csv" {
            expect_file(&volume, &format!("{folder}/{single}/spese.csv"), content)?;
        }
    }
    Ok(())
}

/// Come [`check_settings`], per i suoni.
pub(crate) fn check_sounds(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (user, choices) in [
        (
            1000,
            "profilo personalizzato\nvolume 50\nmuto no\nbase completo\nspento rete.ripristinata\n",
        ),
        (
            1001,
            "profilo silenzioso\nvolume 100\nmuto no\nbase standard\n",
        ),
        (
            1002,
            "profilo standard\nvolume 100\nmuto sì\nbase standard\n",
        ),
    ] {
        let path = format!("/preferenze-suoni/{user}.txt");
        expect_file(
            &volume,
            &path,
            format!("nova-suoni 1\n{choices}").as_bytes(),
        )?;
    }
    Ok(())
}

/// Le immagini attese dagli scenari di [`Script`].
pub(crate) fn reference_desktop(arguments: &[&str]) -> Result<(), Error> {
    graphics_command(arguments, &DESKTOP)
}

/// Come [`reference_desktop`], con un motore per NOVA Browser e le impostazioni dei suoi caratteri.
pub(crate) fn reference_browser(
    arguments: &[&str],
    motor: &Path,
    fonts: Option<&Path>,
) -> Result<(), Error> {
    let mut variables = vec![("NOVA_MOTORE", motor)];
    variables.extend(fonts.map(|fonts| ("FONTCONFIG_FILE", fonts)));
    graphics_command_with(arguments, &DESKTOP, &variables)
}

/// Come [`reference_desktop`], con i caratteri installati a parte.
pub(crate) fn reference_fonts(arguments: &[&str], fonts: &[PathBuf]) -> Result<(), Error> {
    let fonts = std::env::join_paths(fonts)?;
    let variables = [("NOVA_CARATTERI", Path::new(&fonts))];
    graphics_command_with(arguments, &DESKTOP, &variables)
}

const DESKTOP: [&str; 4] = ["--package", "nova-desktop-test", "--example", "scrivania"];

/// Un salvataggio incompleto fatto con altri strumenti.
const DAMAGED_PREFERENCES: &str = "versione = 1\ntema-chiaro = pu";

/// Il documento salvato da WordCraft si rilegge con il suo programma da riga di comando, su Linux.
pub(crate) fn check_craft(directory: &Path, index: usize) -> Result<(), Error> {
    // Il nome del file lo propone il programma: WordCraft usa il testo.
    let (name, arguments, expected) = match index {
        crafts::WORDCRAFT => ("NovaNova.docx", &["text"][..], "NovaNova"),
        crafts::GRIDCRAFT => ("Book1.xlsx", &["cat", "--csv"][..], "2\n3\n5\n"),
        crafts::DECKCRAFT => ("Presentation1.deckcraft", &["info"][..], "\"Nova\""),
        crafts::NOTEPADRR => ("Untitled 1.txt", &[][..], "Nova"),
        crafts::RSCODE | crafts::VSCODIUM => ("lettera.txt", &[][..], "Nova "),
        crafts::BRAVE => ("Ricevuta perché.txt", &[][..], "Hai speso 12 €."),
        // Il file aperto non cambia.
        _ => return Ok(()),
    };
    let volume = extract(directory)?;
    let document = directory.join(name);
    let content = read_file(&volume, &format!("/utenti/1000/documenti/{name}"))?;
    // Un testo si legge così com'è.
    let text = if arguments.is_empty() {
        String::from_utf8(content)?
    } else {
        fs::write(&document, content)?;
        crafts::CRAFTS[index].read(arguments, &document)?
    };
    if !text.contains(expected) {
        return Err(format!("contenuto inatteso in {name}: {text:?}").into());
    }
    Ok(())
}

/// Git, senza le impostazioni di chi esegue la prova.
fn git(folder: &Path) -> Command {
    let mut command = Command::new("/usr/bin/git");
    command
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .arg("-C")
        .arg(folder);
    command
}

/// Una cartella seguita da Git, con una versione già registrata, e un'estensione da installare.
fn prepare_code_work(documents: &Path, directory: &Path) -> Result<(), Error> {
    for arguments in [
        &["init", "--quiet", "--template=", "--initial-branch=main"][..],
        &["config", "user.name", "Mario"],
        &["config", "user.email", "mario@esempio.prova"],
        &["add", "lettera.txt"],
        &["commit", "--quiet", "--message=prima"],
    ] {
        image::execute(git(documents).args(arguments))?;
    }
    let folder = directory.join("estensione");
    fs::create_dir_all(folder.join("extension"))?;
    for (name, text) in EXTENSION {
        fs::write(folder.join("extension").join(name), text)?;
    }
    image::execute(
        Command::new("python3")
            .args(["-I", "-m", "zipfile", "--create"])
            .arg(documents.join("saluto.vsix"))
            .arg("extension")
            .current_dir(folder),
    )
}

/// La modifica è stata registrata da Git, e l'estensione installata ha lasciato la sua traccia.
pub(crate) fn check_code_work(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let documents = "/utenti/1000/documenti";
    expect_file(
        &volume,
        &format!("{documents}/estensione.txt"),
        b"Ciao dall'estensione",
    )?;
    let folder = directory.join("registrata");
    fs::create_dir_all(&folder)?;
    image::execute(
        Command::new("debugfs")
            .arg("-R")
            .arg(format!("rdump {documents}/.git {}", folder.display()))
            .arg(&volume),
    )?;
    let read = |arguments: &[&str]| -> Result<String, Error> {
        let output = git(&folder)
            .args(["-c", "safe.directory=*"])
            .args(arguments)
            .output()?;
        Ok(String::from_utf8(output.stdout)?)
    };
    let history = read(&["log", "--format=%an: %s"])?;
    if history != "Mario: seconda\nMario: prima\n" {
        return Err(format!("versioni inattese: {history:?}").into());
    }
    let letter = read(&["show", "HEAD:lettera.txt"])?;
    if !letter.starts_with("Nova Gentile Anna") {
        return Err(format!("lettera inattesa: {letter:?}").into());
    }
    Ok(())
}

/// Sul disco restano solo le scelte dell'ultimo utente, e il file rovinato di chi è stato eliminato non c'è più.
pub(crate) fn check_preferences(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let expected = "versione = 1\n\
                    tema-chiaro = pure\n\
                    tema-scuro = deep-blue\n\
                    aspetto = scuro\n\
                    chiaro-dalle = 07:00\n\
                    scuro-dalle = 19:00\n\
                    colore = tema\n\
                    contrasto = normale\n\
                    testo = 100%\n\
                    movimento = completo\n\
                    trasparenza = auto\n\
                    dock = tema\n\
                    dimensione-dock = 100%\n\
                    pulsanti-finestre = sinistra\n\
                    lettore-schermo = spento\nblocco-automatico = 10\nspegni-schermo = 15\ningrandimento = 100%\nfuso-orario = Europe/Rome\nenergia = equilibrato\n";
    for (path, expected) in [
        ("/preferenze/1000.txt", expected),
        ("/preferenze/1000.alterato", ""),
        ("/preferenze/1001.txt", ""),
        ("/preferenze/1001.alterato", ""),
        ("/preferenze/1.txt", ""),
    ] {
        expect_file(&volume, path, expected.as_bytes())?;
    }
    let operations = read_operations(&volume)?;
    let expected = "preferenze preferenze-alterate utente-1001 fallita";
    if operations.iter().filter(|line| *line == expected).count() != 1 {
        return Err(format!("operazioni inattese: {operations:?}").into());
    }
    Ok(())
}

/// Le finestre attese dallo scenario `preferenze`.
pub(crate) fn reference_preferences(arguments: &[&str]) -> Result<(), Error> {
    let options = ["--package", "nova-ui-test", "--example", "preferenze"];
    graphics_command(arguments, &options)
}

/// L'applicazione di prova dei componenti, per Linux.
pub(crate) fn reference_components(arguments: &[&str]) -> Result<(), Error> {
    graphics_command(arguments, &["--package", "nova-ui-test"])
}

/// Come [`reference_components`], per la finestra con testi cinesi, giapponesi e coreani.
pub(crate) fn reference_writings(arguments: &[&str]) -> Result<(), Error> {
    let options = ["--package", "nova-ui-test", "--bin", "nova-writings-test"];
    graphics_command(arguments, &options)
}

/// Da indicare prima di preparare una macchina che non può sospendersi: la scrivania non offre il comando.
pub(crate) fn expect_no_suspension() {
    HAS_SUSPENSION.store(false, Ordering::Relaxed);
}

/// Da indicare prima di preparare una macchina con il processore reale: disegna abbastanza in fretta perché il servizio
/// grafico, che decide da solo, accenda la trasparenza. In emulazione resta spenta.
pub(crate) fn expect_transparency() {
    IS_TRANSPARENT.store(true, Ordering::Relaxed);
}

static IS_TRANSPARENT: AtomicBool = AtomicBool::new(false);
static HAS_SUSPENSION: AtomicBool = AtomicBool::new(true);

fn graphics_command(arguments: &[&str], options: &[&str]) -> Result<(), Error> {
    graphics_command_with(arguments, options, &[])
}

fn graphics_command_with(
    arguments: &[&str],
    options: &[&str],
    variables: &[(&str, &Path)],
) -> Result<(), Error> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../graphics/Cargo.toml");
    let (command, rest) = arguments.split_first().ok_or("comando assente")?;
    let mut cargo = cargo::command();
    if IS_TRANSPARENT.load(Ordering::Relaxed) {
        cargo.env("NOVA_TRASPARENZA", "accesa");
    }
    if !HAS_SUSPENSION.load(Ordering::Relaxed) {
        cargo.env("NOVA_SOSPENSIONE", "assente");
    }
    image::execute(
        cargo
            .envs(variables.iter().copied())
            .arg(command)
            .args(["--release", "--locked", "--quiet"])
            .args(options)
            .arg("--manifest-path")
            .arg(manifest)
            .args(rest),
    )
}

/// Confronta le schermate con quelle che lo stesso programma disegna su Linux. Le copia nella cartella
/// `output`, così si possono guardare.
pub(crate) fn check_graphics(
    architecture: Architecture,
    directory: &Path,
    output: &Path,
) -> Result<(), Error> {
    let volume = extract(directory)?;
    let expected = directory.join("linux");
    fs::create_dir_all(&expected)?;
    fs::create_dir_all(output)?;
    let path = expected.to_str().ok_or("percorso temporaneo non valido")?;
    reference_program(&["run", "--", "schermate", path])?;
    for theme in ["pure", "cosmic", "deep-blue"] {
        let name = format!("{theme}.png");
        let drawn = read_file(&volume, &format!("/dati/{name}"))?;
        fs::write(output.join(&name), &drawn)?;
        let reference = expected.join(&name);
        if architecture == Architecture::Arm64 {
            // Una moltiplicazione e la somma che segue sono una sola operazione, che arrotonda una volta invece di due.
            let images = [output.join(&name), reference];
            let [Some(drawn), Some(reference)] = images.each_ref().map(|path| path.to_str()) else {
                return Err("percorso non valido".into());
            };
            reference_program(&["run", "--", "confronta", drawn, reference])?;
        } else if drawn != fs::read(reference)? {
            return Err(format!("{name} non coincide con quella di Linux").into());
        }
    }
    Ok(())
}

/// Copia un programma senza le informazioni di debug, che ne sono quasi tutto il contenuto: il sistema
/// lo legge per intero a ogni avvio.
pub(crate) fn copy_program(source: &Path, target: &Path) -> Result<(), Error> {
    let output = Command::new("rustc")
        .args(["--print", "target-libdir"])
        .output()
        .map_err(|error| format!("impossibile avviare rustc: {error}"))?;
    let libraries = String::from_utf8(output.stdout)?;
    // Lo strumento fa parte del compilatore e ne usa le librerie: `<cartella>/lib` contiene
    // `rustlib/<sistema>/lib` e `rustlib/<sistema>/bin`.
    let libraries = Path::new(libraries.trim());
    let shared = libraries.ancestors().nth(3).ok_or("rustc non trovato")?;
    let tool = libraries.with_file_name("bin/rust-objcopy");
    let status = Command::new(&tool)
        .env("LD_LIBRARY_PATH", shared)
        .arg("--strip-debug")
        .args([source, target])
        .status()
        .map_err(|error| format!("impossibile avviare {}: {error}", tool.display()))?;
    if !status.success() {
        return Err(format!("{} non copiato ({status})", source.display()).into());
    }
    Ok(())
}

/// Come [`check`], per il registro delle operazioni: ogni avvio può essere stato interrotto prima di
/// aggiornarlo, tranne l'ultimo.
pub(crate) fn check_system(directory: &Path, architecture: Architecture) -> Result<(), Error> {
    let volume = extract(directory)?;
    let operations = read_operations(&volume)?;
    let expected = [
        "NOVA servizio-escluso errato fallita",
        "NOVA servizio-escluso enorme fallita",
        "NOVA servizio-escluso orfano fallita",
        "NOVA servizio-escluso vuoto fallita",
        "NOVA sistema-ripartito sistema riuscita",
        "identita accesso ospite riuscita",
        "NOVA sessione-avviata ospite riuscita",
        "NOVA sessione-terminata ospite riuscita",
    ];
    // Ciò che è avvenuto dopo l'ultima interruzione. Quelle del servizio di identità possono
    // precedere altre ancora in coda.
    let last = &operations[operations.len().saturating_sub(expected.len())..];
    if !same_operations(last, &expected) {
        return Err(format!("operazioni inattese: {operations:#?}").into());
    }
    let refused = "permessi permessi-alterati permessi fallita";
    if !operations.iter().any(|operation| operation == refused) {
        return Err(format!("scelte alterate non segnalate: {operations:#?}").into());
    }
    let report = String::from_utf8(read_file(&volume, "/diagnostica/sistema.txt")?)?;
    // Dispositivi integrati nella macchina virtuale.
    let integrated: &[&str] = match architecture {
        Architecture::X86_64 => &[
            "- 8086:2918, collegamento interno: nessun driver necessario",
            "- 8086:2922, disco: sata",
            "- 8086:2930, bus: NESSUN DRIVER",
        ],
        Architecture::Arm64 => &["- 1b36:0008, collegamento interno: nessun driver necessario"],
    };
    let expected = [
        "- 1af4:1042, disco: disco",
        "- registro: avviato",
        "- rete: escluso, manca un dispositivo utilizzabile",
        "- errato: ESCLUSO, dichiarazione errata o dipendenza mancante",
        "- vuoto: ESCLUSO, dichiarazione errata o dipendenza mancante",
    ];
    for line in expected.iter().chain(integrated) {
        if !report.lines().any(|found| found == *line) {
            return Err(format!("manca \"{line}\" nella diagnostica:\n{report}").into());
        }
    }
    let damaged = DAMAGED_CHOICES.as_bytes();
    expect_file(&volume, "/permessi/scelte.alterato", damaged)?;
    expect_file(&volume, "/permessi/scelte.txt", b"")?;
    expect_file(&volume, "/utenti/ospite/appunti.txt", b"")
}

/// Come [`check`], dopo due sospensioni: ciò che è successo in seguito è arrivato sul disco.
pub(crate) fn check_suspension(directory: &Path) -> Result<(), Error> {
    let operations = read_operations(&extract(directory)?)?;
    let steps = [
        "schermo-bloccato mario",
        "sospensione-chiesta mario",
        "computer-risvegliato sistema",
        "schermo-sbloccato mario",
    ];
    let expected: Vec<_> = steps
        .iter()
        .cycle()
        .take(2 * steps.len())
        .map(|step| format!("NOVA {step} riuscita"))
        .collect();
    let is_step = |operation: &&String| steps.iter().any(|step| operation.contains(step));
    let found: Vec<_> = operations.iter().filter(is_step).cloned().collect();
    if found != expected {
        return Err(format!("operazioni inattese: {operations:#?}").into());
    }
    Ok(())
}

/// Come [`check`], per utenti, cartelle personali e registro delle operazioni.
pub(crate) fn check_identity(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (path, expected) in [
        ("/identita/senza-password.txt", "1000\n"),
        ("/utenti/1000/personale.txt", "mario"),
        ("/utenti/1001/personale.txt", "anna"),
        ("/utenti/ospite/personale.txt", ""),
        ("/utenti/eliminate/0/personale.txt", ""),
        ("/preferenze-suoni/1001.alterato", DAMAGED_SOUNDS),
        ("/preferenze-suoni/1001.txt", ""),
    ] {
        expect_file(&volume, path, expected.as_bytes())?;
    }
    expect_profile(&volume, "silenzioso")?;
    let accounts = String::from_utf8(read_file(&volume, "/identita/account.txt")?)?;
    let lines: Vec<Vec<&str>> = accounts
        .lines()
        .map(|line| line.split([' ', ',']).take(5).collect())
        .collect();
    let expected = [
        vec!["nova-account", "1", "1004"],
        vec!["utente", "1000", "mario", "amministratore", "argon2id"],
        vec!["utente", "1001", "anna", "standard", "argon2id"],
        vec!["gruppo", "1002", "famiglia", "1001"],
    ];
    if lines != expected {
        return Err(format!("elenco degli utenti inatteso:\n{accounts}").into());
    }

    let operations = read_operations(&volume)?;
    for (operation, count) in [
        ("identita account-creato mario riuscita", 1),
        ("identita account-creato anna riuscita", 1),
        ("identita installa-senza-password mario riuscita", 2),
        ("identita password-per-installare mario riuscita", 1),
        ("identita account-creato sconosciuto vietata", 4),
        ("identita account-eliminato mario fallita", 1),
        ("identita account-eliminato temporaneo riuscita", 1),
        ("segreti segreti-eliminati utente-1003 riuscita", 1),
        ("identita amministrazione mario fallita", 1),
        ("identita amministrazione mario riuscita", 1),
        ("identita amministrazione anna vietata", 1),
        ("identita password-modificata anna riuscita", 1),
        ("identita password-modificata anna fallita", 2),
        ("identita gruppo-creato famiglia riuscita", 1),
        ("identita membro-aggiunto anna riuscita", 1),
        ("NOVA sessione-terminata mario riuscita", 1),
        ("NOVA sessione-terminata anna riuscita", 1),
        ("NOVA sessione-terminata ospite riuscita", 1),
    ] {
        let found = operations.iter().filter(|known| *known == operation);
        if found.count() != count {
            return Err(
                format!("\"{operation}\" non compare {count} volte: {operations:#?}").into(),
            );
        }
    }
    Ok(())
}

/// Come [`check`], per documenti, scelte e cartelle delle applicazioni.
pub(crate) fn check_permissions(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let home = "/utenti/1000";
    for (path, expected) in [
        ("documenti/lettera.txt", "modificata dall'applicazione\n"),
        ("applicazioni/standard/editor/proprio.txt", "nulla"),
        ("applicazioni/ristretto/editor/proprio.txt", "nulla"),
    ] {
        expect_file(&volume, &format!("{home}/{path}"), expected.as_bytes())?;
    }
    let choices = b"nova-permessi 1\n1000 standard editor schermo nega\n";
    expect_file(&volume, "/permessi/scelte.txt", choices)?;
    let firewall =
        b"nova-firewall 1\nprivata 02:00:00:00:00:01\nblocca * uscita * * 203.0.113.0/24 *\n";
    expect_file(&volume, "/permessi/firewall.txt", firewall)?;
    expect_profile(&volume, "completo")?;
    // Eliminato quando l'utente è tornato al suono originale.
    let replaced = "/preferenze-suoni/1000/rete.ripristinata.wav";
    expect_file(&volume, replaced, b"")?;
    check_secrets(&volume)?;
    let operations = read_operations(&volume)?;
    let found: Vec<&str> = operations
        .iter()
        .filter_map(|operation| operation.strip_prefix("permessi "))
        .collect();
    let expected = [
        "consenti-documenti editor riuscita",
        "consenti-rete editor riuscita",
        "consenti-rete-locale editor riuscita",
        "consenti-microfono editor riuscita",
        "consenti-modifica-documenti editor riuscita",
        "consenti-connessioni-in-ingresso editor riuscita",
        "nega-rete-locale editor riuscita",
        "nega-microfono editor riuscita",
        "amministrazione-firewall sconosciuto vietata",
        "amministrazione-firewall mario riuscita",
        "amministrazione-firewall sconosciuto vietata",
        "firewall-blocca editor riuscita",
        "firewall-blocca editor fallita",
        "rete-privata rete riuscita",
        "firewall-togli editor riuscita",
        "firewall-blocca tutti riuscita",
        "firewall-togli tutti riuscita",
        "firewall-blocca tutti riuscita",
        "consenti-schermo editor vietata",
        "nega-schermo editor riuscita",
        "consenti-credenziali editor vietata",
        "dimentica-documenti editor riuscita",
    ];
    if found != expected {
        return Err(format!("scelte registrate inattese: {found:#?}").into());
    }
    for expected in [
        "segreti segreti-illeggibili utente-1000 fallita",
        "segreti segreti-eliminati utente-1000 riuscita",
    ] {
        if !operations.iter().any(|operation| operation == expected) {
            return Err(format!("operazione assente: {expected}").into());
        }
    }
    Ok(())
}

/// La VPN usata da mario dalle Impostazioni. Il file che ha scelto resta tra i suoi documenti.
pub(crate) fn check_vpn_page(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let operations = read_operations(&volume)?;
    let found: Vec<&str> = operations
        .iter()
        .filter_map(|operation| operation.strip_prefix("vpn "))
        .collect();
    let expected = [
        "vpn-aggiunta mario riuscita",
        "vpn-collegata mario riuscita",
        "vpn-scollegata mario riuscita",
        "vpn-rimossa mario riuscita",
    ];
    if found != expected {
        return Err(format!("operazioni inattese: {found:#?}").into());
    }
    expect_file(&volume, "/utenti/1000/documenti/Casa.conf", VPN.1)?;
    check_hidden_vpn(&volume, &operations)
}

/// La password e il nome della rete non devono comparire nel registro né, leggibili, tra i segreti.
pub(crate) fn check_wifi_page(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let secrets = read_file(&volume, "/segreti/1000.txt")?;
    let log = read_operations(&volume)?.join("\n");
    for text in ["buonasera", "NOVA tre"] {
        let is_in_secrets = secrets
            .windows(text.len())
            .any(|part| part == text.as_bytes());
        if is_in_secrets || log.contains(text) {
            return Err(format!("dato del Wi-Fi visibile: {text}").into());
        }
    }
    Ok(())
}

/// Come [`check`], per il registro delle operazioni della VPN, che non deve dire dove si collega l'utente.
pub(crate) fn check_vpn(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let operations = read_operations(&volume)?;
    let found: Vec<&str> = operations
        .iter()
        .filter_map(|operation| operation.strip_prefix("vpn "))
        .collect();
    let expected = [
        "amministrazione sconosciuto vietata",
        "amministrazione sconosciuto vietata",
        "vpn-aggiunta ada riuscita",
        "amministrazione sconosciuto vietata",
        "vpn-aggiunta ada fallita",
        "vpn-aggiunta ada riuscita",
        "vpn-rimossa ada riuscita",
        "vpn-rimossa ada riuscita",
        "vpn-aggiunta ada fallita",
        "vpn-aggiunta ada riuscita",
        "vpn-rimossa ada riuscita",
        "vpn-aggiunta ada riuscita",
        "vpn-aggiunta ada riuscita",
        "vpn-collegata ada fallita",
        "vpn-rimossa ada riuscita",
        "vpn-rimossa ada riuscita",
        "vpn-aggiunta ada riuscita",
        "vpn-collegata ada riuscita",
        "vpn-collegata ada riuscita",
        "vpn-scollegata ada riuscita",
        "vpn-aggiunta ada riuscita",
        "vpn-collegata ada riuscita",
        "vpn-scollegata ada riuscita",
        "vpn-collegata ada riuscita",
        "vpn-scollegata ada riuscita",
        "vpn-collegata ada riuscita",
        "vpn-scollegata ada riuscita",
    ];
    if found != expected {
        return Err(format!("operazioni inattese: {found:#?}").into());
    }
    check_hidden_vpn(&volume, &operations)
}

/// Nome, server e chiavi non devono comparire nel registro né, leggibili, tra i segreti.
fn check_hidden_vpn(volume: &Path, operations: &[String]) -> Result<(), Error> {
    let secrets = read_file(volume, "/segreti/1000.txt")?;
    let log = operations.join("\n");
    for text in ["10.9.0", "vpn.prova", "PrivateKey", "Casa"] {
        let is_in_secrets = secrets
            .windows(text.len())
            .any(|part| part == text.as_bytes());
        if is_in_secrets || log.contains(text) {
            return Err(format!("dato della VPN visibile: {text}").into());
        }
    }
    Ok(())
}

/// Come [`check`], per le applicazioni installate e il registro delle operazioni.
pub(crate) fn check_packages(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let folder = "/programmi/applicazioni";
    expect_file(&volume, &format!("{folder}/motore/programma"), b"nessuno")?;
    let [owner, heir] = [1, 3].map(|byte| SecretKey::new(&[byte; 32]).public());
    let publishers = format!("editor {heir}\nmotore {owner}\n");
    expect_file(
        &volume,
        &format!("{folder}/.editori"),
        publishers.as_bytes(),
    )?;
    for path in ["editor", ".nuova", ".nuova-0", ".nuova-1", ".vecchia"] {
        expect_file(&volume, &format!("{folder}/{path}/applicazione.txt"), b"")?;
    }
    expect_file(&volume, &format!("{folder}/.scambio"), b"")?;
    let operations = read_operations(&volume)?;
    let found: Vec<&str> = operations
        .iter()
        .filter_map(|operation| operation.strip_prefix("pacchetti "))
        .collect();
    let expected = [
        "amministrazione sconosciuto vietata",
        "amministrazione mario riuscita",
        "amministrazione sconosciuto vietata",
        "amministrazione mario riuscita",
        "amministrazione sconosciuto vietata",
        "amministrazione mario riuscita",
        "applicazione-installata motore riuscita",
        "applicazione-installata editor riuscita",
        "editore-diverso editor vietata",
        "applicazione-installata editor vietata",
        "applicazione-installata editor riuscita",
        "applicazione-installata editor fallita",
        "applicazione-installata editor riuscita",
        "editore-cambiato editor riuscita",
        "editore-diverso editor vietata",
        "amministrazione mario riuscita",
        "amministrazione sconosciuto vietata",
        "amministrazione mario riuscita",
        "amministrazione sconosciuto vietata",
        "amministrazione mario riuscita",
        "amministrazione sconosciuto vietata",
        "applicazione-rimossa motore fallita",
        "applicazione-rimossa editor riuscita",
        "applicazione-rimossa sconosciuto fallita",
        "editore-diverso editor vietata",
    ];
    if found != expected {
        return Err(format!("operazioni inattese: {found:#?}").into());
    }
    Ok(())
}

/// Come [`check`], per le applicazioni installate e rimosse da mario nelle Impostazioni.
pub(crate) fn check_chosen_packages(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let folder = "/programmi/applicazioni";
    expect_file(
        &volume,
        &format!("{folder}/diario/applicazione.txt"),
        DIARY.as_bytes(),
    )?;
    for name in ["appunti", "cambiata", ".nuova", ".vecchia"] {
        expect_file(&volume, &format!("{folder}/{name}/applicazione.txt"), b"")?;
    }
    let operations = read_operations(&volume)?;
    let found: Vec<&str> = operations
        .iter()
        .filter_map(|operation| operation.strip_prefix("pacchetti "))
        .collect();
    let administrator = "amministrazione mario riuscita";
    let installed = "applicazione-installata diario riuscita";
    let expected = [
        administrator,
        administrator,
        installed,
        administrator,
        installed,
        administrator,
        "applicazione-rimossa appunti riuscita",
    ];
    if found != expected {
        return Err(format!("operazioni inattese: {found:#?}").into());
    }
    Ok(())
}

/// Come [`check`], per la lettura del registro: resta scritta, e non lo cambia.
pub(crate) fn check_security(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let log = String::from_utf8(read_file(&volume, "/registro/operazioni.txt")?)?;
    if !log.starts_with(PAST_OPERATIONS) {
        return Err("le operazioni passate sono cambiate".into());
    }
    let past = PAST_OPERATIONS.lines().count();
    let operations = read_operations(&volume)?;
    let reading: Vec<_> = operations[past..]
        .iter()
        .filter(|operation| {
            let mut words = operation.split(' ').skip(1);
            matches!(words.next(), Some("amministrazione" | "registro-letto"))
        })
        .collect();
    // La prima conferma è per creare gli altri utenti, le altre per leggere il registro.
    let expected = [
        "identita amministrazione mario riuscita",
        "identita amministrazione mario fallita",
        "identita amministrazione mario riuscita",
        "identita registro-letto mario riuscita",
    ];
    if reading != expected {
        return Err(format!("operazioni inattese: {reading:#?}").into());
    }
    Ok(())
}

/// Cartelle rimaste nel dock, e ciò che dal dock è finito nel Cestino.
pub(crate) fn check_dock(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for user in [1000, 1001] {
        let path = format!("/preferenze/{user}-cartelle.txt");
        expect_file(&volume, &path, b"versione = 1\ncartella = Ricette\n")?;
    }
    for path in [
        "1000/documenti/lettera.txt",
        "1001/documenti/Viaggi/spese.csv",
    ] {
        if read_file(&volume, &format!("/utenti/{path}")).is_ok_and(|content| !content.is_empty()) {
            return Err(format!("{path} non è nel Cestino").into());
        }
    }
    Ok(())
}

/// L'archivio delle password è cifrato, e si apre anche su Linux con ciò che ha scritto l'utente nella prova.
pub(crate) fn check_vault(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let file = expect_archive(&volume)?;
    // La copia è lo stesso file cifrato, dove l'utente ha scelto.
    let copy = format!("/utenti/1000/documenti/{VAULT_COPY}");
    expect_file(&volume, &copy, &file)?;
    // Chi lo ha solo aperto non ne ha uno.
    expect_file(&volume, &format!("/utenti/1001/{VAULT_FILE}"), b"")
}

/// L'archivio del computer è la copia buona, byte per byte, e le copie non sono cambiate.
pub(crate) fn check_vault_copy(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let file = expect_archive(&volume)?;
    let chosen = directory.join("scelte");
    if file != fs::read(chosen.join(VAULT_COPY))? {
        return Err("l'archivio non è la copia scelta".into());
    }
    for name in [VAULT_COPY, DAMAGED_VAULT_COPY] {
        let path = format!("/utenti/1000/documenti/{name}");
        expect_file(&volume, &path, &fs::read(chosen.join(name))?)?;
    }
    Ok(())
}

/// L'archivio di mario, che contiene solo la voce della prova.
fn expect_archive(volume: &Path) -> Result<Vec<u8>, Error> {
    use nova_password_archive::{Archive, Opener};
    let file = read_file(volume, &format!("/utenti/1000/{VAULT_FILE}"))?;
    let archive = Archive::open(&file, Opener::Password(VAULT_PASSWORD))?;
    let [entry] = archive.entries.as_slice() else {
        return Err(format!("voci inattese: {}", archive.entries.len()).into());
    };
    let found = [&entry.title, &entry.user, &entry.password].map(|text| text.as_str());
    if found != VAULT_ENTRY {
        return Err("contenuto inatteso nell'archivio delle password".into());
    }
    if ["posta", "zattera"]
        .iter()
        .any(|text| file.windows(text.len()).any(|part| part == text.as_bytes()))
    {
        return Err("password in chiaro nel file".into());
    }
    Ok(file)
}

/// Applicazioni installate da RustyStore, e l'archivio aggiunto, che resta di chi lo ha aggiunto.
pub(crate) fn check_store(directory: &Path, architecture: Architecture) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (name, manifest) in PUBLISHED {
        let path = format!("/programmi/applicazioni/{name}/applicazione.txt");
        let manifest = manifest_for(manifest, architecture);
        expect_file(&volume, &path, manifest.as_bytes())?;
    }
    let operations = read_operations(&volume)?;
    let found: Vec<&str> = operations
        .iter()
        .filter_map(|operation| operation.strip_prefix("pacchetti "))
        .collect();
    let expected = [
        "amministrazione mario riuscita",
        "applicazione-installata motore riuscita",
        "applicazione-installata disegno riuscita",
        "amministrazione mario riuscita",
        "applicazione-installata appunti riuscita",
    ];
    if found != expected {
        return Err(format!("operazioni inattese: {found:#?}").into());
    }
    Ok(())
}

/// Come [`check`], per le applicazioni scaricate.
pub(crate) fn check_repository(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (name, version) in [
        ("motore", "1.5.0"),
        ("disegno", "1.0.0"),
        ("editor", "2.0.0"),
    ] {
        let path = format!("/programmi/applicazioni/{name}/programma");
        expect_file(&volume, &path, version.as_bytes())?;
    }
    for name in ["grande-1", "grande-2", "grande-3"] {
        for file in [0, MANY / 2, MANY - 1] {
            let folder = format!("/programmi/applicazioni/{name}/risorse/{}", file / 40);
            let content = large_file(name, file);
            expect_file(&volume, &format!("{folder}/{file}.txt"), content.as_bytes())?;
        }
    }
    Ok(())
}

/// Come [`check`], per le scelte fatte tramite il gestore delle applicazioni.
pub(crate) fn check_applications(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let choices = b"nova-permessi 1\n1000 standard breve documenti consenti\n";
    expect_file(&volume, "/permessi/scelte.txt", choices)
}

/// Come [`check`], per ciò che hanno salvato le applicazioni create con il kit. Restituisce la registrazione.
pub(crate) fn check_kit(directory: &Path) -> Result<Vec<u8>, Error> {
    let private = "/utenti/1000/applicazioni/standard";
    let volume = extract(directory)?;
    let path = format!("{private}/{}/conto.txt", sdk::COUNTER);
    expect_file(&volume, &path, b"3")?;
    let path = format!("{private}/{}/registrazione.wav", sdk::RECORDER);
    read_file(&volume, &path)
}

/// Come [`check`], per ciò che hanno scritto le applicazioni per Linux.
pub(crate) fn check_linux_applications(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let private = "/utenti/1000/applicazioni/standard/prova-linux";
    for (path, expected) in [
        ("avviata.txt", "si\n"),
        ("tmp/prova.txt", "temporaneo\n"),
        ("linux.txt", "scritto da un programma per Linux\n"),
    ] {
        expect_file(&volume, &format!("{private}/{path}"), expected.as_bytes())?;
    }
    Ok(())
}

/// Confronta senza tenere conto dell'ordine.
fn same_operations(found: &[String], expected: &[&str]) -> bool {
    let mut found: Vec<&str> = found.iter().map(String::as_str).collect();
    let mut expected = expected.to_vec();
    found.sort_unstable();
    expected.sort_unstable();
    found == expected
}

/// Operazioni registrate, senza numero e data. I numeri devono essere consecutivi.
pub(crate) fn read_operations(volume: &Path) -> Result<Vec<String>, Error> {
    let log = String::from_utf8(read_file(volume, "/registro/operazioni.txt")?)?;
    let mut operations = Vec::new();
    for (index, line) in log.lines().enumerate() {
        let fields: Vec<&str> = line.splitn(3, ' ').collect();
        let [number, date, operation] = fields[..] else {
            return Err(format!("riga errata nel registro: {line}").into());
        };
        let is_valid = number == (index + 1).to_string()
            && date.len() == "2026-12-26T01:02:03Z".len()
            && operation.split(' ').count() == 4;
        if !is_valid {
            return Err(format!("riga errata nel registro: {line}").into());
        }
        operations.push(operation.to_owned());
    }
    Ok(operations)
}

/// Copia la partizione in un file, dopo aver controllato tutto il resto del disco.
pub(crate) fn extract_partition(directory: &Path) -> Result<PathBuf, Error> {
    let data = fs::read(disk::path(directory, 0))?;
    let extra = data.len() - DISK as usize;
    let neighbor = &data[NEIGHBOR.start as usize + extra..NEIGHBOR.end as usize + extra];
    if neighbor.iter().any(|byte| *byte != PATTERN) {
        return Err("la partizione vicina è stata modificata".into());
    }
    let volume = volume_path(directory);
    fs::write(
        &volume,
        &data[VOLUME.start as usize..VOLUME.end as usize + extra],
    )?;
    Ok(volume)
}

fn extract(directory: &Path) -> Result<PathBuf, Error> {
    let volume = extract_partition(directory)?;
    check_filesystem(&volume)?;
    Ok(volume)
}

/// I segreti di `nova-permissions-test` sono sul disco, ma non si leggono in alcun suo punto.
fn check_secrets(volume: &Path) -> Result<(), Error> {
    let content = read_file(volume, "/segreti/1000.txt")?;
    if !content.starts_with(b"nova-segreti 1\n") {
        return Err("file dei segreti assente o inatteso".into());
    }
    let data = fs::read(volume)?;
    for first in [0, 3] {
        let text: Vec<u8> = (0..24).map(|i| b'a' + (first + i * 7) % 26).collect();
        if data.windows(text.len()).any(|window| window == text) {
            return Err("un segreto si legge nel disco".into());
        }
    }
    Ok(())
}

/// Un file atteso vuoto può anche non esistere.
pub(crate) fn expect_file(volume: &Path, path: &str, expected: &[u8]) -> Result<(), Error> {
    if read_file(volume, path)? != expected {
        return Err(format!("contenuto inatteso in {path}").into());
    }
    Ok(())
}

/// Profilo dei suoni di sistema scelto dal primo utente.
fn expect_profile(volume: &Path, expected: &str) -> Result<(), Error> {
    let content = String::from_utf8(read_file(volume, "/preferenze-suoni/1000.txt")?)?;
    if !content
        .lines()
        .any(|line| line == format!("profilo {expected}"))
    {
        return Err(format!("preferenze dei suoni inattese:\n{content}").into());
    }
    Ok(())
}

/// Nomi degli elementi di una cartella.
fn list(volume: &Path, folder: &str) -> Result<Vec<String>, Error> {
    let output = Command::new("debugfs")
        .args(["-R", &format!("ls -p \"{folder}\"")])
        .arg(volume)
        .output()
        .map_err(|error| format!("impossibile avviare debugfs: {error}"))?;
    // Una riga per elemento: /inode/permessi/utente/gruppo/nome/dimensione/
    let text = String::from_utf8(output.stdout)?;
    let names = text.lines().filter_map(|line| line.split('/').nth(5));
    let names = names.filter(|name| !matches!(*name, "." | ".."));
    Ok(names.map(Into::into).collect())
}

/// Contenuto secondo Linux, vuoto se il file non esiste.
fn read_file(volume: &Path, path: &str) -> Result<Vec<u8>, Error> {
    let output = Command::new("debugfs")
        .args(["-R", &format!("cat \"{path}\"")])
        .arg(volume)
        .output()
        .map_err(|error| format!("impossibile avviare debugfs: {error}"))?;
    Ok(output.stdout)
}

/// Decisioni sulle schede collegate a computer acceso.
pub(crate) fn check_hotplug(directory: &Path) -> Result<(), Error> {
    let operations = read_operations(&extract(directory)?)?;
    let found: Vec<&str> = operations
        .iter()
        .filter_map(|operation| operation.strip_prefix("NOVA scheda-"))
        .collect();
    const ALLOWED: [&str; 2] = ["in-attesa sistema riuscita", "autorizzata ada riuscita"];
    let mut expected = vec![
        "in-attesa sistema riuscita",
        "autorizzata ada vietata",
        "autorizzata ada vietata",
        "autorizzata ada fallita",
        "autorizzata ada vietata",
        "rifiutata ada riuscita",
        "autorizzata ada riuscita",
    ];
    // Rete due volte, disco e controller USB due volte. L'ultima scheda viene tolta senza una decisione.
    expected.extend([ALLOWED; 5].as_flattened());
    expected.push("in-attesa sistema riuscita");
    if found != expected {
        return Err(format!("operazioni inattese: {found:#?}").into());
    }
    Ok(())
}

/// Dopo la revoca l'elenco è vuoto, e il registro dice chi ha deciso che cosa.
pub(crate) fn check_cards_page(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let list = String::from_utf8(read_file(&volume, "/schede/autorizzate.txt")?)?;
    let registry = nova_device_access::Registry::parse(&list);
    if registry.is_none_or(|registry| !registry.entries().is_empty()) {
        return Err(format!("schede ricordate inattese: {list}").into());
    }
    let operations = read_operations(&volume)?;
    let found: Vec<&str> = operations
        .iter()
        .filter_map(|operation| operation.strip_prefix("NOVA scheda-"))
        .collect();
    let expected = [
        "in-attesa sistema riuscita",
        "autorizzata mario riuscita",
        "riconosciuta sistema riuscita",
        "revocata mario riuscita",
        // Il disco.
        "in-attesa sistema riuscita",
        "autorizzata mario riuscita",
        // Con l'altro utente nessuno decide.
        "in-attesa sistema riuscita",
    ];
    if found != expected {
        return Err(format!("operazioni inattese: {found:?}").into());
    }
    Ok(())
}

/// Nell'elenco resta solo la scheda di rete, e il registro contiene ogni decisione.
pub(crate) fn check_known_cards(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let list = String::from_utf8(read_file(&volume, "/schede/autorizzate.txt")?)?;
    let registry = nova_device_access::Registry::parse(&list);
    let registry = registry.ok_or("elenco delle schede non valido")?;
    let serials: Vec<u64> = registry
        .entries()
        .iter()
        .map(|known| known.serial)
        .collect();
    if serials != [0x5254_00ff_ff4e_4f56] {
        return Err(format!("schede ricordate inattese: {list}").into());
    }
    let operations = read_operations(&volume)?;
    let found: Vec<&str> = operations
        .iter()
        .filter_map(|operation| operation.strip_prefix("NOVA scheda-"))
        .collect();
    let expected = [
        "riconosciuta sistema riuscita",
        "revocata ada fallita",
        "autorizzata ada fallita",
        "revocata ada fallita",
        // Una scheda che non è collegata.
        "revocata ada vietata",
        "revocata ada riuscita",
        "revocata ada fallita",
        "revocata ada fallita",
        "revocata ada vietata",
        "revocata ada riuscita",
        "autorizzata ada riuscita",
        "riconosciuta sistema riuscita",
        "in-attesa sistema riuscita",
        "rifiutata ada riuscita",
        // Il disco, due volte.
        "in-attesa sistema riuscita",
        "autorizzata ada riuscita",
        "revocata ada riuscita",
        "autorizzata ada riuscita",
        "revocata ada riuscita",
        "fermata ada riuscita",
        // Il controller USB.
        "in-attesa sistema riuscita",
        "autorizzata ada riuscita",
        "revocata ada riuscita",
    ];
    if found != expected {
        return Err(format!("operazioni inattese: {found:#?}").into());
    }
    Ok(())
}
