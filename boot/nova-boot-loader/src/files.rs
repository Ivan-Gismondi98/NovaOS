//! Lettura dei file e memoria che li contiene.

use core::slice;

use nova_loader::{KERNEL_MEMORY, PAGE_SIZE};
use uefi::boot::{self, AllocateType, MemoryType};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::file::{Directory, File, FileAttribute, FileMode, RegularFile};
use uefi::{CStr16, Handle, Status};

/// Caratteri di un percorso, compreso lo zero finale.
const MAX_PATH: usize = 256;
/// Alcuni firmware non leggono bene quantità maggiori in una volta.
const PART: usize = 1024 * 1024;

/// Durata di un'area di memoria.
#[derive(Clone, Copy)]
pub(crate) enum Memory {
    /// Il kernel la riusa dopo l'avvio.
    Loader,
    /// Il kernel la conserva.
    Kernel,
}

/// Pagine azzerate, che restano assegnate fino alla fine: se l'avvio non riesce le recupera il firmware quando
/// si riavvia il computer.
pub(crate) fn allocate(length: usize, memory: Memory) -> Result<&'static mut [u8], Status> {
    let kind = match memory {
        Memory::Loader => MemoryType::LOADER_DATA,
        Memory::Kernel => MemoryType(KERNEL_MEMORY),
    };
    let pages = length.div_ceil(PAGE_SIZE as usize).max(1);
    let start = boot::allocate_pages(AllocateType::AnyPages, kind, pages)
        .map_err(|error| error.status())?;
    let size = pages * PAGE_SIZE as usize;
    // SAFETY: il firmware ha appena assegnato queste pagine, che sono accessibili allo stesso indirizzo.
    // Azzerate, sono byte validi, e nessun altro le usa.
    let bytes = unsafe {
        start.write_bytes(0, size);
        slice::from_raw_parts_mut(start.as_ptr(), size)
    };
    bytes.get_mut(..length).ok_or(Status::OUT_OF_RESOURCES)
}

/// Dispositivo da cui è partito questo programma.
pub(crate) fn device() -> Option<Handle> {
    let image = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle()).ok()?;
    image.device()
}

/// Volume da cui è partito questo programma.
pub(crate) struct Volume(Directory);

impl Volume {
    pub(crate) fn open() -> Result<Self, Status> {
        let mut system =
            boot::get_image_file_system(boot::image_handle()).map_err(|error| error.status())?;
        let root = system.open_volume().map_err(|error| error.status())?;
        Ok(Self(root))
    }

    /// Legge un file intero. Il percorso parte dalla radice, con `/` tra le cartelle.
    pub(crate) fn read(&mut self, path: &str, memory: Memory) -> Result<&'static mut [u8], Status> {
        let mut name = [0; MAX_PATH];
        if path.len() >= name.len() || !path.is_ascii() {
            return Err(Status::INVALID_PARAMETER);
        }
        for (target, byte) in name.iter_mut().zip(path.bytes()) {
            *target = u16::from(if byte == b'/' { b'\\' } else { byte });
        }
        let name = CStr16::from_u16_with_nul(&name[..=path.len()])
            .map_err(|_| Status::INVALID_PARAMETER)?;
        let file = self
            .0
            .open(name, FileMode::Read, FileAttribute::empty())
            .map_err(|error| error.status())?;
        let mut file = file.into_regular_file().ok_or(Status::NOT_FOUND)?;
        let length = length(&mut file).map_err(|error| error.status())?;
        let content = allocate(length, memory)?;
        for part in content.chunks_mut(PART) {
            if file.read(part).map_err(|error| error.status())? != part.len() {
                return Err(Status::END_OF_FILE);
            }
        }
        Ok(content)
    }
}

fn length(file: &mut RegularFile) -> uefi::Result<usize> {
    file.set_position(RegularFile::END_OF_FILE)?;
    let length = file.get_position()?;
    file.set_position(0)?;
    usize::try_from(length).map_err(|_| Status::OUT_OF_RESOURCES.into())
}
