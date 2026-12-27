//! Volumi exFAT per le prove.
//!
//! mtools, usato per FAT, non conosce exFAT, e gli strumenti di Linux non copiano file in un'immagine senza montarla.
//! I volumi creati qui sono verificati con `fsck.exfat`, se è installato: chi li legge non si controlla da solo.

const ENTRY: usize = 32;
/// Primo blocco del volume.
const FIRST: u32 = 2;
/// Settori della descrizione, ripetuta due volte.
const START: usize = 12;
const TABLE: usize = 2 * START;

/// Ultima modifica di ogni elemento: 27 dicembre 2026, 13:30:00, con un'ora di anticipo su UTC.
pub const MODIFIED: u64 = 1_798_374_600;

#[derive(Clone, Copy)]
pub struct Options {
    pub length: usize,
    pub sector: usize,
    pub cluster: usize,
    pub serial: u32,
}

/// Disposizione dei blocchi di un elemento.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Blocks {
    /// Uno dopo l'altro, senza usare la tabella.
    Adjacent,
    /// Uno dopo l'altro, descritti anche dalla tabella.
    Linked,
    /// Uno sì e uno no, legati dalla tabella.
    Scattered,
}

pub enum Content<'a> {
    /// File con questi dati, seguiti da altri byte mai scritti fino alla lunghezza indicata.
    File {
        data: &'a [u8],
        length: usize,
    },
    Directory(Vec<Item<'a>>),
}

pub struct Item<'a> {
    pub name: &'a str,
    pub blocks: Blocks,
    pub content: Content<'a>,
}

impl<'a> Item<'a> {
    #[must_use]
    pub fn file(name: &'a str, blocks: Blocks, data: &'a [u8]) -> Self {
        let length = data.len();
        Self {
            name,
            blocks,
            content: Content::File { data, length },
        }
    }

    #[must_use]
    pub fn directory(name: &'a str, blocks: Blocks, items: Vec<Self>) -> Self {
        Self {
            name,
            blocks,
            content: Content::Directory(items),
        }
    }
}

/// Volume in costruzione.
struct Volume {
    options: Options,
    data: Vec<u8>,
    /// Primo byte dei blocchi.
    start: usize,
    /// Per ogni blocco, quello che segue secondo la tabella. Assente se è libero.
    used: Vec<Option<u32>>,
}

/// Crea un volume con questi elementi nella cartella principale. Assente se le dimensioni non sono valide o il
/// contenuto non entra.
#[must_use]
pub fn build(options: Options, items: &[Item<'_>]) -> Option<Vec<u8>> {
    let Options {
        length,
        sector,
        cluster,
        ..
    } = options;
    let is_valid = matches!(sector, 512 | 1024 | 2048 | 4096)
        && cluster.is_power_of_two()
        && cluster >= sector
        && length.is_multiple_of(sector);
    if !is_valid {
        return None;
    }
    let table_sectors = (4 * (length / cluster + 2)).div_ceil(sector);
    let start = (TABLE + table_sectors) * sector;
    let clusters = length.checked_sub(start)? / cluster;
    let mut volume = Volume {
        options,
        data: vec![0; length],
        start,
        used: vec![None; clusters],
    };

    let bitmap = volume.allocate(clusters.div_ceil(8), Blocks::Linked)?;
    let upper = upper_table();
    let table = volume.store(&upper, Blocks::Linked)?;
    let mut root = Vec::new();
    root.extend(entry(0x83, |entry| {
        entry[1] = 5;
        put_text(&mut entry[2..], "PROVA");
    }));
    root.extend(entry(0x81, |entry| {
        put(entry, 20, &bitmap[0].to_le_bytes());
        put(entry, 24, &(clusters.div_ceil(8) as u64).to_le_bytes());
    }));
    root.extend(entry(0x82, |entry| {
        let sum = upper.iter().fold(0_u32, |sum, byte| {
            sum.rotate_right(1).wrapping_add((*byte).into())
        });
        put(entry, 4, &sum.to_le_bytes());
        put(entry, 20, &table[0].to_le_bytes());
        put(entry, 24, &(upper.len() as u64).to_le_bytes());
    }));
    root.extend(volume.directory(items)?);
    let root = volume.store(&root, Blocks::Scattered)?;

    let mut map = vec![0; clusters.div_ceil(8)];
    for (index, _) in (0..).zip(&volume.used).filter(|(_, used)| used.is_some()) {
        map[index / 8] |= 1 << (index % 8);
    }
    volume.fill(&bitmap, &map);
    volume.write_start(table_sectors, root[0]);
    Some(volume.data)
}

impl Volume {
    fn allocate(&mut self, length: usize, blocks: Blocks) -> Option<Vec<u32>> {
        let count = length.div_ceil(self.options.cluster);
        let step = if blocks == Blocks::Scattered { 2 } else { 1 };
        let places = |first: usize| (first..).step_by(step).take(count);
        let is_free =
            |first: &usize| places(*first).all(|place| self.used.get(place) == Some(&None));
        let first = (0..self.used.len()).find(is_free)?;
        let places: Vec<usize> = places(first).collect();
        let clusters: Vec<u32> = places.iter().map(|place| *place as u32 + FIRST).collect();
        for (index, place) in places.into_iter().enumerate() {
            let next = clusters.get(index + 1).copied().unwrap_or(u32::MAX);
            // Con i blocchi vicini la tabella non viene usata.
            self.used[place] = Some(if blocks == Blocks::Adjacent { 0 } else { next });
        }
        Some(clusters)
    }

    fn fill(&mut self, clusters: &[u32], data: &[u8]) {
        for (cluster, data) in clusters.iter().zip(data.chunks(self.options.cluster)) {
            let position = self.start + (cluster - FIRST) as usize * self.options.cluster;
            put(&mut self.data, position, data);
        }
    }

    fn store(&mut self, data: &[u8], blocks: Blocks) -> Option<Vec<u32>> {
        let clusters = self.allocate(data.len(), blocks)?;
        self.fill(&clusters, data);
        Some(clusters)
    }

    /// Salva gli elementi e ne restituisce le descrizioni.
    fn directory(&mut self, items: &[Item<'_>]) -> Option<Vec<u8>> {
        let mut entries = Vec::new();
        for item in items {
            let (is_directory, data, written) = match &item.content {
                Content::Directory(items) => {
                    let mut data = self.directory(items)?;
                    let length = data.len().max(1);
                    data.resize(length.next_multiple_of(self.options.cluster), 0);
                    (true, data, None)
                }
                Content::File { data, length } => {
                    let mut stored = data.to_vec();
                    // Contenuto precedente del disco, da non mostrare.
                    stored.resize(*length, 0xaa);
                    (false, stored, Some(data.len()))
                }
            };
            let clusters = self.store(&data, item.blocks)?;
            let content = Stored {
                first: clusters.first().copied().unwrap_or(0),
                blocks: item.blocks,
                written: written.unwrap_or(data.len()) as u64,
                length: data.len() as u64,
            };
            entries.extend(describe(item.name, is_directory, &content));
        }
        Some(entries)
    }

    fn write_start(&mut self, table_sectors: usize, root: u32) {
        let Options {
            sector,
            cluster,
            serial,
            length,
        } = self.options;
        for (index, used) in self.used.iter().enumerate() {
            let position = TABLE * sector + 4 * (index + FIRST as usize);
            put(&mut self.data, position, &used.unwrap_or(0).to_le_bytes());
        }
        put(
            &mut self.data,
            TABLE * sector,
            &0xffff_fff8_u32.to_le_bytes(),
        );
        put(&mut self.data, TABLE * sector + 4, &u32::MAX.to_le_bytes());

        let mut start = vec![0; START * sector];
        put(&mut start, 0, &[0xeb, 0x76, 0x90]);
        put(&mut start, 3, b"EXFAT   ");
        put(&mut start, 72, &((length / sector) as u64).to_le_bytes());
        let numbers = [
            TABLE,
            table_sectors,
            self.start / sector,
            self.used.len(),
            root as usize,
            serial as usize,
        ];
        for (index, number) in numbers.into_iter().enumerate() {
            put(&mut start, 80 + 4 * index, &(number as u32).to_le_bytes());
        }
        put(&mut start, 104, &0x0100_u16.to_le_bytes());
        start[108] = sector.ilog2() as u8;
        start[109] = (cluster / sector).ilog2() as u8;
        start[110] = 1;
        start[111] = 0x80;
        start[112] = 0xff;
        put(&mut start, 510, &[0x55, 0xaa]);
        for index in 1..9 {
            put(&mut start, (index + 1) * sector - 4, &[0, 0, 0x55, 0xaa]);
        }
        let covered = start[..11 * sector].iter().enumerate();
        // I valori che cambiano durante l'uso non fanno parte della somma.
        let covered = covered.filter(|(index, _)| !matches!(index, 106 | 107 | 112));
        let sum = covered.fold(0_u32, |sum, (_, byte)| {
            sum.rotate_right(1).wrapping_add((*byte).into())
        });
        for place in start[11 * sector..].as_chunks_mut().0 {
            *place = sum.to_le_bytes();
        }
        put(&mut self.data, 0, &start);
        put(&mut self.data, START * sector, &start);
    }
}

struct Stored {
    first: u32,
    blocks: Blocks,
    written: u64,
    length: u64,
}

fn describe(name: &str, is_directory: bool, content: &Stored) -> Vec<u8> {
    const PART: usize = 15;
    let units: Vec<u16> = name.encode_utf16().collect();
    let parts = units.len().div_ceil(PART);
    let mut set = entry(0x85, |entry| {
        entry[1] = 1 + parts as u8;
        entry[4] = if is_directory { 0x10 } else { 0x20 };
        let date = (2026_u16 - 1980) << 9 | 12 << 5 | 27;
        let time = 13_u16 << 11 | 30 << 5;
        for position in [8, 12, 16] {
            put(entry, position, &time.to_le_bytes());
            put(entry, position + 2, &date.to_le_bytes());
        }
        // Un'ora, in quarti d'ora.
        entry[22..25].fill(0x80 | 4);
    })
    .to_vec();
    set.extend(entry(0xc0, |entry| {
        let is_adjacent = content.blocks == Blocks::Adjacent && content.length > 0;
        entry[1] = u8::from(content.length > 0) | u8::from(is_adjacent) << 1;
        entry[3] = units.len() as u8;
        let bytes = units.iter().flat_map(|unit| upper(*unit).to_le_bytes());
        let hash = bytes.fold(0_u16, |hash, byte| {
            hash.rotate_right(1).wrapping_add(byte.into())
        });
        put(entry, 4, &hash.to_le_bytes());
        put(entry, 8, &content.written.to_le_bytes());
        put(entry, 20, &content.first.to_le_bytes());
        put(entry, 24, &content.length.to_le_bytes());
    }));
    for part in units.chunks(PART) {
        set.extend(entry(0xc1, |entry| {
            for (index, unit) in part.iter().enumerate() {
                put(entry, 2 + 2 * index, &unit.to_le_bytes());
            }
        }));
    }
    // La somma si calcola come se il suo posto non esistesse.
    let bytes = set.iter().enumerate();
    let bytes = bytes.filter(|(index, _)| !matches!(index, 2 | 3));
    let sum = bytes.fold(0_u16, |sum, (_, byte)| {
        sum.rotate_right(1).wrapping_add((*byte).into())
    });
    put(&mut set, 2, &sum.to_le_bytes());
    set
}

fn entry(kind: u8, fill: impl FnOnce(&mut [u8])) -> [u8; ENTRY] {
    let mut entry = [0; ENTRY];
    entry[0] = kind;
    fill(&mut entry);
    entry
}

fn put(target: &mut [u8], position: usize, data: &[u8]) {
    target[position..][..data.len()].copy_from_slice(data);
}

fn put_text(target: &mut [u8], text: &str) {
    for (place, unit) in target.as_chunks_mut().0.iter_mut().zip(text.encode_utf16()) {
        *place = unit.to_le_bytes();
    }
}

/// Maiuscola di un'unità UTF-16. Bastano le lettere dell'Europa occidentale.
fn upper(unit: u16) -> u16 {
    match unit {
        0x61..=0x7a | 0xe0..=0xf6 | 0xf8..=0xfe => unit - 0x20,
        _ => unit,
    }
}

/// Tabella delle maiuscole, che ogni volume contiene.
fn upper_table() -> Vec<u8> {
    const EXPLICIT: u16 = 0x100;
    let units = (0..EXPLICIT).map(upper);
    // Tutte le altre restano uguali.
    let units = units.chain([u16::MAX, 0_u16.wrapping_sub(EXPLICIT)]);
    units.flat_map(u16::to_le_bytes).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::ErrorKind;
    use std::process::Command;

    use super::*;

    #[test]
    fn volumes_are_valid_for_linux() {
        let long = "nome lungo ".repeat(20);
        let data: Vec<u8> = (0..100_000_u32).map(|index| index as u8).collect();
        for (sector, cluster) in [(512, 512), (512, 4096), (512, 32768), (4096, 4096)] {
            let many: Vec<String> = (0..60).map(|index| format!("elemento {index}")).collect();
            let directory = |blocks| {
                let files = many.iter().map(|name| Item::file(name, blocks, b"uno"));
                files.collect()
            };
            let items = [
                Item::file("perché.txt", Blocks::Adjacent, b"ciao"),
                Item::file(long.trim(), Blocks::Scattered, &data),
                Item::file("vuoto", Blocks::Adjacent, b""),
                Item::directory("vicini", Blocks::Adjacent, directory(Blocks::Adjacent)),
                Item::directory("lontani", Blocks::Scattered, directory(Blocks::Scattered)),
                Item::directory("vuota", Blocks::Adjacent, Vec::new()),
                Item {
                    name: "in parte",
                    blocks: Blocks::Adjacent,
                    content: Content::File {
                        data: b"ciao",
                        length: 9000,
                    },
                },
            ];
            let options = Options {
                length: 8 << 20,
                sector,
                cluster,
                serial: 0x1234_5678,
            };
            let name = format!("nova-exfat-{}-{sector}-{cluster}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::write(&path, build(options, &items).unwrap()).unwrap();
            let output = Command::new("fsck.exfat").arg("-n").arg(&path).output();
            fs::remove_file(&path).unwrap();
            let output = match output {
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    eprintln!("fsck.exfat non è installato: volumi non verificati");
                    return;
                }
                output => output.unwrap(),
            };
            let text = [output.stdout, output.stderr].concat();
            let text = String::from_utf8_lossy(&text);
            assert!(output.status.success(), "{text}");
            assert!(text.contains("clean. directories 4, files 124"), "{text}");
        }
    }
}
