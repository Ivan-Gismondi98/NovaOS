//! Tabelle delle partizioni e filesystem. Una prova contiene solo i settori non vuoti di un disco, ciascuno
//! preceduto dalla propria posizione.

use std::cell::RefCell;
use std::collections::HashMap;
use std::convert::Infallible;

use nova_encrypted_volume::{Cost, Header};
use nova_exfat_image::{Blocks, Item, Options};
use nova_fat::FatFileSystem;
use nova_filesystem::Ext4FileSystem;
use nova_ntfs::NtfsFileSystem;
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR, Size, crc32};
use nova_vfs::{Disk, DiskError, FileSystem, Kind, Name, Node, Position};

use sha2::{Digest, Sha256};

use super::Target;

pub(super) const TARGETS: &[Target] = &[
    Target {
        name: "partizioni",
        seeds: || vec![partitions(1), partitions(8)],
        run: read_partitions,
        is_fixed: true,
    },
    Target {
        name: "volume-cifrato",
        seeds: || encrypted().into_iter().collect(),
        run: read_encrypted,
        is_fixed: true,
    },
    Target {
        name: "fat",
        seeds: || [fat(12), fat(16), fat(32)].into(),
        run: read_fat,
        is_fixed: true,
    },
    Target {
        name: "exfat",
        seeds: || exfat().into_iter().collect(),
        run: read_exfat,
        is_fixed: true,
    },
    Target {
        name: "fat-scrittura",
        seeds: || [fat(12), fat(16), fat(32)].into(),
        run: |data| change_fat(Memory::new(data, false)),
        is_fixed: true,
    },
    Target {
        name: "exfat-scrittura",
        seeds: || exfat().into_iter().collect(),
        run: |data| {
            let mut disk = Memory::new(data, false);
            repair_exfat(&mut disk);
            change_fat(disk);
        },
        is_fixed: true,
    },
    Target {
        name: "ntfs",
        seeds: || {
            let volume = nova_ntfs_image::build_empty();
            volume.map(|disk| Memory::pack(&disk)).into_iter().collect()
        },
        run: read_ntfs,
        is_fixed: true,
    },
    Target {
        name: "ext4-lettura",
        seeds: || ext4_seeds(),
        run: |data| ext4_volume(data, true),
        is_fixed: true,
    },
    Target {
        name: "ext4-scrittura",
        seeds: || ext4_seeds(),
        run: |data| ext4_volume(data, false),
        is_fixed: true,
    },
    Target {
        name: "ext4-riparazione",
        seeds: || ext4_seeds(),
        run: repair_ext4,
        is_fixed: true,
    },
    Target {
        name: "ext4-recupero",
        seeds: || ext4_seeds(),
        run: rescue_ext4,
        is_fixed: true,
    },
    Target {
        name: "ext4-eliminazione",
        seeds: || ext4_seeds(),
        run: eliminate_ext4,
        is_fixed: true,
    },
];

/// Posizione e contenuto di un settore, preceduti una volta sola dal numero di settori del disco.
const ENTRY: usize = 4 + SECTOR;
/// Settori letti o scritti da una sola prova. Superarli vuol dire non fermarsi.
const MAX_WORK: usize = 2_000_000;

type Sector = [u8; SECTOR];

struct Memory {
    sectors: u64,
    content: HashMap<u64, Sector>,
    is_read_only: bool,
    work: usize,
}

impl Memory {
    fn new(data: &[u8], is_read_only: bool) -> Self {
        let (sectors, entries) = data.split_first_chunk().unwrap_or((&[0; 4], &[]));
        let entries = entries.as_chunks::<ENTRY>().0.iter();
        let content = entries.filter_map(|entry| {
            let (position, sector) = entry.split_first_chunk()?;
            Some((
                u32::from_le_bytes(*position).into(),
                sector.try_into().ok()?,
            ))
        });
        Self {
            sectors: u32::from_le_bytes(*sectors).min(1 << 21).into(),
            content: content.collect(),
            is_read_only,
            work: 0,
        }
    }

    /// Dati di una prova a partire da un disco intero.
    fn pack(disk: &[u8]) -> Vec<u8> {
        let mut data = ((disk.len() / SECTOR) as u32).to_le_bytes().to_vec();
        for (position, sector) in (0_u32..).zip(disk.as_chunks::<SECTOR>().0) {
            if sector.iter().any(|byte| *byte != 0) {
                data.extend(position.to_le_bytes());
                data.extend(sector);
            }
        }
        data
    }

    fn sector(&mut self, position: u64) -> Sector {
        self.count(1);
        self.content.get(&position).copied().unwrap_or([0; SECTOR])
    }

    fn count(&mut self, sectors: usize) {
        self.work += sectors;
        assert!(self.work < MAX_WORK, "lettura senza fine");
    }

    fn check(&self, position: u64, length: usize) -> Result<(), DiskError> {
        assert!(length.is_multiple_of(SECTOR), "parte di un settore");
        let end = position.checked_add((length / SECTOR) as u64);
        end.filter(|end| *end <= self.sectors)
            .map(drop)
            .ok_or(DiskError)
    }
}

impl Disk for &mut Memory {
    fn sectors(&self) -> u64 {
        self.sectors
    }

    fn is_read_only(&self) -> bool {
        self.is_read_only
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.check(sector, target.len())?;
        for (position, target) in (sector..).zip(target.as_chunks_mut::<SECTOR>().0) {
            *target = self.sector(position);
        }
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        assert!(!self.is_read_only, "scrittura su un disco in sola lettura");
        self.check(sector, source.len())?;
        self.count(source.len() / SECTOR);
        for (position, source) in (sector..).zip(source.as_chunks::<SECTOR>().0) {
            self.content.insert(position, *source);
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

/// `block` è 8 per un disco con settori da 4096 byte.
fn partitions(block: u32) -> Vec<u8> {
    const SECTORS: usize = 4096;
    let disk = RefCell::new(vec![0; SECTORS * SECTOR]);
    let part = |id, first, sectors| Partition {
        kind: LINUX_DATA,
        id: Guid::new(id),
        first,
        sectors,
    };
    let write = |position: u64, sector: &Sector| {
        let start = position as usize * SECTOR;
        disk.borrow_mut()[start..start + SECTOR].copy_from_slice(sector);
        Ok::<_, Infallible>(())
    };
    let parts = [part(1, 2048, 512), part(2, 2560, 1024)];
    let size = Size {
        sectors: SECTORS as u64,
        block,
    };
    let result = nova_partition::create(size, Guid::new(9), &parts, write);
    assert!(result.is_ok(), "tabella di partenza non valida");
    Memory::pack(&disk.into_inner())
}

/// Ricalcola le somme di controllo delle due copie: senza, quasi nessuna modifica verrebbe esaminata.
fn repair_partitions(disk: &mut Memory) {
    let last = disk.sectors.saturating_sub(1);
    let large = disk.sectors.saturating_sub(8);
    for (position, block) in [(8, 8), (large, 8), (1, 1), (last, 1)] {
        let mut header = disk.sector(position);
        if !header.starts_with(b"EFI PART") {
            continue;
        }
        let number = |at: usize| {
            let bytes = header[at..].first_chunk();
            bytes.map_or(0, |bytes| u32::from_le_bytes(*bytes))
        };
        let table = u64::from(number(72)) * block;
        let mut left = (number(80) as usize)
            .saturating_mul(number(84) as usize)
            .min(1 << 16);
        let mut sum = 0;
        for index in 0.. {
            let size = left.min(SECTOR);
            if size == 0 {
                break;
            }
            sum = crc32(sum, &disk.sector(table + index)[..size]);
            left -= size;
        }
        let length = (number(12) as usize).min(SECTOR);
        header[88..92].copy_from_slice(&sum.to_le_bytes());
        header[16..20].fill(0);
        let sum = crc32(0, &header[..length]);
        header[16..20].copy_from_slice(&sum.to_le_bytes());
        disk.content.insert(position, header);
    }
}

fn read_partitions(data: &[u8]) {
    let mut disk = Memory::new(data, true);
    repair_partitions(&mut disk);
    let sectors = disk.sectors;
    let mut read = |position, target: &mut Sector| {
        *target = disk.sector(position);
        Ok::<_, Infallible>(())
    };
    // Con settori grandi gli stessi numeri indicano altre posizioni.
    let large = Size { sectors, block: 8 };
    for table in [
        nova_partition::read(sectors, &mut read),
        nova_partition::read(large, &mut read),
        nova_partition::read_external(large, &mut read),
    ] {
        for partition in table.iter().flat_map(|table| &table.partitions).flatten() {
            let end = partition.first.checked_add(partition.sectors);
            assert!(
                end.is_some_and(|end| end <= sectors),
                "partizione fuori dal disco"
            );
        }
    }
    if let Ok(table) = nova_partition::read(sectors, &mut read) {
        let _ = nova_partition::restore(sectors, &table, &mut read, |_, _| Ok(()));
        let part = Partition {
            kind: LINUX_DATA,
            id: Guid::new(7),
            first: 3584,
            sectors: 64,
        };
        let _ = nova_partition::add(sectors, &table, &[part], &mut read, |_, _| Ok(()));
    }
    let _ = nova_install_plan::inspect(sectors, &mut read);
}

/// Volume FAT con una cartella, un file spezzato e nomi lunghi, scritto a mano: qui servono solo pochi settori.
fn fat(width: usize) -> Vec<u8> {
    let (sectors, reserved, table, root): (usize, usize, usize, usize) = match width {
        12 => (2880, 1, 9, 224),
        16 => (16384, 1, 64, 512),
        _ => (80000, 32, 624, 0),
    };
    let mut disk = vec![0; sectors * SECTOR];
    let mut put = |at: usize, bytes: &[u8]| disk[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, &[0xeb, 0x3c, 0x90]);
    put(11, &[0, 2, 1, reserved as u8, 0, 2]);
    put(17, &(root as u16).to_le_bytes());
    if width == 32 {
        put(32, &(sectors as u32).to_le_bytes());
        put(36, &(table as u32).to_le_bytes());
        put(44, &2_u32.to_le_bytes());
        put(48, &[1, 0, 6, 0]);
    } else {
        put(19, &(sectors as u16).to_le_bytes());
        put(22, &(table as u16).to_le_bytes());
    }
    put(21, &[0xf8]);
    put(510, &[0x55, 0xaa]);
    // Blocco 2: cartella principale, solo con FAT32. 3: cartella. 4 e 6: file. 7: file.
    let links: [u32; 8] = [
        0x0fff_fff8,
        0x0fff_ffff,
        0x0fff_ffff,
        0x0fff_ffff,
        6,
        0,
        0x0fff_ffff,
        0x0fff_ffff,
    ];
    for copy in 0..2 {
        let start = (reserved + copy * table) * SECTOR;
        let mut bits = vec![0_u8; links.len() * 4];
        for (index, link) in links.iter().enumerate() {
            for bit in 0..width {
                let at = index * width + bit;
                bits[at / 8] |= ((link >> bit & 1) as u8) << (at % 8);
            }
        }
        put(start, &bits);
    }
    let data = reserved + 2 * table + root * 32 / SECTOR;
    let block = |number: usize| (data + number - 2) * SECTOR;
    let root = if width == 32 {
        block(2)
    } else {
        (reserved + 2 * table) * SECTOR
    };
    let entry = |name: &[u8; 11], kind: u8, first: u8, length: u32| {
        let mut entry = [0; 32];
        entry[..11].copy_from_slice(name);
        entry[11] = kind;
        entry[22..26].copy_from_slice(&[0, 0x60, 0x9b, 0x5d]);
        entry[26] = first;
        entry[28..].copy_from_slice(&length.to_le_bytes());
        entry
    };
    let short = b"RELAZI~1TXT";
    let sum = short
        .iter()
        .fold(0_u8, |sum, byte| sum.rotate_right(1).wrapping_add(*byte));
    let mut long = [0xff; 32];
    long[0] = 0x41;
    long[11..14].copy_from_slice(&[0x0f, 0, sum]);
    long[26..28].fill(0);
    let mut units = "relazione.te".encode_utf16().chain([0]);
    for at in [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30] {
        let unit = units.next().unwrap_or(0xffff);
        long[at..at + 2].copy_from_slice(&unit.to_le_bytes());
    }
    for (index, entry) in [
        entry(b"NOVA       ", 8, 0, 0),
        entry(b"CARTELLA   ", 0x10, 3, 0),
        long,
        entry(short, 0x20, 4, 700),
    ]
    .iter()
    .enumerate()
    {
        put(root + 32 * index, entry);
    }
    put(block(3), &entry(b".          ", 0x10, 3, 0));
    put(block(3) + 32, &entry(b"..         ", 0x10, 0, 0));
    put(block(3) + 64, &entry(b"UNO     BIN", 0x20, 7, 100));
    put(block(4), &[1; 700]);
    put(block(7), &[2; 100]);
    Memory::pack(&disk)
}

fn read_fat(data: &[u8]) {
    let mut disk = Memory::new(data, true);
    name(&mut disk);
    if let Ok(mut volume) = FatFileSystem::mount(&mut disk) {
        visit(&mut volume);
    }
}

fn change_fat(mut disk: Memory) {
    if let Ok(mut volume) = FatFileSystem::mount_to_change(&mut disk, || 1) {
        visit(&mut volume);
        let _ = modify(&mut volume);
        let _ = volume.unmount();
    }
}

fn exfat() -> Option<Vec<u8>> {
    let options = Options {
        length: 1 << 20,
        sector: 512,
        cluster: 4096,
        serial: 0x1234_5678,
    };
    let inner = vec![Item::file("uno.txt", Blocks::Adjacent, &[1; 100])];
    let items = [
        Item::directory("Cartella", Blocks::Linked, inner),
        Item::file("Relazione molto lunga.txt", Blocks::Linked, &[2; 5000]),
    ];
    Some(Memory::pack(&nova_exfat_image::build(options, &items)?))
}

/// Ricalcola la somma della descrizione del volume e quelle dei file.
fn repair_exfat(disk: &mut Memory) {
    for copy in [0, 12] {
        let mut sum = 0_u32;
        for position in 0..11 {
            for (index, byte) in disk.sector(copy + position).iter().enumerate() {
                // Lo stato e lo spazio occupato cambiano mentre si usa il volume.
                if position != 0 || ![106, 107, 112].contains(&index) {
                    sum = sum.rotate_right(1).wrapping_add((*byte).into());
                }
            }
        }
        let mut sector = [0; SECTOR];
        sector.as_chunks_mut().0.fill(sum.to_le_bytes());
        disk.content.insert(copy + 11, sector);
    }
    for (position, sector) in &mut disk.content {
        let mut at = if *position < 24 { SECTOR } else { 0 };
        while at < SECTOR {
            let end = at + 32 * (usize::from(sector[at + 1]) + 1);
            if sector[at] != 0x85 || end > SECTOR {
                at += 32;
                continue;
            }
            let entries = sector[at..end].iter().enumerate();
            let sum = entries
                .filter(|(index, _)| ![2, 3].contains(index))
                .fold(0_u16, |sum, (_, byte)| {
                    sum.rotate_right(1).wrapping_add((*byte).into())
                });
            sector[at + 2..at + 4].copy_from_slice(&sum.to_le_bytes());
            at = end;
        }
    }
}

fn read_exfat(data: &[u8]) {
    let mut disk = Memory::new(data, true);
    repair_exfat(&mut disk);
    name(&mut disk);
    if let Ok(mut volume) = FatFileSystem::mount(&mut disk) {
        visit(&mut volume);
    }
}

fn read_ntfs(data: &[u8]) {
    let mut disk = Memory::new(data, true);
    name(&mut disk);
    if let Ok(mut volume) = NtfsFileSystem::mount(&mut disk) {
        visit(&mut volume);
    }
}

/// Lo stesso volume con e senza somme di controllo: nel secondo caso ogni modifica viene esaminata.
fn ext4_seeds() -> Vec<Vec<u8>> {
    let Some(volume) = ext4() else {
        return Vec::new();
    };
    let mut unchecked = volume.clone();
    for entry in unchecked[4..].as_chunks_mut::<ENTRY>().0 {
        // La descrizione del volume comincia al byte 1024. Le funzioni facoltative sono in un campo di 4 byte.
        if entry[..4] == 2_u32.to_le_bytes() {
            const CHECKSUMS: u8 = 1 << 2;
            entry[4 + 0x65] &= !CHECKSUMS;
        }
    }
    vec![volume, unchecked]
}

fn ext4() -> Option<Vec<u8>> {
    const LENGTH: usize = 64 << 20;
    let mut disk = Memory::new(&((LENGTH / SECTOR) as u32).to_le_bytes(), false);
    nova_filesystem::format(&mut disk, || 1).ok()?;
    let mut volume = Ext4FileSystem::mount(&mut disk, || 1).ok()?;
    let root = volume.root();
    let name = |text: &'static str| Name::new(text.as_bytes()).ok();
    let folder = volume
        .create(root, name("cartella")?, Kind::Directory)
        .ok()?;
    for (parent, title, length) in [(root, "uno", 10), (folder.node, "due", 9000)] {
        let file = volume.create(parent, name(title)?, Kind::File).ok()?;
        volume.write(file.node, 0, &vec![3; length]).ok()?;
    }
    volume.unmount().ok()?;
    let mut data = (disk.sectors as u32).to_le_bytes().to_vec();
    let mut content: Vec<_> = disk.content.iter().collect();
    content.sort_unstable();
    for (position, sector) in content {
        if *sector != [0; SECTOR] {
            data.extend((*position as u32).to_le_bytes());
            data.extend(sector);
        }
    }
    Some(data)
}

/// Nome del volume, che non deve contenere nulla che un'interfaccia non possa mostrare.
fn name(mut disk: &mut Memory) {
    let sectors = disk.sectors();
    let read = |sector, target: &mut [u8]| disk.read(sector, target);
    let name = nova_volume_name::volume_name(sectors, 96, read);
    assert!(name.len() <= 96 && !name.contains(char::is_control));
}

fn ext4_volume(data: &[u8], is_read_only: bool) {
    let mut disk = Memory::new(data, is_read_only);
    name(&mut disk);
    let Ok(mut volume) = Ext4FileSystem::mount(&mut disk, || 1) else {
        return;
    };
    visit(&mut volume);
    if !is_read_only {
        let _ = modify(&mut volume);
    }
    let _ = volume.unmount();
}

/// Una riparazione corregge tutto, oppure non scrive nulla.
fn repair_ext4(data: &[u8]) {
    let mut disk = Memory::new(data, false);
    let before = disk.content.clone();
    let Ok(found) = nova_ext4_check::examine(&mut &mut disk) else {
        return;
    };
    if let Ok(losses) = nova_ext4_check::losses(&mut &mut disk, || 1) {
        // Finché restano modifiche in sospeso l'esame non vede gli altri danni.
        let is_pending = found
            .problems()
            .contains(&nova_ext4_check::Problem::Pending);
        assert!(
            is_pending || losses.list.is_empty() == found.is_repairable(),
            "elenco delle perdite errato"
        );
    }
    assert!(disk.content == before, "l'esame ha scritto");
    let Ok(outcome) = nova_ext4_check::repair(&mut &mut disk, || 1) else {
        return;
    };
    assert!(outcome.found == found, "danni diversi");
    if !found.is_repairable() {
        assert!(disk.content == before, "scrittura inutile");
    } else if outcome.left.is_clean() {
        let again = nova_ext4_check::examine(&mut &mut disk);
        assert!(
            again.is_ok_and(|report| report.is_clean()),
            "riparazione incompleta"
        );
    }
}

/// Accettando una perdita alla volta il disco torna integro, oppure l'operazione si rifiuta senza scrivere.
fn eliminate_ext4(data: &[u8]) {
    const MAX_LOSSES: usize = 20;
    let mut disk = Memory::new(data, false);
    for _ in 0..MAX_LOSSES {
        disk.work = 0;
        let Ok(outcome) = nova_ext4_check::repair(&mut &mut disk, || 1) else {
            return;
        };
        let losses = nova_ext4_check::losses(&mut &mut disk, || 1);
        let Some(loss) = losses
            .ok()
            .and_then(|losses| losses.list.into_iter().next())
        else {
            return;
        };
        assert!(!outcome.left.is_clean(), "perdita in un disco integro");
        let before = disk.content.clone();
        let result = nova_ext4_check::eliminate(&mut &mut disk, loss.clone().confirm(), || 1);
        if result.is_err() {
            assert!(disk.content == before, "scrittura inutile");
            return;
        }
        let again = nova_ext4_check::eliminate(&mut &mut disk, loss.confirm(), || 1);
        assert!(again.is_err(), "conferma usata due volte");
    }
}

/// Il recupero non scrive sul disco danneggiato, e ciò che copia resta leggibile.
fn rescue_ext4(data: &[u8]) {
    let mut disk = Memory::new(data, false);
    let before = disk.content.clone();
    // Un disco da 16 MiB.
    let mut target = Memory::new(&(1_u32 << 15).to_le_bytes(), false);
    let formatted = nova_fat::format_exfat(&mut target, 1, "");
    let opened = formatted.and_then(|disk| FatFileSystem::mount_to_change(disk, || 1));
    let Ok(mut volume) = opened else {
        panic!("disco di destinazione non preparato");
    };
    let folder = volume.root();
    let result = nova_ext4_check::rescue(&mut &mut disk, (&mut volume, folder), || 1, &mut |_| ());
    assert!(disk.content == before, "il recupero ha scritto sul disco");
    if let Ok(result) = result {
        let is_altered =
            |item: &nova_ext4_check::Item| item.fate == nova_ext4_check::Fate::Unverified;
        assert!(!result.items.iter().any(is_altered), "copia diversa");
        assert!(volume.unmount().is_ok(), "volume non chiuso");
    } else if let Err(nova_ext4_check::Error::Target(error)) = result {
        // Il disco funziona: può solo riempirsi.
        assert!(
            error == nova_vfs::Error::Full,
            "copia interrotta: {error:?}"
        );
    }
}

/// Elementi esaminati al massimo in un volume.
const MAX_ITEMS: usize = 64;

/// Attraversa il volume, senza seguire più di qualche livello: un volume alterato può contenere sé stesso.
fn visit(volume: &mut impl FileSystem) {
    let _ = volume.space();
    let mut pending: Vec<(Node, Kind)> = vec![(volume.root(), Kind::Directory)];
    let mut index = 0;
    while let Some(&(node, kind)) = pending.get(index).filter(|_| index < MAX_ITEMS) {
        index += 1;
        let Ok(info) = volume.info(node) else {
            continue;
        };
        if kind == Kind::File {
            let mut buffer = [0; 1500];
            for position in [
                0,
                1,
                4095,
                info.length / 2,
                info.length.saturating_sub(1),
                info.length,
            ] {
                if let Ok(count) = volume.read(node, position, &mut buffer) {
                    assert!(
                        count as u64 <= info.length.saturating_sub(position),
                        "troppi byte letti"
                    );
                }
            }
            continue;
        }
        let mut position = Position::Start;
        let mut names = Vec::new();
        for _ in 0..MAX_ITEMS {
            let result = volume.list(node, position, &mut |name, node, kind| {
                names.push(name.bytes().to_vec());
                pending.push((node, kind));
                names.len() % 7 != 0
            });
            match result {
                Ok(Position::End) | Err(_) => break,
                Ok(next) => position = next,
            }
        }
        for name in names.iter().take(MAX_ITEMS) {
            let name = Name::new(name);
            assert!(name.is_ok(), "nome non valido");
            if let Ok(name) = name {
                let _ = volume.find(node, name);
            }
        }
    }
}

/// Ogni tipo di modifica.
fn modify(volume: &mut impl FileSystem) -> Result<(), nova_vfs::Error> {
    let root = volume.root();
    let name = |text: &'static str| Name::new(text.as_bytes());
    let folder = volume.create(root, name("nuova")?, Kind::Directory);
    if let Ok(file) = volume.create(root, name("nuovo")?, Kind::File) {
        let _ = volume.write(file.node, 5000, &[4; 6000]);
        let _ = volume.set_length(file.node, 100);
    }
    if let Ok(found) = volume.find(root, name("uno")?) {
        let _ = volume.write(found.node, 5, &[5; 5000]);
        let _ = volume.set_length(found.node, 3);
    }
    let _ = volume.sync();
    if let Ok(folder) = folder {
        let _ = volume.rename((root, name("nuovo")?), (folder.node, name("spostato")?));
    }
    for title in ["uno", "nuovo", "cartella", "nuova"] {
        if let Some(removed) = volume.remove(root, name(title)?)? {
            volume.release(removed)?;
        }
    }
    volume.sync()
}

/// Posto della somma di controllo di un'intestazione, e suo spazio.
const CHECKSUM: std::ops::Range<usize> = 448..512;
/// Lunghezza di ognuna delle due copie.
const HEADER: usize = 16 << 10;

/// Le due copie dell'intestazione, una dopo l'altra. Le chiavi sono dati casuali: modificarle non insegna nulla.
fn encrypted() -> Option<Vec<u8>> {
    let mut memory = Memory::new(&(1_u32 << 16).to_le_bytes(), false);
    let mut disk = &mut memory;
    let cost = Cost {
        memory: 64,
        passes: 1,
    };
    let secrets = [&b"frase"[..], b"recupero"];
    nova_encrypted_volume::format(&mut disk, &secrets, cost, |data| {
        data.fill(5);
        Ok(())
    })
    .ok()?;
    let mut data = vec![0; 2 * HEADER];
    disk.read(0, &mut data).ok()?;
    Some(data)
}

fn read_encrypted(data: &[u8]) {
    let mut copies = data.to_vec();
    copies.resize(2 * HEADER, 0);
    let mut memory = Memory::new(&(1_u32 << 16).to_le_bytes(), false);
    let mut disk = &mut memory;
    for (copy, sector) in copies.chunks_mut(HEADER).zip([0, HEADER / SECTOR]) {
        copy[CHECKSUM].fill(0);
        let sum = Sha256::digest(&*copy);
        copy[CHECKSUM][..sum.len()].copy_from_slice(&sum);
        let _ = disk.write(sector as u64, copy);
    }
    if let Ok(mut header) = Header::read(&mut disk) {
        let was_repaired = header.repair(&mut disk, |data| {
            data.fill(6);
            Ok(())
        });
        assert!(was_repaired.is_ok() && !header.needs_repair());
        let again = Header::read(&mut disk);
        assert!(again.is_ok_and(|header| !header.needs_repair()));
    }
}
