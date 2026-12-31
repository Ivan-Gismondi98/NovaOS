use super::*;

const MIB: u64 = 1024 * 1024;
const KERNEL: usize = 2;

/// Modifica che rende non valido un dato, con l'errore atteso.
type Case<T, E> = (fn(&mut T), E);

fn region(base: u64, length: u64, kind: RegionKind) -> RawRegion {
    RawRegion {
        base,
        length,
        kind: kind as u32,
        reserved: 0,
    }
}

fn module(physical_base: u64, length: u64, name: &str) -> RawModule {
    let mut module = RawModule {
        physical_base,
        length,
        ..RawModule::default()
    };
    module.name[..name.len()].copy_from_slice(name.as_bytes());
    module
}

/// Dati completi e validi, che ogni test altera in un punto.
fn valid() -> RawBootInfo {
    let mut info = RawBootInfo::empty();
    let regions = [
        region(PAGE_SIZE, MIB - PAGE_SIZE, RegionKind::Usable),
        region(MIB, MIB, RegionKind::LoaderReclaimable),
        region(2 * MIB, MIB, RegionKind::KernelAndModules),
        region(4 * MIB, MIB, RegionKind::Usable),
        // Come in alcuni firmware reali: aree non allineate e sovrapposte, ma non assegnabili.
        region(5 * MIB, 0x1800, RegionKind::AcpiReclaimable),
        region(5 * MIB + 0x1000, 0x1000, RegionKind::Reserved),
        region(128 * MIB, 16 * MIB, RegionKind::Framebuffer),
    ];
    info.regions[..regions.len()].copy_from_slice(&regions);
    info.region_count = regions.len().try_into().unwrap();
    info.direct_map_offset = HIGHER_HALF;
    info.kernel_physical_base = 2 * MIB;
    info.kernel_virtual_base = 0xffff_ffff_8000_0000;
    info.kernel_size = 0x2_0000;
    info.rsdp_physical = 5 * MIB + 0x20;
    info.framebuffer = RawFramebuffer {
        physical_base: 128 * MIB,
        width: 1280,
        height: 800,
        pitch: 1280 * 4,
        bits_per_pixel: 32,
        red: RawColorMask { size: 8, shift: 16 },
        green: RawColorMask { size: 8, shift: 8 },
        blue: RawColorMask { size: 8, shift: 0 },
    };
    info.modules[0] = module(2 * MIB + 0x4_0000, 10, "primo");
    info.modules[1] = module(2 * MIB + 0x4_1000, 10, "secondo");
    info.module_count = 2;
    info.command_line[..4].copy_from_slice(b"a=b ");
    info.command_line_length = 4;
    info
}

fn error(change: impl FnOnce(&mut RawBootInfo)) -> Option<BootError> {
    let mut info = valid();
    change(&mut info);
    info.validate().err()
}

fn map_error(change: impl FnOnce(&mut RawBootInfo)) -> MapError {
    match error(change) {
        Some(BootError::Map(error)) => error,
        other => panic!("atteso un errore della mappa, non {other:?}"),
    }
}

/// Altera i dati e legge una parte facoltativa: il resto deve restare valido.
fn optional<T>(change: impl FnOnce(&mut RawBootInfo), read: impl FnOnce(&BootInfo<'_>) -> T) -> T {
    let mut info = valid();
    change(&mut info);
    read(&info.validate().unwrap())
}

#[test]
fn layout_has_no_hidden_padding() {
    assert_eq!(size_of::<RawRegion>(), 24);
    assert_eq!(size_of::<RawModule>(), 48);
    assert_eq!(size_of::<RawFramebuffer>(), 32);
    assert_eq!(
        size_of::<RawBootInfo>(),
        64 + 16 + 32 + 16 + MAX_REGIONS * 24 + MAX_MODULES * 48 + MAX_COMMAND_LINE
    );
}

#[test]
fn accepts_complete_data() {
    let info = valid();
    let info = info.validate().unwrap();
    assert_eq!(info.memory().iter().count(), 7);
    assert_eq!(info.memory().total(RegionKind::Usable), 2 * MIB - PAGE_SIZE);
    assert_eq!(info.kernel().physical.length(), 0x2_0000);
    assert_eq!(info.framebuffer().unwrap().unwrap().width, 1280);
    assert_eq!(info.rsdp(), Ok(PhysRange::new(5 * MIB + 0x20, 36)));
    assert_eq!(info.command_line(), Ok("a=b "));
    let mut modules = info.modules().ok().unwrap();
    assert_eq!(modules.next().unwrap().name, "primo");
    assert_eq!(modules.next().unwrap().name, "secondo");
    assert!(modules.next().is_none());
}

#[test]
fn the_screen_is_available_even_if_the_rest_is_wrong() {
    let mut info = valid();
    info.regions[0].kind = 99;
    assert!(info.validate().is_err());
    assert_eq!(info.screen().unwrap().height, 800);
    info.framebuffer.pitch = 4;
    assert!(info.screen().is_none());
    let mut info = valid();
    info.direct_map_offset = 0;
    assert!(info.screen().is_none());
    info = valid();
    info.framebuffer.physical_base = 0;
    assert!(info.screen().is_none());
}

#[test]
fn optional_data_can_be_missing() {
    let mut info = valid();
    info.framebuffer = RawFramebuffer::default();
    info.rsdp_physical = 0;
    info.module_count = 0;
    info.command_line_length = 0;
    info.boot_partition = [7; 16];
    let info = info.validate().unwrap();
    assert_eq!(info.framebuffer(), Ok(None));
    assert_eq!(info.rsdp(), Ok(None));
    assert_eq!(info.modules().ok().unwrap().count(), 0);
    assert_eq!(info.command_line(), Ok(""));
}

#[test]
fn an_unknown_protection_is_not_reported() {
    let state = |number| optional(|info| info.secure_boot = number, |info| info.secure_boot());
    assert_eq!([0, 1, 2].map(state), [None, Some(false), Some(true)]);
    for number in [4, u32::MAX] {
        assert_eq!(state(number), None);
    }
}

#[test]
fn without_uefi_there_is_no_secure_boot() {
    let old = secure_boot::WITHOUT_UEFI;
    assert_eq!(secure_boot::from_number(old), Some(false));
    let has_uefi = |number| {
        optional(
            |info| info.secure_boot = number,
            |info| Some(info.has_uefi()),
        )
    };
    assert_eq!(
        [0, 1, 2, old].map(has_uefi),
        [true, true, true, false].map(Some)
    );
}

#[test]
fn implausible_dates_are_ignored() {
    let date = |seconds| optional(|info| info.date = seconds, |info| info.date());
    let now = 1_790_000_000;
    assert_eq!(date(now), Some(Duration::from_secs(now as u64)));
    for seconds in [0, -1, i64::MIN, i64::MAX, 1_000_000_000] {
        assert_eq!(date(seconds), None);
    }
}

#[test]
fn rejects_a_wrong_header() {
    assert_eq!(error(|info| info.magic = 0), Some(BootError::Magic));
    let next = VERSION + 1;
    assert_eq!(
        error(|info| info.version = next),
        Some(BootError::Version(next))
    );
    assert_eq!(
        error(|info| info.size -= 1),
        Some(BootError::Size(info_size() - 1))
    );
}

fn info_size() -> u32 {
    RawBootInfo::empty().size
}

#[test]
fn rejects_invalid_maps() {
    assert_eq!(map_error(|info| info.region_count = 257), MapError::TooMany);
    assert_eq!(
        map_error(|info| info.region_count = 0),
        MapError::NoUsableMemory
    );
    assert_eq!(
        map_error(|info| info.regions[1].kind = 0),
        MapError::UnknownKind(1)
    );
    assert_eq!(
        map_error(|info| info.regions[1].length = 0),
        MapError::Range(1)
    );
    assert_eq!(
        map_error(|info| info.regions[6].length = u64::MAX),
        MapError::Range(6)
    );
    assert_eq!(
        map_error(|info| info.regions[6].base = PHYSICAL_LIMIT),
        MapError::Range(6)
    );
    assert_eq!(
        map_error(|info| info.regions[3].length -= 1),
        MapError::Alignment(3)
    );
    assert_eq!(
        map_error(|info| info.regions.swap(5, 6)),
        MapError::Order(6)
    );
}

#[test]
fn assignable_regions_never_overlap_others() {
    // Un'area assegnabile invade la successiva.
    assert_eq!(
        map_error(|info| info.regions[0].length += PAGE_SIZE),
        MapError::Overlap(1)
    );
    // Un'area riservata invade quella assegnabile che segue.
    assert_eq!(
        map_error(|info| info.regions[KERNEL].length = 3 * MIB),
        MapError::Overlap(3)
    );
    // La sovrapposizione conta anche se in mezzo c'è un'area più corta.
    assert_eq!(
        map_error(|info| {
            info.regions[0] = region(0, 8 * MIB, RegionKind::Reserved);
        }),
        MapError::Overlap(1)
    );
}

#[test]
fn rejects_invalid_addresses() {
    for offset in [0, HIGHER_HALF + 1, u64::MAX - PAGE_SIZE + 1] {
        assert_eq!(
            error(|info| info.direct_map_offset = offset),
            Some(BootError::DirectMap),
            "{offset:#x}"
        );
    }
    let changes: [fn(&mut RawBootInfo); 6] = [
        |info| info.kernel_size = 0,
        |info| info.kernel_size = 2 * MIB,
        |info| info.kernel_physical_base += 1,
        |info| info.kernel_physical_base = 4 * MIB,
        |info| info.kernel_virtual_base = 0x20_0000,
        |info| info.kernel_virtual_base = u64::MAX - PAGE_SIZE + 1,
    ];
    for (index, change) in changes.into_iter().enumerate() {
        assert_eq!(error(change), Some(BootError::Kernel), "caso {index}");
    }
}

#[test]
fn rejects_invalid_framebuffers() {
    use FramebufferError::{Colors, Depth, Geometry, Range};
    let cases: [Case<RawFramebuffer, FramebufferError>; 9] = [
        (|raw| raw.width = 0, Geometry),
        (|raw| raw.height = 0, Geometry),
        (|raw| raw.pitch = 1280 * 4 - 1, Geometry),
        (|raw| raw.bits_per_pixel = 24, Depth(24)),
        (|raw| raw.red.size = 0, Colors),
        (|raw| raw.red.shift = 25, Colors),
        (|raw| raw.red.shift = 255, Colors),
        (|raw| raw.red.shift = 12, Colors),
        // Finirebbe sopra la RAM libera.
        (|raw| raw.physical_base = 4 * MIB, Range),
    ];
    for (index, (change, expected)) in cases.into_iter().enumerate() {
        let result = optional(
            |info| change(&mut info.framebuffer),
            |info| info.framebuffer(),
        );
        assert_eq!(result, Err(expected), "caso {index}");
    }
}

#[test]
fn rsdp_at_the_end_of_its_region_is_shorter() {
    let address = 5 * MIB + 0x1800 - 20;
    assert_eq!(
        optional(|info| info.rsdp_physical = address, |info| info.rsdp()),
        Ok(PhysRange::new(address, 20))
    );
}

#[test]
fn rejects_an_rsdp_outside_firmware_tables() {
    for address in [4 * MIB, 5 * MIB + 0x1800 - 19, 64 * MIB, u64::MAX] {
        assert_eq!(
            optional(|info| info.rsdp_physical = address, |info| info.rsdp()),
            Err(OptionalError::Range),
            "{address:#x}"
        );
    }
}

#[test]
fn rejects_invalid_modules() {
    use OptionalError::{Overlap, Range, Text, TooMany};
    let cases: [Case<RawBootInfo, OptionalError>; 7] = [
        (|info| info.module_count = 17, TooMany),
        (|info| info.modules[1].length = 0, Range),
        (|info| info.modules[1].physical_base += 1, Range),
        (|info| info.modules[1].physical_base = 4 * MIB, Range),
        (|info| info.modules[0].length = PAGE_SIZE + 1, Overlap),
        (
            |info| info.modules[0].physical_base = info.kernel_physical_base,
            Overlap,
        ),
        (|info| info.modules[0].name[0] = 0x1b, Text),
    ];
    for (index, (change, expected)) in cases.into_iter().enumerate() {
        let result = optional(change, |info| info.modules().err());
        assert_eq!(result, Some(expected), "caso {index}");
    }
}

#[test]
fn rejects_an_invalid_command_line() {
    let result = optional(
        |info| info.command_line_length = 257,
        |info| info.command_line().err(),
    );
    assert_eq!(result, Some(OptionalError::TooMany));
    let result = optional(
        |info| info.command_line[1] = b'\n',
        |info| info.command_line().err(),
    );
    assert_eq!(result, Some(OptionalError::Text));
}
