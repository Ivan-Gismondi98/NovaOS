//! Cartelle: un albero di nomi ordinati. La radice è nella descrizione, il resto in blocchi numerati.

use alloc::vec::Vec;
use core::cmp::Ordering;

use nova_vfs::{Disk, Error, Kind, MAX_NAME, Name, Node};

use crate::record::{Content, units};
use crate::volume::{Volume, buffer, long, restore, short, word};

/// Gli attributi ordinati sono nomi di file.
const NAMES: u32 = 0x30;
/// L'elemento ha un ramo che lo precede.
const HAS_BRANCH: u16 = 1;
/// Fine di un gruppo di elementi: non ha un nome.
const IS_LAST: u16 = 2;
const IS_REPARSE: u32 = 0x400;
const IS_DIRECTORY: u32 = 0x1000_0000;
/// Nome breve, in aggiunta a quello vero.
const SHORT_ONLY: u8 = 2;
/// I primi elementi del volume servono al formato stesso.
const RESERVED: u64 = 24;
/// Rami da attraversare al massimo.
const MAX_DEPTH: u32 = 32;
const MAX_BITMAP: u64 = 1 << 20;

pub(crate) struct Directory {
    /// Primo gruppo di elementi.
    root: Vec<u8>,
    blocks: Option<Content>,
    /// Blocchi in uso, un bit ciascuno.
    used: Vec<u8>,
    /// Byte di un blocco e unità con cui sono numerati.
    size: usize,
    step: u64,
}

pub(crate) struct Entry<'a> {
    pub(crate) node: Node,
    pub(crate) kind: Kind,
    name: &'a [u8],
    is_short: bool,
    branch: Option<u64>,
    is_last: bool,
}

impl Entry<'_> {
    /// Nome da mostrare. Manca se è riservato, solo breve o non valido. Se è troppo lungo per NOVA OS si accorcia, e i
    /// caratteri che non esistono si sostituiscono.
    pub(crate) fn text<'b>(&self, buffer: &'b mut [u8; MAX_NAME]) -> Option<Name<'b>> {
        if self.is_last || self.is_short || is_reserved(self.node) {
            return None;
        }
        let mut length = 0;
        for character in char::decode_utf16(units(self.name)) {
            let character = character.unwrap_or(char::REPLACEMENT_CHARACTER);
            let end = length + character.len_utf8();
            let Some(target) = buffer.get_mut(length..end) else {
                break;
            };
            character.encode_utf8(target);
            length = end;
        }
        Name::new(&buffer[..length]).ok()
    }
}

/// Gli elementi del formato, radice compresa, non si mostrano.
pub(crate) fn is_reserved(node: Node) -> bool {
    number(node) < RESERVED
}

/// Posto di un elemento nella tabella. Il resto del numero dice quante volte è stato riusato.
pub(crate) fn number(node: Node) -> u64 {
    node.0 & 0xffff_ffff_ffff
}

/// Primo elemento di un gruppo, dopo la sua intestazione.
fn entries(data: &[u8]) -> Result<&[u8], Error> {
    let start = word(data, 0)? as usize;
    let end = word(data, 4)? as usize;
    data.get(start..end).ok_or(Error::Damaged)
}

/// Legge un elemento e restituisce anche i byte che occupa.
fn read_entry(data: &[u8]) -> Result<(Entry<'_>, usize), Error> {
    let length = usize::from(short(data, 8)?);
    let flags = short(data, 12)?;
    if length < 16 || !length.is_multiple_of(8) {
        return Err(Error::Damaged);
    }
    let data = data.get(..length).ok_or(Error::Damaged)?;
    let is_last = flags & IS_LAST != 0;
    let branch = (flags & HAS_BRANCH != 0).then(|| long(data, length - 8));
    let mut entry = Entry {
        node: Node(long(data, 0)?),
        kind: Kind::File,
        name: &[],
        is_short: false,
        branch: branch.transpose()?,
        is_last,
    };
    if !is_last {
        let flags = word(data, 72)?;
        entry.kind = match (flags & IS_REPARSE != 0, flags & IS_DIRECTORY != 0) {
            (true, _) => Kind::Other,
            (false, true) => Kind::Directory,
            (false, false) => Kind::File,
        };
        let [count, space] = short(data, 80)?.to_le_bytes();
        let name = data.get(82..82 + usize::from(count) * 2);
        entry.name = name.ok_or(Error::Damaged)?;
        entry.is_short = space == SHORT_ONLY;
    }
    Ok((entry, length))
}

impl Directory {
    pub(crate) fn new<D: Disk>(
        volume: &mut Volume<D>,
        root: &Content,
        blocks: Option<Content>,
        bitmap: Option<&Content>,
    ) -> Result<Self, Error> {
        let Content::Inside(root) = root else {
            return Err(Error::Damaged);
        };
        let size = word(root, 8)?;
        if word(root, 0)? != NAMES || !size.is_power_of_two() || !(512..=65536).contains(&size) {
            return Err(Error::Damaged);
        }
        let cluster = volume.layout.cluster;
        let step = if cluster <= size.into() { cluster } else { 512 };
        let mut used = Vec::new();
        if let Some(blocks) = &blocks {
            let count = blocks.length() / u64::from(size);
            let bitmap = bitmap.ok_or(Error::Damaged)?;
            let length = count.div_ceil(8).min(bitmap.length());
            if length > MAX_BITMAP {
                return Err(Error::TooLarge);
            }
            used = buffer(length as usize)?;
            volume.content(bitmap, 0, &mut used)?;
        }
        let root = root.get(16..).ok_or(Error::Damaged)?.to_vec();
        entries(&root)?;
        Ok(Self {
            root,
            blocks,
            used,
            size: size as usize,
            step,
        })
    }

    /// Legge un blocco, indicato con il numero che usano i rami.
    fn block<D: Disk>(&self, volume: &mut Volume<D>, number: u64) -> Result<Vec<u8>, Error> {
        let blocks = self.blocks.as_ref().ok_or(Error::Damaged)?;
        let position = number.checked_mul(self.step).ok_or(Error::Damaged)?;
        let mut data = buffer(self.size)?;
        volume.content(blocks, position, &mut data)?;
        restore(&mut data, b"INDX")?;
        if long(&data, 16)? != number {
            return Err(Error::Damaged);
        }
        data.drain(..24);
        entries(&data)?;
        Ok(data)
    }

    /// Consegna gli elementi a partire da una posizione: gruppo, con zero per la radice, e byte nel gruppo. Se `visit`
    /// restituisce falso indica la posizione di quell'elemento.
    pub(crate) fn list<D: Disk>(
        &self,
        volume: &mut Volume<D>,
        [mut group, mut start]: [u64; 2],
        visit: &mut dyn FnMut(&Entry<'_>) -> bool,
    ) -> Result<Option<[u64; 2]>, Error> {
        let count = self.used.len() as u64 * 8;
        while group <= count {
            let block;
            let data = match group.checked_sub(1) {
                None => &self.root,
                Some(index) if self.is_used(index) => {
                    let number = index * (self.size as u64 / self.step);
                    block = self.block(volume, number)?;
                    &block
                }
                Some(_) => {
                    (group, start) = (group + 1, 0);
                    continue;
                }
            };
            let data = entries(data)?;
            let mut position = usize::try_from(start).map_err(|_| Error::Invalid)?;
            loop {
                let (entry, length) = read_entry(data.get(position..).ok_or(Error::Invalid)?)?;
                if entry.is_last {
                    break;
                }
                if !visit(&entry) {
                    return Ok(Some([group, position as u64]));
                }
                position += length;
            }
            (group, start) = (group + 1, 0);
        }
        Ok(None)
    }

    fn is_used(&self, index: u64) -> bool {
        let byte = self.used.get((index / 8) as usize);
        byte.is_some_and(|byte| byte & (1 << (index % 8)) != 0)
    }

    /// Cerca un nome senza distinguere le maiuscole, come Windows. Se ce n'è più d'uno, creati da altri sistemi,
    /// prevale quello identico.
    pub(crate) fn find<D: Disk>(
        &self,
        volume: &mut Volume<D>,
        upper: &[u16],
        name: &str,
    ) -> Result<Option<Node>, Error> {
        let mut similar = None;
        let mut block;
        let mut data = &self.root;
        for _ in 0..MAX_DEPTH {
            let mut rest = entries(data)?;
            let branch = loop {
                let (entry, length) = read_entry(rest)?;
                let order = if entry.is_last {
                    Ordering::Less
                } else {
                    let large = |unit: u16| upper.get(usize::from(unit)).copied().unwrap_or(unit);
                    let found = units(entry.name);
                    let order = name.encode_utf16().map(large).cmp(found.clone().map(large));
                    if order.is_eq() {
                        similar = similar.or(Some(entry.node));
                    }
                    order.then_with(|| name.encode_utf16().cmp(found))
                };
                match order {
                    Ordering::Equal => return Ok(Some(entry.node)),
                    Ordering::Less => break entry.branch,
                    Ordering::Greater => rest = &rest[length..],
                }
            };
            let Some(branch) = branch else {
                if similar.is_none() && is_changed(name) {
                    return self.find_changed(volume, name);
                }
                return Ok(similar);
            };
            block = self.block(volume, branch)?;
            data = &block;
        }
        Err(Error::Damaged)
    }

    /// Cerca un nome tra quelli mostrati.
    fn find_changed<D: Disk>(
        &self,
        volume: &mut Volume<D>,
        name: &str,
    ) -> Result<Option<Node>, Error> {
        let mut found = None;
        self.list(volume, [0; 2], &mut |entry| {
            let text = &mut [0; MAX_NAME];
            if entry
                .text(text)
                .is_some_and(|text| text.bytes() == name.as_bytes())
            {
                found = Some(entry.node);
            }
            found.is_none()
        })?;
        Ok(found)
    }
}

/// Indica se [`Entry::text`] può aver accorciato o cambiato questo nome.
fn is_changed(name: &str) -> bool {
    // Un carattere occupa al massimo quattro byte.
    name.len() > MAX_NAME - 4 || name.contains(char::REPLACEMENT_CHARACTER)
}
