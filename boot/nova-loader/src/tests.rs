extern crate std;
use std::collections::BTreeMap;
use std::format;
use std::string::String;
use std::vec::Vec;

use nova_boot_protocol::{RawBootInfo, RegionKind};

use super::*;

#[test]
fn configurations_are_read_line_by_line() {
    let text = "# commento\n\nkernel = /nova/kernel.elf\r\nparametri = prova=memoria volume=1-2\n\
                schermo = 1280x800\nmodulo = sistema /nova/sistema.elf\nmodulo = b /b\n";
    let config = Config::parse(text).unwrap();
    assert_eq!(config.kernel, "/nova/kernel.elf");
    assert_eq!(config.command_line, "prova=memoria volume=1-2");
    assert_eq!(config.screen, Some((1280, 800)));
    assert!(!config.is_fixed);
    let modules: Vec<_> = config.modules().collect();
    assert_eq!(modules, [("sistema", "/nova/sistema.elf"), ("b", "/b")]);
    assert!(
        Config::parse("kernel = /k\nposizione = fissa")
            .unwrap()
            .is_fixed
    );
}

#[test]
fn wrong_lines_are_reported() {
    let line = |text: &str| {
        Config::parse(&format!("kernel = /k\n{text}"))
            .unwrap_err()
            .0
    };
    let long = "a".repeat(257);
    for text in [
        "altro = 1",
        "senza uguale",
        "kernel = /due",
        "schermo = 1280",
        "schermo = 1280x-1",
        "posizione = a caso",
        "modulo = nome",
        "modulo = nome percorso",
        "modulo = nome /con spazio",
        "modulo = nome /..\\file",
        &format!("modulo = {long} /a"),
        &format!("parametri = {long}"),
        "parametri = è",
    ] {
        assert_eq!(line(text), 2, "{text}");
    }
    assert_eq!(line(&"modulo = a /a\n".repeat(17)), 18);
    assert_eq!(Config::parse(""), Err(ConfigError(1)));
    assert_eq!(Config::parse("parametri = a"), Err(ConfigError(2)));
}

#[test]
fn dates_become_seconds() {
    let date = |year, month, day| Date {
        year,
        month,
        day,
        hour: 0,
        minute: 0,
        second: 0,
        to_universal: 0,
    };
    for (date, expected) in [
        (date(1970, 1, 1), 0),
        (date(2000, 2, 29), 951_782_400),
        (date(2000, 3, 1), 951_868_800),
        (date(2026, 12, 27), 1_798_329_600),
        (date(2100, 3, 1), 4_107_542_400),
    ] {
        assert_eq!(seconds(date), expected, "{date:?}");
    }
    let summer = Date {
        hour: 1,
        minute: 30,
        second: 5,
        to_universal: -120,
        ..date(2026, 7, 1)
    };
    assert_eq!(seconds(summer), seconds(date(2026, 7, 1)) - 1795);
}

#[test]
fn positions_stay_inside_their_limits() {
    for number in [0, 1, u64::MAX, 0x1234_5678_9abc_def0] {
        let place = Placement::random(number);
        assert!(place.kernel >= LINKED_BASE && place.kernel < LINKED_BASE + (1 << 30));
        assert!(place.kernel.is_multiple_of(PAGE_SIZE));
        assert!(place.direct_map.is_multiple_of(1 << 30));
        assert!(place.direct_map < LOWEST_MAP + (64 << 40));
    }
    assert_eq!(Placement::random(0), Placement::FIXED);
    assert_ne!(Placement::random(1), Placement::random(1 << 32));
}

const RAM: u32 = 7;

fn descriptor(kind: u32, start: u64, pages: u64) -> Descriptor {
    Descriptor { kind, start, pages }
}

#[test]
fn memory_is_sorted_and_joined() {
    let mut info = RawBootInfo::empty();
    info.framebuffer.physical_base = 0x8000_0000;
    info.framebuffer.pitch = 5120;
    info.framebuffer.height = 800;
    let descriptors = [
        descriptor(KERNEL_MEMORY, 0x20_0000, 16),
        descriptor(RAM, 0x10_0000, 0x100),
        descriptor(3, 0x21_0000, 1),
        descriptor(4, 0x21_1000, 2),
        descriptor(RAM, 0, 0xa0),
        descriptor(11, 0x7000_0000, 0x2_0000),
        descriptor(9, 0x30_0000, 1),
        descriptor(RAM, 0x9000_0000, 0),
    ];
    add_regions(&mut info, descriptors.into_iter());
    let regions: Vec<_> = info.regions[..info.region_count as usize]
        .iter()
        .map(|region| (region.base, region.length, region.kind))
        .collect();
    assert_eq!(
        regions,
        [
            (0, 0xa_0000, RegionKind::Usable as u32),
            (0x10_0000, 0x10_0000, RegionKind::Usable as u32),
            (0x20_0000, 0x1_0000, RegionKind::KernelAndModules as u32),
            (0x21_0000, 0x3000, RegionKind::LoaderReclaimable as u32),
            (0x30_0000, 0x1000, RegionKind::AcpiReclaimable as u32),
            (0x7000_0000, 0x2000_0000, RegionKind::Reserved as u32),
            (0x8000_0000, 5120 * 800, RegionKind::Framebuffer as u32),
        ]
    );
    info.direct_map_offset = Placement::FIXED.direct_map;
    info.kernel_physical_base = 0x20_0000;
    info.kernel_virtual_base = Placement::FIXED.kernel;
    info.kernel_size = 0x1_0000;
    assert!(info.validate().is_ok());
}

#[test]
fn too_many_regions_are_counted() {
    let mut info = RawBootInfo::empty();
    // Una pagina ogni due: nessuna si può unire.
    let descriptors = (0..300).map(|index| descriptor(RAM, index * 2 * PAGE_SIZE, 1));
    add_regions(&mut info, descriptors);
    assert_eq!(info.region_count, 300);
    assert_eq!(info.regions[255].base, 510 * PAGE_SIZE);
}

/// Tabelle in memoria ordinaria, con un numero limitato di pagine.
struct Fake {
    tables: BTreeMap<u64, Vec<u64>>,
    left: u64,
}

const FIRMWARE: u64 = 0x5000;

impl Fake {
    fn new(left: u64) -> Self {
        let tables = BTreeMap::from([(FIRMWARE, (0..512).collect())]);
        Self { tables, left }
    }
}

impl Pages for Fake {
    fn allocate(&mut self) -> Option<u64> {
        self.left = self.left.checked_sub(1)?;
        let page = 0x10_0000 + self.left * PAGE_SIZE;
        self.tables.insert(page, std::vec![0; 512]);
        Some(page)
    }

    fn read(&self, page: u64, entry: u64) -> u64 {
        self.tables[&page][entry as usize]
    }

    fn write(&mut self, page: u64, entry: u64, value: u64) {
        self.tables.get_mut(&page).unwrap()[entry as usize] = value;
    }
}

/// Indirizzo fisico e permessi, come li troverebbe il processore.
fn translate(tables: &Tables<Fake>, address: u64) -> Option<(u64, String)> {
    let mut page = tables.root();
    for shift in [39, 30, 21, 12] {
        let entry = tables.pages().read(page, address >> shift & 511);
        if entry & 1 == 0 {
            return None;
        }
        page = entry & 0x000f_ffff_ffff_f000;
        if shift == 12 || entry & 1 << 7 != 0 {
            let flag = |bit: u32, text| if entry >> bit & 1 != 0 { text } else { "" };
            let flags = [flag(1, "w"), flag(4, "d"), flag(63, "n")].concat();
            return Some((page + (address & ((1 << shift) - 1)), flags));
        }
    }
    None
}

#[test]
fn pages_reach_the_right_memory() {
    const MAP: u64 = Placement::FIXED.direct_map;
    let mut tables = Tables::new(Fake::new(20), FIRMWARE).unwrap();
    let data = Access {
        write: true,
        ..Access::default()
    };
    let code = Access {
        execute: true,
        ..Access::default()
    };
    // Da un punto qualsiasi, attraverso una pagina grande, fino a metà di un'altra.
    tables
        .map(MAP + 0x1f_f000, 0x1f_f000, 0x30_1000, data)
        .unwrap();
    tables.map(LINKED_BASE, 0x1234_5000, 0x2000, code).unwrap();
    let at = |address| translate(&tables, address);
    for physical in [0x1f_f123, 0x20_0000, 0x3f_ffff, 0x40_0000, 0x4f_ffff] {
        assert_eq!(at(MAP + physical), Some((physical, "wn".into())));
    }
    assert_eq!(at(MAP + 0x1f_efff), None);
    assert_eq!(at(MAP + 0x50_0000), None);
    assert_eq!(at(LINKED_BASE + 0x1fff), Some((0x1234_6fff, String::new())));
    assert_eq!(at(LINKED_BASE + 0x2000), None);

    // La metà inferiore è quella del firmware.
    let root = tables.root();
    assert_eq!(tables.pages().read(root, 255), 255);

    // Una pagina già presente conserva i propri permessi.
    let device = Access {
        is_device: true,
        ..data
    };
    tables
        .map(MAP + 0x20_1000, 0x20_1000, 0x3f_f000, device)
        .unwrap();
    assert_eq!(translate(&tables, MAP + 0x20_1000).unwrap().1, "wn");
    assert_eq!(translate(&tables, MAP + 0x40_0000).unwrap().1, "wn");
    assert_eq!(translate(&tables, MAP + 0x50_0000).unwrap().1, "wdn");
}

#[test]
fn impossible_mappings_are_refused() {
    let map = |address, physical, length| {
        let mut tables = Tables::new(Fake::new(20), FIRMWARE).unwrap();
        tables.map(address, physical, length, Access::default())
    };
    const MAP: u64 = Placement::FIXED.direct_map;
    for (address, physical, length) in [
        (MAP + 1, 0, PAGE_SIZE),
        (MAP, 1, PAGE_SIZE),
        (MAP, 0, 1),
        (0, 0, PAGE_SIZE),
        (u64::MAX - 0xfff, 0, 2 * PAGE_SIZE),
        (MAP, 1 << 52, PAGE_SIZE),
    ] {
        assert_eq!(map(address, physical, length), Err(TableError::Address));
    }
    assert!(Tables::new(Fake::new(0), FIRMWARE).is_err());
    let mut tables = Tables::new(Fake::new(3), FIRMWARE).unwrap();
    let result = tables.map(MAP, 0, PAGE_SIZE, Access::default());
    assert_eq!(result, Err(TableError::Memory));
}
