//! Cartelle di FAT12, FAT16 e FAT32.

use alloc::string::String;

use nova_vfs::{Disk, Error, Node, SECTOR};

use crate::blocks::{Blocks, Chain, FIRST, Place};
use crate::entry::{ENTRY, Entry, LongName, Text};
use crate::layout::{self, Layout};
use crate::{Element, Found, NAME_LIMIT};

pub(crate) const ENTRIES: u64 = (SECTOR / ENTRY) as u64;
/// Elementi di una cartella, al massimo, compresi quelli rimossi e le parti dei nomi.
pub(crate) const MAX_ENTRIES: u64 = 1 << 16;

/// Blocchi liberi. Con FAT32 contarli richiederebbe troppo tempo: vale il numero indicato dal disco, che può
/// non essere esatto.
pub(crate) fn count_free(blocks: &mut Blocks<impl Disk>, layout: &Layout) -> Result<u64, Error> {
    let clusters = blocks.area.clusters;
    if let Some(sector) = layout.summary {
        let free = layout::free_clusters(blocks.sector(sector)?);
        return Ok(free.filter(|free| *free <= clusters).unwrap_or(0).into());
    }
    count_exactly(blocks)
}

/// Blocchi liberi secondo la tabella.
pub(crate) fn count_exactly(blocks: &mut Blocks<impl Disk>) -> Result<u64, Error> {
    let mut free = 0;
    for cluster in 0..blocks.area.clusters {
        free += u64::from(blocks.link(FIRST + cluster)? == 0);
    }
    Ok(free)
}

/// Primo elemento a partire da questa posizione.
pub(crate) fn find_from(
    blocks: &mut Blocks<impl Disk>,
    place: Place,
    mut index: u64,
) -> Result<Option<Found>, Error> {
    let mut long = LongName::default();
    let mut start = index;
    while index < MAX_ENTRIES {
        let Some(sector) = blocks.directory_sector(place, index / ENTRIES)? else {
            return Ok(None);
        };
        let entry = Entry::read(blocks.sector(sector)?, (index % ENTRIES) as usize);
        if entry.is_end() {
            return Ok(None);
        }
        if entry.is_name() {
            if long.add(&entry) {
                start = index;
            }
        } else if entry.is_used() {
            let name = long.finish(&entry).unwrap_or_else(|| {
                start = index;
                Text::default()
            });
            let node = Node(sector * ENTRIES + index % ENTRIES);
            return Ok(Some(Found {
                info: entry.info(node),
                name,
                short: Some(entry.short_name()),
                start,
                next: index + 1,
            }));
        } else {
            long = LongName::default();
        }
        index += 1;
    }
    Ok(None)
}

/// Nome del disco, se è tra i primi elementi della cartella principale.
pub(crate) fn volume_name(
    blocks: &mut Blocks<impl Disk>,
    layout: &Layout,
) -> Result<Option<String>, Error> {
    for index in 0..NAME_LIMIT {
        let Some(sector) = blocks.directory_sector(layout.root(), index / ENTRIES)? else {
            break;
        };
        let entry = Entry::read(blocks.sector(sector)?, (index % ENTRIES) as usize);
        if entry.is_end() {
            break;
        }
        if let Some(name) = entry.volume_name() {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

/// Elemento descritto in questa posizione del disco.
pub(crate) fn element(
    blocks: &mut Blocks<impl Disk>,
    layout: &Layout,
    node: Node,
) -> Result<Element, Error> {
    let entry = read_entry(blocks, layout, node)?;
    let info = entry.info(node);
    Ok(Element {
        info,
        chain: Chain::linked(entry.first()),
        written: info.length,
        is_protected: entry.is_protected(),
    })
}

/// Descrizione in questa posizione del disco.
pub(crate) fn read_entry(
    blocks: &mut Blocks<impl Disk>,
    layout: &Layout,
    node: Node,
) -> Result<Entry, Error> {
    let sector = node.0 / ENTRIES;
    if !(layout.root_start..blocks.area.end()).contains(&sector) {
        return Err(Error::Invalid);
    }
    let entry = Entry::read(blocks.sector(sector)?, (node.0 % ENTRIES) as usize);
    if entry.is_end() || entry.is_name() || !entry.is_used() {
        return Err(Error::Invalid);
    }
    Ok(entry)
}
