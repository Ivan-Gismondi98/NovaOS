//! I volumi sono creati da `tools/nova-exfat-image`, che li verifica con lo strumento ufficiale di Linux.

use nova_exfat_image::{Blocks, Content, Item, MODIFIED, Options, build};

use super::*;

const ENTRIES: usize = 60;

/// Volume con file e cartelle in ogni disposizione dei blocchi.
fn image(sector: usize, cluster: usize) -> Image {
    let large = content(LARGE);
    let names: Vec<String> = (0..ENTRIES)
        .map(|index| format!("Elemento {index}"))
        .collect();
    let many = |blocks| {
        let files = names.iter();
        let files = files.map(|name| Item::file(name, blocks, name.as_bytes()));
        files.collect()
    };
    let long = "è".repeat(200);
    let items = [
        Item::file(LONG, Blocks::Adjacent, b"ciao\n"),
        Item::file("vuoto", Blocks::Adjacent, b""),
        Item::file(&long, Blocks::Linked, b"lungo"),
        Item::directory("Vicini", Blocks::Adjacent, many(Blocks::Adjacent)),
        Item::directory("Lontani", Blocks::Scattered, many(Blocks::Scattered)),
        Item::directory("Vuota", Blocks::Adjacent, Vec::new()),
        Item::file("vicino.raw", Blocks::Adjacent, &large),
        Item::file("legato.raw", Blocks::Linked, &large),
        Item::file("lontano.raw", Blocks::Scattered, &large),
        Item {
            name: "in parte",
            blocks: Blocks::Scattered,
            content: Content::File {
                data: &large[..5000],
                length: 20_000,
            },
        },
    ];
    let options = Options {
        length: 8 << 20,
        sector,
        cluster,
        serial: 7,
    };
    Image {
        data: build(options, &items).unwrap(),
        reads: 0,
    }
}

#[test]
fn files_written_by_others_are_read() {
    for (sector, cluster) in [(512, 512), (512, 4096), (512, 32768), (4096, 4096)] {
        let mut image = image(sector, cluster);
        let mut files = FatFileSystem::mount(&mut image).unwrap();
        assert_eq!(files.blocks.area.width, Width::Bits32);
        // Il nome troppo lungo per NOVA OS resta riconoscibile.
        let cut = "è".repeat(127);
        let expected = [
            (LONG, Kind::File),
            ("vuoto", Kind::File),
            (&cut, Kind::File),
            ("Vicini", Kind::Directory),
            ("Lontani", Kind::Directory),
            ("Vuota", Kind::Directory),
            ("vicino.raw", Kind::File),
            ("legato.raw", Kind::File),
            ("lontano.raw", Kind::File),
            ("in parte", Kind::File),
        ];
        let expected = expected.map(|(name, kind)| (name.to_string(), kind));
        for count in [1, 3, 100] {
            assert_eq!(names(&mut files, ROOT, count), expected);
        }

        let text = find(&mut files, "relazione FINALE, PERCHÉ no.txt").unwrap();
        assert_eq!((text.length, text.modified), (5, MODIFIED));
        assert_eq!(files.info(text.node), Ok(text));
        assert_eq!(read_all(&mut files, text.node, 512), b"ciao\n");
        let long = find(&mut files, &cut).unwrap();
        assert_eq!(read_all(&mut files, long.node, 512), b"lungo");
        let empty = find(&mut files, "vuoto").unwrap();
        assert_eq!(files.read(empty.node, 0, &mut [0; 9]), Ok(0));

        let known = content(LARGE);
        for name in ["vicino.raw", "legato.raw", "lontano.raw"] {
            let large = find(&mut files, name).unwrap();
            for length in [1000, 4096, LARGE + 1] {
                let data = read_all(&mut files, large.node, length);
                assert!(data == known, "{name}, letture da {length} byte");
            }
            for position in [150_000, 70_001, 511, 0] {
                let mut data = [0; 1025];
                assert_eq!(files.read(large.node, position as u64, &mut data), Ok(1025));
                assert_eq!(data, known[position..][..1025]);
            }
        }

        // Ciò che nessuno ha scritto vale zero, qualunque cosa contenga il disco.
        let part = find(&mut files, "in parte").unwrap();
        let mut expected = known[..5000].to_vec();
        expected.resize(20_000, 0);
        for length in [700, 4096, 30_000] {
            assert!(read_all(&mut files, part.node, length) == expected);
        }
        assert_eq!(files.read(part.node, 19_000, &mut [1; 2000]), Ok(1000));
    }
}

/// Le descrizioni di un elemento possono dividersi tra due blocchi.
#[test]
fn large_directories_are_read() {
    for cluster in [512, 1024, 4096] {
        let mut image = image(512, cluster);
        let mut files = FatFileSystem::mount(&mut image).unwrap();
        for directory in ["Vicini", "Lontani"] {
            let node = find(&mut files, directory).unwrap().node;
            assert_eq!(names(&mut files, node, 7).len(), ENTRIES);
            for index in 0..ENTRIES {
                let name = format!("Elemento {index}");
                let info = find(&mut files, &format!("{directory}/{name}")).unwrap();
                assert_eq!(files.info(info.node), Ok(info));
                assert_eq!(read_all(&mut files, info.node, 512), name.as_bytes());
            }
        }
        let empty = find(&mut files, "Vuota").unwrap().node;
        assert_eq!(names(&mut files, empty, 1), []);
    }
}

#[test]
fn free_space_is_counted() {
    let mut image = image(512, 4096);
    let files = FatFileSystem::mount(&mut image).unwrap();
    let (area, space) = (files.blocks.area, files.space());
    assert_eq!(space.total, u64::from(area.clusters) * 4096);
    // Tre file grandi e uno in parte, 120 piccoli e pochi altri blocchi.
    let used = (space.total - space.free) / 4096;
    let least = 3 * LARGE.div_ceil(4096) as u64 + 5 + 120;
    assert!((least..least + 30).contains(&used), "{used} blocchi");

    // Senza la mappa vale la parte indicata dal disco.
    let [_, _, (root, _)] = parts(&mut image, 0);
    image.data[root as usize * SECTOR + ENTRY] = 0x01;
    image.data[112] = 25;
    let space = FatFileSystem::mount(&mut image).unwrap().space();
    assert_eq!(space.free, u64::from(area.clusters) * 75 / 100 * 4096);
}

#[test]
fn wrong_requests_are_refused() {
    let mut image = image(512, 4096);
    let mut files = FatFileSystem::mount(&mut image).unwrap();
    let file = find(&mut files, "vuoto").unwrap().node;
    let name = Name::new(b"nuovo").unwrap();
    assert_eq!(files.find(ROOT, name), Err(Error::NotFound));
    assert_eq!(files.find(file, name), Err(Error::NotDirectory));
    assert_eq!(files.read(ROOT, 0, &mut [0]), Err(Error::IsDirectory));
    let outside = 2 << 20 | 128;
    for node in [1, file.0 + 1, 1 << 63, u64::MAX, u64::MAX >> 1, outside] {
        assert_eq!(files.info(Node(node)), Err(Error::Invalid), "{node:#x}");
    }
    assert_eq!(files.create(ROOT, name, Kind::File), Err(Error::ReadOnly));
}

/// Prima descrizione del primo file. Quelle che la precedono riguardano il disco.
fn first_file(image: &mut Image) -> usize {
    let [_, _, (root, _)] = parts(image, 0);
    root as usize * SECTOR + 3 * ENTRY
}

#[test]
fn damaged_elements_are_hidden() {
    let mut image = image(512, 4096);
    let first = first_file(&mut image);
    image.data[first + 2 * ENTRY + 2] ^= 1;
    let mut files = FatFileSystem::mount(&mut image).unwrap();
    let found = names(&mut files, ROOT, 100);
    assert_eq!((found.len(), &*found[0].0), (9, "vuoto"));
}

#[test]
fn damaged_disks_are_harmless() {
    let mut image = image(512, 4096);
    let parts = parts(&mut image, 480);
    damage(&mut image, parts);
}

/// Con somme corrette arrivano fino in fondo anche i valori impossibili.
#[test]
fn impossible_values_are_harmless() {
    let mut image = image(512, 4096);
    let start = first_file(&mut image);
    let count = usize::from(image.data[start + 1]) + 1;
    let known = image.data[start..][..count * ENTRY].to_vec();
    // Tipo, data, fuso, blocchi vicini, lunghezza del nome, parte scritta, primo blocco e lunghezza.
    let places = [
        (4, 2),
        (12, 4),
        (23, 1),
        (33, 1),
        (35, 1),
        (40, 8),
        (52, 4),
        (56, 8),
    ];
    let values = [
        0,
        1,
        2,
        3,
        0x10,
        0xffff,
        1 << 31,
        u32::MAX.into(),
        1 << 40,
        1 << 63,
        u64::MAX,
    ];
    for (offset, length) in places {
        for value in values {
            let mut set = known.clone();
            set[offset..][..length].copy_from_slice(&u64::to_le_bytes(value)[..length]);
            let bytes = set.iter().enumerate();
            let bytes = bytes.filter(|(index, _)| !matches!(index, 2 | 3));
            let sum = bytes.fold(0_u16, |sum, (_, byte)| {
                sum.rotate_right(1).wrapping_add((*byte).into())
            });
            set[2..4].copy_from_slice(&sum.to_le_bytes());
            image.data[start..][..set.len()].copy_from_slice(&set);
            explore(&mut image);
        }
    }
}
