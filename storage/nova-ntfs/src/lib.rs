//! Lettura di NTFS, il filesystem dei dischi preparati con Windows.
//!
//! Offre l'interfaccia comune [`nova_vfs::FileSystem`], in sola lettura: per scrivere bisogna aggiornare anche il
//! registro delle modifiche, che Microsoft non documenta. Un volume non chiuso da Windows si legge com'è, senza le
//! modifiche rimaste nel registro.
//!
//! Il disco può essere danneggiato o preparato da altri. Ogni valore si controlla prima dell'uso, e nessun elenco si
//! segue più a lungo di quanto il formato permetta.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod compression;
mod directory;
mod record;
mod volume;

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use nova_vfs::{
    Disk, Error, FileSystem, Info, Kind, MAX_NAME, Name, Node, Position, SECTOR, Space,
};

use directory::{Directory, is_reserved, number};
use record::{
    BITMAP, Content, DATA, FILES, INDEX_BLOCKS, INDEX_ROOT, INFORMATION, LIST, REPARSE, Record,
    VOLUME_NAME,
};
use volume::{Layout, Volume, buffer, long, restore, short, word};

/// Elementi del formato, sempre negli stessi posti della tabella.
const TABLE: u64 = 0;
const DESCRIPTION: u64 = 3;
const ROOT: u64 = 5;
const USED_BLOCKS: u64 = 6;
const UPPER_CASE: u64 = 10;

/// Windows non crea elenchi di attributi più grandi.
const MAX_LIST: u64 = 256 << 10;
/// Secondi tra il 1601, inizio delle date di Windows, e il 1970.
const EPOCH: u64 = 11_644_473_600;

pub struct NtfsFileSystem<D> {
    volume: Volume<D>,
    table: Content,
    /// Maiuscola di ogni carattere, scelta quando il volume è stato creato: da essa dipende l'ordine dei nomi.
    upper: Vec<u16>,
    root: Node,
    /// Byte liberi.
    free: u64,
    /// Ultimo elemento usato: chi legge un file lo fa a pezzi.
    last: Option<Rc<Element>>,
}

struct Element {
    info: Info,
    body: Body,
}

enum Body {
    File(Content),
    Directory(Directory),
    Other,
}

/// Indica se un disco contiene questo formato.
pub fn is_present(disk: &mut impl Disk) -> Result<bool, Error> {
    let mut first = [0; SECTOR];
    disk.read(0, &mut first).map_err(|_| Error::Device)?;
    Ok(Layout::is_present(&first))
}

/// Nome del volume, vuoto se non ne ha. Legge pochi settori.
pub fn volume_name(disk: impl Disk) -> Result<String, Error> {
    let mut files = NtfsFileSystem::open(disk)?;
    let record = files.record(DESCRIPTION)?;
    let name = record.find(VOLUME_NAME, &[])?;
    let units = name.map(|name| name.inside()).transpose()?;
    let units = record::units(units.unwrap_or_default());
    Ok(char::decode_utf16(units)
        .map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect())
}

impl<D: Disk> NtfsFileSystem<D> {
    pub fn mount(disk: D) -> Result<Self, Error> {
        let mut files = Self::open(disk)?;
        files.read_upper()?;
        let root = files.record(ROOT)?;
        files.root = Node(ROOT | u64::from(root.sequence()?) << 48);
        files.free = files.count_free()?;
        Ok(files)
    }

    /// Trova la tabella, senza la quale non si legge nulla.
    fn open(mut disk: D) -> Result<Self, Error> {
        let mut first = [0; SECTOR];
        disk.read(0, &mut first).map_err(|_| Error::Device)?;
        let layout = Layout::read(&first, disk.sectors())?;
        let mut files = Self {
            volume: Volume::new(disk, layout),
            table: Content::first_record(&layout),
            upper: Vec::new(),
            root: Node(ROOT),
            free: 0,
            last: None,
        };
        files.open_table()?;
        Ok(files)
    }

    /// La tabella descrive anche sé stessa: il primo elemento dice dove si trova almeno il suo inizio.
    fn open_table(&mut self) -> Result<(), Error> {
        let record = self.record(TABLE)?;
        let mut start = None;
        let data = record.find(DATA, &[])?.ok_or(Error::Damaged)?;
        data.add_to(&mut start)?;
        self.table = start.ok_or(Error::Damaged)?;
        self.table = self.required(&record, TABLE, DATA)?;
        Ok(())
    }

    fn read_upper(&mut self) -> Result<(), Error> {
        let record = self.record(UPPER_CASE)?;
        let content = self.required(&record, UPPER_CASE, DATA)?;
        let mut data = buffer(2 << 16)?;
        if content.length() != data.len() as u64 {
            return Err(Error::Damaged);
        }
        self.volume.content(&content, 0, &mut data)?;
        self.upper
            .try_reserve_exact(1 << 16)
            .map_err(|_| Error::Memory)?;
        self.upper.extend(record::units(&data));
        Ok(())
    }

    fn count_free(&mut self) -> Result<u64, Error> {
        let record = self.record(USED_BLOCKS)?;
        let content = self.required(&record, USED_BLOCKS, DATA)?;
        let clusters = self.volume.layout.clusters;
        let mut data = buffer(64 << 10)?;
        let mut used = 0;
        let mut position = 0;
        while position < clusters / 8 {
            let left = clusters / 8 - position;
            let length = left.min(data.len() as u64) as usize;
            self.volume
                .content(&content, position, &mut data[..length])?;
            let (words, rest) = data[..length].as_chunks();
            used += words
                .iter()
                .map(|word| u64::from(u64::from_ne_bytes(*word).count_ones()))
                .sum::<u64>();
            used += rest
                .iter()
                .map(|byte| u64::from(byte.count_ones()))
                .sum::<u64>();
            position += length as u64;
        }
        if !clusters.is_multiple_of(8) {
            let mut last = [0];
            self.volume.content(&content, position, &mut last)?;
            used += u64::from((last[0] & ((1 << (clusters % 8)) - 1)).count_ones());
        }
        Ok((clusters - used) * self.volume.layout.cluster)
    }

    /// Legge un posto della tabella, purché sia in uso.
    fn record(&mut self, number: u64) -> Result<Record, Error> {
        let size = self.volume.layout.record;
        let position = number.checked_mul(size as u64).ok_or(Error::NotFound)?;
        let end = position.checked_add(size as u64);
        if end.is_none_or(|end| end > self.table.length()) {
            return Err(Error::NotFound);
        }
        let mut data = buffer(size)?;
        self.volume.content(&self.table, position, &mut data)?;
        restore(&mut data, b"FILE")?;
        let record = Record(data);
        if !record.is_used()? {
            return Err(Error::NotFound);
        }
        Ok(record)
    }

    fn required(&mut self, record: &Record, number: u64, kind: u32) -> Result<Content, Error> {
        let content = self.gather(record, number, kind, &[])?;
        content.ok_or(Error::Damaged)
    }

    /// Riunisce un contenuto, che può essere descritto in più posti della tabella.
    fn gather(
        &mut self,
        record: &Record,
        number: u64,
        kind: u32,
        name: &[u16],
    ) -> Result<Option<Content>, Error> {
        let mut content = None;
        let Some(list) = record.find(LIST, &[])? else {
            if let Some(attribute) = record.find(kind, name)? {
                attribute.add_to(&mut content)?;
            }
            return content
                .map(|content| content.check(&self.volume.layout))
                .transpose();
        };
        let mut places = None;
        list.add_to(&mut places)?;
        let places = places.ok_or(Error::Damaged)?;
        if places.length() > MAX_LIST {
            return Err(Error::Damaged);
        }
        let mut data = buffer(places.length() as usize)?;
        self.volume.content(&places, 0, &mut data)?;

        let mut other: Option<(u64, Record)> = None;
        let mut rest = &data[..];
        while !rest.is_empty() {
            let length = usize::from(short(rest, 4)?);
            if length < 26 {
                return Err(Error::Damaged);
            }
            let (item, next) = rest.split_at_checked(length).ok_or(Error::Damaged)?;
            rest = next;
            let start = usize::from(item[7]);
            let text = item.get(start..start + usize::from(item[6]) * 2);
            let is_name = record::units(text.ok_or(Error::Damaged)?).eq(name.iter().copied());
            if word(item, 0)? != kind || !is_name {
                continue;
            }
            let place = long(item, 16)? & 0xffff_ffff_ffff;
            let source = if place == number {
                record
            } else {
                if other.as_ref().is_none_or(|(other, _)| *other != place) {
                    let found = self.record(place)?;
                    if found.base()? & 0xffff_ffff_ffff != number {
                        return Err(Error::Damaged);
                    }
                    other = Some((place, found));
                }
                let (_, found) = other.as_ref().ok_or(Error::Damaged)?;
                found
            };
            let id = short(item, 24)?;
            let mut added = false;
            for attribute in source.attributes()? {
                let attribute = attribute?;
                if attribute.kind == kind && attribute.number()? == id {
                    attribute.add_to(&mut content)?;
                    added = true;
                    break;
                }
            }
            if !added {
                return Err(Error::Damaged);
            }
        }
        content
            .map(|content| content.check(&self.volume.layout))
            .transpose()
    }

    fn element(&mut self, node: Node) -> Result<Rc<Element>, Error> {
        if let Some(last) = &self.last
            && last.info.node == node
        {
            return Ok(last.clone());
        }
        if is_reserved(node) && node != self.root {
            return Err(Error::NotFound);
        }
        let place = number(node);
        let record = self.record(place)?;
        if u64::from(record.sequence()?) != node.0 >> 48 || record.base()? != 0 {
            return Err(Error::NotFound);
        }
        let information = record.find(INFORMATION, &[])?.ok_or(Error::Damaged)?;
        let modified = long(information.inside()?, 8)? / 10_000_000;
        let mut info = Info {
            node,
            kind: Kind::Other,
            length: 0,
            modified: modified.saturating_sub(EPOCH),
        };
        let body = if self.gather(&record, place, REPARSE, &[])?.is_some() {
            Body::Other
        } else if record.is_directory()? {
            info.kind = Kind::Directory;
            let root = self.gather(&record, place, INDEX_ROOT, FILES)?;
            let blocks = self.gather(&record, place, INDEX_BLOCKS, FILES)?;
            let bitmap = self.gather(&record, place, BITMAP, FILES)?;
            let root = root.ok_or(Error::Damaged)?;
            let directory = Directory::new(&mut self.volume, &root, blocks, bitmap.as_ref())?;
            Body::Directory(directory)
        } else {
            info.kind = Kind::File;
            let content = self.required(&record, place, DATA)?;
            info.length = content.length();
            Body::File(content)
        };
        let element = Rc::new(Element { info, body });
        self.last = Some(element.clone());
        Ok(element)
    }
}

impl<D: Disk> FileSystem for NtfsFileSystem<D> {
    fn root(&self) -> Node {
        self.root
    }

    fn space(&self) -> Space {
        let layout = &self.volume.layout;
        Space {
            total: layout.clusters * layout.cluster,
            free: self.free,
        }
    }

    fn info(&mut self, node: Node) -> Result<Info, Error> {
        Ok(self.element(node)?.info)
    }

    fn find(&mut self, directory: Node, name: Name<'_>) -> Result<Info, Error> {
        let element = self.element(directory)?;
        let Body::Directory(directory) = &element.body else {
            return Err(Error::NotDirectory);
        };
        let name = str::from_utf8(name.bytes()).map_err(|_| Error::NotFound)?;
        let node = directory.find(&mut self.volume, &self.upper, name)?;
        let node = node.filter(|node| !is_reserved(*node));
        self.info(node.ok_or(Error::NotFound)?)
    }

    fn list(
        &mut self,
        directory: Node,
        position: Position,
        visit: &mut dyn FnMut(Name<'_>, Node, Kind) -> bool,
    ) -> Result<Position, Error> {
        let element = self.element(directory)?;
        let Body::Directory(directory) = &element.body else {
            return Err(Error::NotDirectory);
        };
        let start = match position {
            Position::Start => [0; 2],
            Position::At(position) => position,
            Position::End => return Ok(Position::End),
        };
        let mut visit = |entry: &directory::Entry<'_>| {
            let name = &mut [0; MAX_NAME];
            let name = entry.text(name);
            name.is_none_or(|name| visit(name, entry.node, entry.kind))
        };
        let next = directory.list(&mut self.volume, start, &mut visit)?;
        Ok(next.map_or(Position::End, Position::At))
    }

    fn create(&mut self, _: Node, _: Name<'_>, _: Kind) -> Result<Info, Error> {
        Err(Error::ReadOnly)
    }

    fn remove(&mut self, _: Node, _: Name<'_>) -> Result<Option<Node>, Error> {
        Err(Error::ReadOnly)
    }

    fn rename(&mut self, _: (Node, Name<'_>), _: (Node, Name<'_>)) -> Result<Option<Node>, Error> {
        Err(Error::ReadOnly)
    }

    fn release(&mut self, _: Node) -> Result<(), Error> {
        Err(Error::ReadOnly)
    }

    fn read(&mut self, node: Node, position: u64, target: &mut [u8]) -> Result<usize, Error> {
        let element = self.element(node)?;
        let content = match &element.body {
            Body::File(content) => content,
            Body::Directory(_) => return Err(Error::IsDirectory),
            Body::Other => return Err(Error::Unsupported),
        };
        let left = element.info.length.saturating_sub(position);
        let length = usize::try_from(left).map_or(target.len(), |left| left.min(target.len()));
        if length > 0 {
            self.volume
                .content(content, position, &mut target[..length])?;
        }
        Ok(length)
    }

    fn write(&mut self, _: Node, _: u64, _: &[u8]) -> Result<(), Error> {
        Err(Error::ReadOnly)
    }

    fn set_length(&mut self, _: Node, _: u64) -> Result<(), Error> {
        Err(Error::ReadOnly)
    }

    fn sync(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
