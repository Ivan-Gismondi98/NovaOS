//! Elenchi delle cartelle.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;

use crate::layout::{put_u16, put_u32, u16_at, u32_at};
use crate::sum::sum;

const HEADER: usize = 8;
/// Finto elemento con la somma, alla fine del blocco.
const SEAL: usize = 12;
const SEAL_KIND: u8 = 0xde;
/// Posizione dell'indice nel primo blocco, dopo `.` e `..`.
const ROOT: usize = 0x18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry<'a> {
    pub(crate) at: usize,
    pub(crate) number: u32,
    pub(crate) name: &'a [u8],
    pub(crate) kind: u8,
    space: usize,
}

/// Elementi di un blocco. `None` se la struttura non è valida.
pub(crate) fn entries(data: &[u8], has_sum: bool) -> Option<Vec<Entry<'_>>> {
    let end = data.len() - if has_sum { SEAL } else { 0 };
    let mut found = Vec::new();
    let mut at = 0;
    while at < end {
        let entry = &data[at..end];
        if entry.len() < SEAL {
            return None;
        }
        let space = usize::from(u16_at(entry, 4));
        let length = usize::from(entry[6]);
        let number = u32_at(entry, 0);
        if space < SEAL
            || !space.is_multiple_of(4)
            || space > entry.len()
            || HEADER + length > space
        {
            return None;
        }
        let name = &entry[HEADER..HEADER + length];
        if number != 0 && (name.is_empty() || name.contains(&0) || name.contains(&b'/')) {
            return None;
        }
        found.push(Entry {
            at,
            number,
            name,
            kind: entry[7],
            space,
        });
        at += space;
    }
    (!has_sum || has_seal(data)).then_some(found)
}

/// Elementi che si leggono ancora in un blocco, fino al primo non valido.
pub(crate) fn readable(data: &[u8]) -> Vec<Entry<'_>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(entry) = data.get(at..).filter(|entry| entry.len() >= SEAL) {
        let space = usize::from(u16_at(entry, 4));
        let length = usize::from(entry[6]);
        if space < SEAL
            || !space.is_multiple_of(4)
            || space > entry.len()
            || HEADER + length > space
        {
            break;
        }
        let number = u32_at(entry, 0);
        let name = &entry[HEADER..HEADER + length];
        if number != 0 {
            if name.is_empty() || name.contains(&0) || name.contains(&b'/') {
                break;
            }
            if !matches!(name, b"." | b"..") {
                found.push(Entry {
                    at,
                    number,
                    name,
                    kind: entry[7],
                    space,
                });
            }
        }
        at += space;
    }
    found
}

/// Blocchi di una cartella con questi elementi, numero, tipo e nome, preceduti da quelli che indicano la cartella
/// stessa e quella superiore.
pub(crate) fn build(
    (number, parent): (u32, u32),
    names: &[(u32, u8, Vec<u8>)],
    size: usize,
    seed: Option<u32>,
) -> Vec<Vec<u8>> {
    const FOLDER: u8 = 2;
    let end = size - if seed.is_some() { SEAL } else { 0 };
    let own: [(u32, u8, &[u8]); 2] = [(number, FOLDER, b"."), (parent, FOLDER, b"..")];
    let names = names
        .iter()
        .map(|(number, kind, name)| (*number, *kind, &name[..]));
    let mut blocks = Vec::new();
    let mut data = vec![0; size];
    let (mut at, mut last) = (0, 0);
    let mut close = |mut data: Vec<u8>, last: usize| {
        put_u16(&mut data, last + 4, (end - last) as u16);
        if let Some(seed) = seed {
            put_u16(&mut data, end + 4, SEAL as u16);
            data[end + 7] = SEAL_KIND;
            seal(&mut data, seed);
        }
        blocks.push(data);
    };
    for (number, kind, name) in own.into_iter().chain(names) {
        let space = (HEADER + name.len()).next_multiple_of(4);
        if at + space > end {
            close(core::mem::replace(&mut data, vec![0; size]), last);
            at = 0;
        }
        put_u32(&mut data, at, number);
        put_u16(&mut data, at + 4, space as u16);
        data[at + 6] = name.len() as u8;
        data[at + 7] = kind;
        data[at + HEADER..at + HEADER + name.len()].copy_from_slice(name);
        last = at;
        at += space;
    }
    close(data, last);
    blocks
}

/// Il blocco finisce con il posto per una somma.
pub(crate) fn has_seal(data: &[u8]) -> bool {
    let seal = &data[data.len() - SEAL..];
    u32_at(seal, 0) == 0 && usize::from(u16_at(seal, 4)) == SEAL && seal[6..8] == [0, SEAL_KIND]
}

pub(crate) fn is_intact(data: &[u8], seed: u32) -> bool {
    let end = data.len() - SEAL;
    last(data) == sum(seed, &data[..end])
}

pub(crate) fn seal(data: &mut [u8], seed: u32) {
    let end = data.len();
    let value = sum(seed, &data[..end - SEAL]);
    put_u32(data, end - 4, value);
}

pub(crate) fn set_number(data: &mut [u8], at: usize, number: u32) {
    put_u32(data, at, number);
}

pub(crate) fn set_kind(data: &mut [u8], at: usize, kind: u8) {
    data[at + 7] = kind;
}

/// Aggiunge un elemento nello spazio libero del blocco, se basta.
pub(crate) fn insert(data: &mut [u8], has_sum: bool, number: u32, name: &[u8], kind: u8) -> bool {
    let needed = |length: usize| (HEADER + length).next_multiple_of(4);
    let place = entries(data, has_sum).and_then(|entries| {
        entries.into_iter().find_map(|entry| {
            let busy = match entry.number {
                0 => 0,
                _ => needed(entry.name.len()),
            };
            let left = entry.space - busy;
            (left >= needed(name.len()).max(SEAL)).then_some((entry.at, busy, left))
        })
    });
    let Some((at, busy, left)) = place else {
        return false;
    };
    if busy > 0 {
        put_u16(data, at + 4, busy as u16);
    }
    let entry = &mut data[at + busy..];
    put_u32(entry, 0, number);
    put_u16(entry, 4, left as u16);
    entry[6] = name.len() as u8;
    entry[7] = kind;
    entry[HEADER..HEADER + name.len()].copy_from_slice(name);
    true
}

/// Valori dei nomi che un blocco può contenere: dal primo compreso al secondo escluso. Se il secondo è dispari è
/// compreso anche lui, perché più nomi con lo stesso valore possono stare in due blocchi.
#[derive(Clone, Copy)]
pub(crate) struct Range(u32, u32);

impl Range {
    pub(crate) const fn contains(self, hash: u32) -> bool {
        self.0 & !1 <= hash && (hash < self.1 & !1 || hash == self.1 & !1 && self.1 & 1 == 1)
    }
}

/// Indice di una cartella grande.
pub(crate) struct Index {
    /// Funzione che dà un valore ai nomi.
    pub(crate) kind: u8,
    /// Blocchi dell'indice.
    pub(crate) nodes: BTreeSet<u32>,
    /// Blocchi con i nomi.
    pub(crate) leaves: BTreeMap<u32, Range>,
    /// Blocchi dell'indice con la somma sbagliata, e dove comincia il loro elenco.
    pub(crate) unsealed: Vec<(u32, usize)>,
}

/// Legge l'indice. Ogni blocco della cartella deve comparire una sola volta. `None` se non è valido.
pub(crate) fn index<T>(
    blocks: u32,
    seed: Option<u32>,
    mut read: impl FnMut(u32) -> Result<Vec<u8>, T>,
) -> Result<Option<Index>, T> {
    let root = read(0)?;
    let levels = root[ROOT + 6];
    let is_valid = u16_at(&root, 4) == 12
        && u16_at(&root, 16) as usize == root.len() - 12
        && u32_at(&root, ROOT) == 0
        && root[ROOT + 5] == 8
        && levels <= 2;
    if !is_valid {
        return Ok(None);
    }
    let mut index = Index {
        kind: root[ROOT + 4],
        nodes: BTreeSet::from([0]),
        leaves: BTreeMap::new(),
        unsealed: Vec::new(),
    };
    let mut level = vec![(0, root, ROOT + 8, Range(0, u32::MAX))];
    for depth in 0..=levels {
        let mut next = Vec::new();
        for (number, data, start, range) in level {
            let Some(children) = children(&data, start, seed.is_some(), range) else {
                return Ok(None);
            };
            if seed.is_some_and(|seed| index_sum(&data, start, seed) != last(&data)) {
                index.unsealed.push((number, start));
            }
            for (block, range) in children {
                if block >= blocks
                    || index.nodes.contains(&block)
                    || index.leaves.contains_key(&block)
                {
                    return Ok(None);
                }
                if depth == levels {
                    index.leaves.insert(block, range);
                    continue;
                }
                index.nodes.insert(block);
                let data = read(block)?;
                if u32_at(&data, 0) != 0 || u16_at(&data, 4) as usize != data.len() || data[6] != 0
                {
                    return Ok(None);
                }
                next.push((block, data, HEADER, range));
            }
        }
        level = next;
    }
    let is_whole = index.nodes.len() + index.leaves.len() == blocks as usize;
    Ok(is_whole.then_some(index))
}

/// Blocchi indicati da un nodo, con i valori che contengono.
fn children(data: &[u8], start: usize, has_sum: bool, range: Range) -> Option<Vec<(u32, Range)>> {
    let limit = usize::from(u16_at(data, start));
    let count = usize::from(u16_at(data, start + 2));
    let seal = if has_sum { 8 } else { 0 };
    if count == 0 || count > limit || start + limit * 8 + seal != data.len() {
        return None;
    }
    let entry = |index: usize| &data[start + index * 8..][..8];
    // Il primo elemento non ha un valore: al suo posto ci sono i due numeri appena letti.
    let hash = |index: usize| match index {
        0 => range.0,
        index if index == count => range.1,
        _ => u32_at(entry(index), 0),
    };
    let children = (0..count).map(|index| {
        let range = Range(hash(index), hash(index + 1));
        let block = u32_at(entry(index), 4) & 0x0fff_ffff;
        (range.0 & !1 <= range.1).then_some((block, range))
    });
    children.collect()
}

fn last(data: &[u8]) -> u32 {
    u32_at(data, data.len() - 4)
}

fn index_sum(data: &[u8], start: usize, seed: u32) -> u32 {
    let limit = usize::from(u16_at(data, start));
    let count = usize::from(u16_at(data, start + 2));
    let value = sum(seed, &data[..start + count * 8]);
    // Comprende la fine del blocco, con la somma stessa a zero.
    sum(sum(value, &data[start + limit * 8..][..4]), &[0; 4])
}

/// Riscrive la somma di un blocco dell'indice già controllato.
pub(crate) fn seal_index(data: &mut [u8], start: usize, seed: u32) {
    let value = index_sum(data, start, seed);
    let end = data.len();
    put_u32(data, end - 4, value);
}
