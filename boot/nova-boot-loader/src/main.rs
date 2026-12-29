//! Caricatore di NOVA OS, avviato dal firmware o da `nova-boot-selector`.
//!
//! Legge `\nova\avvio.conf` dal proprio volume, porta in memoria il kernel e i suoi moduli, chiude i
//! servizi del firmware e passa il controllo al kernel con la struttura di `nova-boot-protocol`. Le regole
//! sono in `boot/nova-loader`. Un errore termina il programma prima che qualcosa sia cambiato: chi lo ha
//! avviato può provare un'altra versione.

#![no_main]
#![no_std]

mod files;
mod handover;
mod screen;

use core::arch::x86_64::{__cpuid, _rdrand64_step, _rdtsc};
use core::fmt;

use nova_boot_protocol::{MAX_MODULE_NAME, RawBootInfo, RawModule, secure_boot};
use nova_elf::Program;
use nova_loader::{Config, Date, LINKED_BASE, Placement};
use uefi::boot;
use uefi::prelude::entry;
use uefi::proto::media::partition::PartitionInfo;
use uefi::table::cfg::ConfigTableEntry;
use uefi::{Status, println, runtime, system};

use crate::files::{Memory, Volume};

const CONFIG: &str = "/nova/avvio.conf";

/// Motivo per cui il sistema non si può avviare, con il file che lo causa.
struct Failure<'a> {
    file: &'a str,
    reason: &'static str,
    status: Status,
}

impl<'a> Failure<'a> {
    fn new(file: &'a str, reason: &'static str) -> Self {
        Self {
            file,
            reason,
            status: Status::LOAD_ERROR,
        }
    }
}

impl fmt::Display for Failure<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}: {} ({})",
            self.file, self.reason, self.status
        )
    }
}

#[entry]
fn main() -> Status {
    // Niente lettere accentate: la console del firmware può non mostrarle.
    let config = match read_config() {
        Ok(config) => config,
        Err(error) => return report(&error),
    };
    match start(config) {
        Ok(never) => match never {},
        Err(error) => report(&error),
    }
}

fn report(error: &Failure<'_>) -> Status {
    println!("NOVA OS: avvio impossibile, {error}");
    error.status
}

fn read_config() -> Result<&'static str, Failure<'static>> {
    let bytes = Volume::open()
        .and_then(|mut volume| volume.read(CONFIG, Memory::Loader))
        .map_err(|status| Failure {
            status,
            ..Failure::new(CONFIG, "file non leggibile")
        })?;
    str::from_utf8(bytes).map_err(|_| Failure::new(CONFIG, "testo non valido"))
}

enum Never {}

fn start(text: &'static str) -> Result<Never, Failure<'static>> {
    let config = Config::parse(text).map_err(|error| {
        println!("NOVA OS: riga {} non valida", error.0);
        Failure::new(CONFIG, "configurazione non valida")
    })?;
    if !handover::is_supported() {
        return Err(Failure::new(config.kernel, "processore non supportato"));
    }
    let unreadable = |file| {
        move |status| Failure {
            status,
            ..Failure::new(file, "file non leggibile")
        }
    };
    let mut volume = Volume::open().map_err(unreadable(CONFIG))?;

    let placement = if config.is_fixed {
        Placement::FIXED
    } else {
        Placement::random(random())
    };
    let mut info = RawBootInfo::empty();
    info.direct_map_offset = placement.direct_map;
    info.kernel_virtual_base = placement.kernel;

    let kernel = volume
        .read(config.kernel, Memory::Loader)
        .map_err(unreadable(config.kernel))?;
    let kernel = Program::parse_linked_at(kernel, LINKED_BASE)
        .map_err(|_| Failure::new(config.kernel, "kernel non valido"))?;
    let image =
        files::allocate(kernel.size as usize, Memory::Kernel).map_err(unreadable(config.kernel))?;
    if !nova_loader::load(&kernel, image, placement.kernel) {
        return Err(Failure::new(config.kernel, "kernel non valido"));
    }
    info.kernel_physical_base = image.as_ptr().addr() as u64;
    info.kernel_size = kernel.size;

    for ((name, path), module) in config.modules().zip(&mut info.modules) {
        let file = volume
            .read(path, Memory::Kernel)
            .map_err(unreadable(path))?;
        *module = RawModule {
            physical_base: file.as_ptr().addr() as u64,
            length: file.len() as u64,
            name: text_field::<MAX_MODULE_NAME>(name),
        };
        info.module_count += 1;
    }
    drop(volume);

    info.command_line = text_field(config.command_line);
    info.command_line_length = config.command_line.len() as u32;
    info.rsdp_physical = acpi_root();
    info.secure_boot = secure_boot::number(secure_boot());
    info.date = date();
    info.boot_partition = partition().unwrap_or_default();
    info.framebuffer = screen::prepare(config.screen).unwrap_or_default();
    match handover::start(info, &kernel) {
        Ok(never) => Ok(never),
        Err(reason) => Err(Failure::new(config.kernel, reason)),
    }
}

/// Testo seguito da zeri. La configurazione ne ha già controllato la lunghezza.
fn text_field<const N: usize>(text: &str) -> [u8; N] {
    let mut field = [0; N];
    for (target, byte) in field.iter_mut().zip(text.bytes()) {
        *target = byte;
    }
    field
}

/// Numero imprevedibile per chi non controlla il computer. Senza un generatore resta solo il contatore del
/// processore, che varia poco.
fn random() -> u64 {
    const GENERATOR: u32 = 1 << 30;
    // SAFETY: il contatore esiste in ogni processore a 64 bit.
    let mut number = unsafe { _rdtsc() }.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    if __cpuid(1).ecx & GENERATOR != 0 {
        let mut value = 0;
        // Il generatore può non avere subito un numero pronto.
        for _ in 0..10 {
            // SAFETY: il processore dichiara di avere l'istruzione.
            if unsafe { _rdrand64_step(&mut value) } == 1 {
                number ^= value;
                break;
            }
        }
    }
    number
}

/// Indirizzo della tabella ACPI principale, di preferenza nella versione più recente. Zero se manca.
fn acpi_root() -> u64 {
    system::with_config_table(|tables| {
        [ConfigTableEntry::ACPI2_GUID, ConfigTableEntry::ACPI_GUID]
            .into_iter()
            .find_map(|kind| tables.iter().find(|table| table.guid == kind))
            .map_or(0, |table| table.address.addr() as u64)
    })
}

/// Ciò che il programma di scelta ha letto nelle variabili del firmware. Assente se non è passato da lì.
fn secure_boot() -> Option<bool> {
    let table = system::with_config_table(|tables| {
        let mut tables = tables.iter();
        let table = tables.find(|table| table.guid.to_bytes() == secure_boot::TABLE);
        table.map(|table| table.address.cast::<[u8; secure_boot::LENGTH]>())
    })?;
    if table.is_null() {
        return None;
    }
    // SAFETY: con questo identificatore solo `nova-boot-selector` lascia una tabella, lunga `LENGTH` byte e mai liberata.
    secure_boot::decode(&unsafe { table.read_unaligned() })
}

/// Secondi dal 1970, zero se l'orologio non risponde.
fn date() -> i64 {
    runtime::get_time().map_or(0, |time| {
        nova_loader::seconds(Date {
            year: time.year(),
            month: time.month(),
            day: time.day(),
            hour: time.hour(),
            minute: time.minute(),
            second: time.second(),
            to_universal: time.time_zone().unwrap_or(0),
        })
    })
}

/// Identificatore della partizione di questo programma, se ne ha uno.
fn partition() -> Option<[u8; 16]> {
    let info = boot::open_protocol_exclusive::<PartitionInfo>(files::device()?).ok()?;
    let entry = info.gpt_partition_entry()?;
    let id = entry.unique_partition_guid;
    Some(id.to_bytes())
}
