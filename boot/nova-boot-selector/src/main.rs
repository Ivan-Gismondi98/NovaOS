//! Primo programma di NOVA OS avviato dal firmware: sceglie quale delle due versioni installate avviare.
//!
//! Legge lo stato dal disco da cui è partito, conta il tentativo se la versione è in prova e avvia il
//! loader di quella versione. Lascia al kernel lo stato di Secure Boot, vedere [`secure_boot`]. Le regole sono in `boot/nova-boot-slots`.

#![no_main]
#![no_std]

mod secure_boot;

use core::mem::MaybeUninit;

use nova_boot_slots::{STATE_PARTITION, Sector, Slot, State, Status};
use nova_partition::{Guid, SECTOR};
use uefi::Status as Code;
use uefi::boot::{self, LoadImageSource, ScopedProtocol, SearchType};
use uefi::prelude::{Handle, entry};
use uefi::proto::BootPolicy;
use uefi::proto::device_path::build::{DevicePathBuilder, media::FilePath};
use uefi::proto::device_path::{DevicePath, DevicePathNode, DeviceSubType, DeviceType};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::block::BlockIO;
use uefi::proto::media::partition::PartitionInfo;
use uefi::{CStr16, Identify, cstr16, println};

/// Loader di ogni versione. Non è il nome che il firmware cerca da solo.
const LOADER: &CStr16 = cstr16!("\\nova\\avvio.efi");
/// Byte di un percorso del firmware: quelli dei dischi ne occupano meno di 200.
const MAX_PATH: usize = 1024;

#[entry]
fn main() -> Code {
    secure_boot::report();
    // `cargo nova run` cerca queste righe. Niente lettere accentate: la console può non mostrarle.
    let error = match select() {
        Ok(never) => match never {},
        Err(error) => error,
    };
    println!("NOVA OS: nessuna versione avviabile ({error})");
    // Il firmware passa al dispositivo successivo o alla propria interfaccia.
    error
}

enum Never {}

fn select() -> Result<Never, Code> {
    let partitions = Partitions::locate().map_err(|error| error.status())?;
    let handle = partitions.find(|kind, _| kind == STATE_PARTITION);
    let mut disk = StateDisk::open(handle.ok_or(Code::NOT_FOUND)?)?;
    let read = |position, sector: &mut Sector| disk.read(position, sector);
    let saved = State::read(read).map_err(|_| Code::VOLUME_CORRUPTED)?;
    let mut state = saved;
    let mut chosen = state.choose();
    if state != saved {
        let (position, sector) = state.next_copy();
        if disk.write(position, &sector).is_err() {
            // Senza contare i tentativi una versione difettosa si avvierebbe per sempre.
            println!("NOVA OS: stato non scritto, versione in prova ignorata");
            chosen = state.active();
        }
    }
    drop(disk);

    let mut result = start(&partitions, &state, chosen);
    for other in [state.active(), state.active().other()] {
        if other != chosen && state.system(other).status == Status::Confirmed {
            result = start(&partitions, &state, other);
        }
    }
    Err(result)
}

/// Avvia una versione. Se ci riesce non ritorna.
fn start(partitions: &Partitions, state: &State, slot: Slot) -> Code {
    let system = state.system(slot);
    let [major, minor, patch] = system.version;
    println!("NOVA OS: avvio della versione {major}.{minor}.{patch}, posto {slot:?}");
    let result = partitions
        .find(|_, id| id == system.boot)
        .ok_or(Code::NOT_FOUND)
        .and_then(|handle| load(handle).map_err(|error| error.status()));
    let status = match result {
        Ok(()) => Code::LOAD_ERROR,
        Err(status) => status,
    };
    println!("NOVA OS: avvio non riuscito ({status})");
    status
}

fn load(partition: Handle) -> uefi::Result {
    let device = boot::open_protocol_exclusive::<DevicePath>(partition)?;
    let mut buffer = [MaybeUninit::uninit(); MAX_PATH];
    let too_long = |_| uefi::Error::from(Code::BUFFER_TOO_SMALL);
    let mut path = DevicePathBuilder::with_buf(&mut buffer);
    for node in device.node_iter() {
        path = path.push(&node).map_err(too_long)?;
    }
    let file = FilePath { path_name: LOADER };
    let path = path.push(&file).map_err(too_long)?;
    let source = LoadImageSource::FromDevicePath {
        device_path: path.finalize().map_err(too_long)?,
        boot_policy: BootPolicy::ExactMatch,
    };
    let image = boot::load_image(boot::image_handle(), source)?;
    drop(device);
    boot::start_image(image)
}

/// Partizioni del disco da cui è partito questo programma. Quelle degli altri dischi non contano, anche se
/// ne sono una copia.
struct Partitions {
    handles: boot::HandleBuffer,
    /// Partizione di questo programma.
    own: Handle,
}

impl Partitions {
    fn locate() -> uefi::Result<Self> {
        let image = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle())?;
        let own = image.device().ok_or(Code::NOT_FOUND)?;
        let search = SearchType::ByProtocol(&PartitionInfo::GUID);
        let handles = boot::locate_handle_buffer(search)?;
        Ok(Self { handles, own })
    }

    /// Prima partizione con tipo e identificatore accettati da `accept`.
    fn find(&self, accept: impl Fn(Guid, Guid) -> bool) -> Option<Handle> {
        let is_wanted = |handle: Handle| {
            let info = boot::open_protocol_exclusive::<PartitionInfo>(handle).ok()?;
            let entry = info.gpt_partition_entry()?;
            let (kind, id) = (entry.partition_type_guid, entry.unique_partition_guid);
            Some(accept(Guid(kind.0.to_bytes()), Guid(id.to_bytes())))
        };
        let mut handles = self.handles.iter().copied();
        handles.find(|handle| {
            is_wanted(*handle) == Some(true) && is_same_disk(*handle, self.own) == Some(true)
        })
    }
}

/// Confronta i percorsi di due partizioni, esclusa la parte che le distingue.
fn is_same_disk(one: Handle, other: Handle) -> Option<bool> {
    if one == other {
        return Some(true);
    }
    let one = boot::open_protocol_exclusive::<DevicePath>(one).ok()?;
    let other = boot::open_protocol_exclusive::<DevicePath>(other).ok()?;
    Some(disk_nodes(&one).eq(disk_nodes(&other)))
}

fn disk_nodes(path: &DevicePath) -> impl Iterator<Item = &DevicePathNode> {
    let partition = (DeviceType::MEDIA, DeviceSubType::MEDIA_HARD_DRIVE);
    path.node_iter()
        .take_while(move |node| node.full_type() != partition)
}

/// Partizione dello stato. Un disco con settori più grandi non è previsto.
struct StateDisk {
    device: ScopedProtocol<BlockIO>,
    media: u32,
}

impl StateDisk {
    fn open(partition: Handle) -> Result<Self, Code> {
        let device = boot::open_protocol_exclusive::<BlockIO>(partition);
        let device = device.map_err(|error| error.status())?;
        let media = device.media();
        if media.block_size() as usize != SECTOR
            || media.last_block() + 1 < nova_boot_slots::SECTORS
        {
            return Err(Code::UNSUPPORTED);
        }
        let media = media.media_id();
        Ok(Self { device, media })
    }

    fn read(&mut self, position: u64, sector: &mut Sector) -> uefi::Result {
        let mut buffer = Aligned([0; SECTOR]);
        self.device
            .read_blocks(self.media, position, &mut buffer.0)?;
        *sector = buffer.0;
        Ok(())
    }

    fn write(&mut self, position: u64, sector: &Sector) -> uefi::Result {
        let buffer = Aligned(*sector);
        self.device.write_blocks(self.media, position, &buffer.0)?;
        self.device.flush_blocks()
    }
}

/// Allineamento che accontenta ogni dispositivo.
#[repr(align(4096))]
struct Aligned(Sector);
