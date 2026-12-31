//! Chiavetta con NOVA OS già installato, come file da copiare. Non scrive mai su un dispositivo.
//!
//! La chiavetta si prepara con lo stesso programma dell'installazione, `boot/nova-installer`.

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Instant;

use nova_filesystem::Disk;
use nova_install_plan::{Mode, Plan, Role, Sizes};
use nova_package::PublicKey;
use nova_partition::{Guid, Partition, SECTOR};
use nova_system_image::Processor;

use crate::architecture::Architecture;
use crate::check::{POLL_INTERVAL, wait_for};
use crate::cli::UsbOptions;
use crate::desktop::{self, Script};
use crate::installation::{Release, create_empty, open};
use crate::interaction::User;
use crate::screen::{Place, save};
use crate::{Error, disk, image, limine, linux, scenario, std_library, usb, volume};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
/// Una chiavetta da 8 GB contiene poco più di 7 GiB.
pub(crate) const DEFAULT_GIB: u64 = 7;
pub(crate) const MIN_GIB: u64 = 4;
pub(crate) const MAX_GIB: u64 = 1024;
/// Spazio per gli aggiornamenti di ogni versione: molto più di quanto serva oggi, meno di un computer.
const BOOT: u64 = 256 * MIB;
const SYSTEM: u64 = GIB;
/// Spazio libero nel volume del sistema, che non cambia dopo la creazione.
const MARGIN: u64 = 16 * MIB;

/// Primo utente della prova.
const NAME: &str = "mario";
const PASSWORD: &str = "lampadina";

/// Zone di colore uniforme della barra e del menu dell'utente, nel tema predefinito.
const BAR: ((u32, u32), [u8; 3]) = ((600, 20), [201, 217, 251]);
const MENU: ((u32, u32), [u8; 3]) = ((1150, 261), [234, 237, 253]);

/// Dispositivi di un computer comune, tutti sullo stesso controller USB.
pub(crate) const DEVICES: [(&str, &str); 3] = [
    usb::SYSTEM,
    ("tastiera", "usb-kbd"),
    // Con una posizione assoluta la finestra di QEMU non deve catturare il mouse.
    ("tavoletta", "usb-tablet"),
];

/// Posizioni sul bus PCI, ognuna con otto dispositivi, dei componenti che un portatile vero presenta e nessun driver
/// usa. Vengono prima di rete, audio e USB, che non devono restare fuori dal gestore dei dispositivi.
pub(crate) const UNUSED: [u8; 3] = [2, 3, 4];

/// Crea la chiavetta e indica come usarla.
pub(crate) fn run(options: &UsbOptions) -> Result<(), Error> {
    if options.output.exists() {
        return Err(format!(
            "{} esiste già: indica un altro nome o eliminalo",
            options.output.display()
        )
        .into());
    }
    let boot_image = image::create(&scenario::PORTABLE)?;
    let work = boot_image.with_extension("preparazione");
    recreate(&work)?;
    // Un file preparato solo in parte non deve sembrare pronto.
    let mut partial = options.output.clone().into_os_string();
    partial.push(".parziale");
    let partial = PathBuf::from(partial);
    create(&partial, options.gib, &work, &boot_image, Content::Complete)?;
    fs::rename(&partial, &options.output)?;
    fs::remove_dir_all(&work)?;
    println!(
        "Chiavetta creata: {}. Per copiarla su una vera, che perderà il suo contenuto, vedi \
         docs/boot/avvio-da-chiavetta.md",
        options.output.display()
    );
    Ok(())
}

pub(crate) fn recreate(directory: &Path) -> Result<(), Error> {
    if directory.exists() {
        fs::remove_dir_all(directory)?;
    }
    Ok(fs::create_dir_all(directory)?)
}

/// Che cosa mettere nella chiavetta.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Content {
    /// Il solo sistema, come lo prova `portatile`.
    System,
    /// Anche ciò che serve ai programmi per Linux e, se questo computer lo ha preparato, NOVA Browser.
    Complete,
}

/// `work` è una cartella vuota, da eliminare alla fine.
pub(crate) fn create(
    output: &Path,
    gib: u64,
    work: &Path,
    boot_image: &Path,
    content: Content,
) -> Result<(), Error> {
    if content == Content::Complete {
        // Anche senza il browser: serve alle applicazioni per Linux di RustyStore.
        volume::add_translator(work, &linux::translator(Architecture::X86_64)?)?;
    }
    let (system_volume, data) = system_volume(work, &volume::system_key().public())?;
    let boot = work.join("avvio.img");
    image::seal(boot_image, &system_volume, &boot)?;
    let release = Release::build(
        (&boot, &image::selector_path(boot_image)),
        &system_volume,
        &data,
        Processor::X86_64,
    )?;

    let sector = SECTOR as u64;
    let mut disk = create_empty(output, gib * GIB / sector)?;
    let sizes = Sizes {
        boot: BOOT / sector,
        system: SYSTEM / sector,
        data: GIB / sector,
    };
    let sectors = disk.sectors();
    let found = nova_install_plan::inspect(sectors, |sector, target| disk.read(sector, target))
        .map_err(|_| "file non letto")?;
    // Due chiavette nello stesso computer non devono confondersi.
    let mut source = File::open("/dev/urandom")?;
    // Il piano rifiuta gli identificatori nulli e quelli ripetuti.
    let id = || random_id(&mut source).unwrap_or(Guid::new(0));
    let plan = Plan::new(found, Mode::WholeDisk, &sizes, id)
        .map_err(|refusal| format!("piano rifiutato: {refusal:?}"))?;
    release.install(&mut disk, &plan, false)?;
    if content == Content::Complete
        && volume::add_browser(work, &std_library::programs(Architecture::X86_64)?)?
    {
        // È già nel volume del sistema.
        fs::remove_dir_all(data.join("programmi/compatibilita"))?;
        let mut partitions = plan.partitions();
        let found = partitions.find(|(role, _)| *role == Role::Data);
        let (_, partition) = found.ok_or("volume dei dati assente")?;
        fill(output, partition, &data, &work.join("dati.img"))?;
    }
    let output_dir = boot_image.parent().ok_or("percorso non valido")?;
    limine::add_old_start(output_dir, output)
}

/// Sostituisce il volume dei dati, dove l'installazione crea solo cartelle, con uno che contiene anche `files`.
fn fill(output: &Path, partition: Partition, files: &Path, volume: &Path) -> Result<(), Error> {
    let sector = SECTOR as u64;
    let size = partition.sectors * sector;
    volume::format(files, volume, size)?;
    volume::check_filesystem(volume)?;
    let source = File::open(volume)?;
    let target = File::options().read(true).write(true).open(output)?;
    copy(&source, &target, partition.first * sector, size)
}

/// Copia `size` byte a partire da `start`, senza scrivere dove il contenuto è già uguale: i due file sono quasi vuoti.
fn copy(source: &File, target: &File, start: u64, size: u64) -> Result<(), Error> {
    let mut new = vec![0; MIB as usize];
    let mut old = new.clone();
    for position in (0..size).step_by(new.len()) {
        let length = (size - position).min(MIB) as usize;
        source.read_exact_at(&mut new[..length], position)?;
        target.read_exact_at(&mut old[..length], start + position)?;
        if new[..length] != old[..length] {
            target.write_all_at(&new[..length], start + position)?;
        }
    }
    Ok(())
}

/// Crea in `work`, che deve essere vuota, il volume di un sistema che accetta solo versioni firmate da `key`.
/// Restituisce anche la cartella dei dati iniziali.
pub(crate) fn system_volume(work: &Path, key: &PublicKey) -> Result<(PathBuf, PathBuf), Error> {
    let [system, data] = volume::separate_real(
        work,
        &std_library::programs(Architecture::X86_64)?,
        Architecture::X86_64,
    )?;
    fs::write(system.join("aggiornamenti/chiave.txt"), key.to_string())?;
    let volume = work.join("sistema.img");
    // Il filesystem ha bisogno di spazio anche per sé.
    let content = size(&system)?;
    let volume_size = (content + content / 8 + MARGIN).next_multiple_of(MIB);
    volume::format_sealed(&system, &volume, volume_size)?;
    Ok((volume, data))
}

/// Identificatore casuale, versione 4 della RFC 9562.
fn random_id(source: &mut File) -> Result<Guid, Error> {
    let mut bytes = [0; 16];
    source.read_exact(&mut bytes)?;
    let number = u128::from_be_bytes(bytes);
    let fixed = 0xf << 76 | 0b11 << 62;
    Ok(Guid::new(number & !fixed | 4 << 76 | 0b10 << 62))
}

/// Byte occupati dai file di una cartella, in blocchi interi.
fn size(folder: &Path) -> Result<u64, Error> {
    let mut total = 0;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        total += if entry.file_type()?.is_dir() {
            size(&entry.path())?
        } else {
            entry.metadata()?.len().next_multiple_of(4096)
        };
    }
    Ok(total)
}

/// Crea la chiavetta di una macchina virtuale.
pub(crate) fn prepare(
    directory: &Path,
    boot_image: &Path,
    gib: u64,
    content: Content,
) -> Result<(), Error> {
    let work = directory.join("preparazione");
    recreate(&work)?;
    create(&disk::path(directory, 0), gib, &work, boot_image, content)?;
    Ok(fs::remove_dir_all(work)?)
}

/// Una chiavetta vera è più grande dell'immagine: la seconda copia della tabella non è alla fine.
pub(crate) fn enlarge(directory: &Path) -> Result<(), Error> {
    let file = File::options().write(true).open(disk::path(directory, 0))?;
    let length = file.metadata()?.len();
    file.set_len(length + 100 * MIB + 3 * SECTOR as u64)?;
    desktop::prepare(directory, Script::Login)
}

/// Crea il primo utente, entra e spegne.
pub(crate) fn use_it(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Servizio grafico pronto", end)?;
    let mut user = User::connect("portatile", directory, log, end)?;
    user.use_usb();
    desktop::see_welcome(&mut user, directory)?;
    for text in [NAME, PASSWORD, PASSWORD] {
        for key in text.chars() {
            user.keys(&[&key.to_string()])?;
        }
        user.keys(&["ret"])?;
    }
    wait_for(log, "Suono sessione.accesso: ", end)?;
    see_color(&mut user, "scrivania", BAR)?;
    // La voce è nel volume di sistema: senza i suoi dati il lettore non partirebbe.
    user.keys(&["ctrl", "meta_l", "ret"])?;
    wait_for(log, "Servizio lettore pronto", end)?;
    user.tap(1240, 16)?;
    see_color(&mut user, "menu", MENU)?;
    user.tap(1017, 261)
}

/// Attende che una zona dello schermo abbia il colore indicato, e conserva la schermata.
fn see_color(
    user: &mut User<'_>,
    name: &str,
    (corner, [red, green, blue]): ((u32, u32), [u8; 3]),
) -> Result<(), Error> {
    let place = Place {
        corner,
        size: (4, 4),
    };
    let expected = [[red, green, blue, u8::MAX]; 16];
    let end = user.limit();
    loop {
        let found = user.photo()?;
        let result = found.compare_part(&place, 0, &expected);
        if result.is_ok() || Instant::now() >= end {
            save(&found, &user.output(name))?;
            return result.map_err(|error| format!("schermata \"{name}\": {error}").into());
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Controlla ciò che resta sulla chiavetta spenta.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    let path = disk::path(directory, 0);
    let mut disk = open(&path)?;
    let table = nova_partition::read(disk.sectors(), |sector, target| disk.read(sector, target))
        .map_err(|error| format!("tabella delle partizioni non letta: {error:?}"))?;
    let partitions: Vec<_> = table.partitions.into_iter().flatten().collect();
    let data = partitions.last().ok_or("partizioni mancanti")?;
    // Gli strumenti di ext4 leggono anche un volume dentro un altro file.
    let mut volume = path.into_os_string();
    volume.push(format!("?offset={}", data.first * SECTOR as u64));
    let volume = PathBuf::from(volume);
    volume::check_filesystem(&volume)?;
    let operations = volume::read_operations(&volume)?;
    let expected = [
        "NOVA sistema-avviato sistema",
        "identita account-creato mario",
        "NOVA sessione-avviata mario",
        "NOVA sessione-terminata mario",
    ]
    .map(|operation| format!("{operation} riuscita"));
    if operations != expected {
        return Err(format!("operazioni inattese: {operations:#?}").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copied_volume_replaces_what_was_there() {
        let folder = std::env::temp_dir().join(format!("nova-chiavetta-{}", std::process::id()));
        recreate(&folder).unwrap();
        let [source, target] = ["nuovo", "vecchio"].map(|name| folder.join(name));
        let size = MIB as usize + 4096;
        let mut new = vec![0; size];
        new[size - 1] = 7;
        fs::write(&source, &new).unwrap();
        // Prima e dopo il volume ci sono altri dati, che non devono cambiare.
        fs::write(&target, vec![1; size + 1024]).unwrap();

        let source = File::open(source).unwrap();
        let file = File::options()
            .read(true)
            .write(true)
            .open(&target)
            .unwrap();
        copy(&source, &file, 512, size as u64).unwrap();

        let found = fs::read(&target).unwrap();
        fs::remove_dir_all(folder).unwrap();
        assert!(
            found[..512]
                .iter()
                .chain(&found[512 + size..])
                .all(|byte| *byte == 1)
        );
        assert!(found[512..512 + size] == new[..]);
    }
}
