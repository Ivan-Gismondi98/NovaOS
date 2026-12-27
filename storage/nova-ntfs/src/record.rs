//! Descrizione di un file: un elenco di attributi, tra cui nomi, date e contenuto.

use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::Error;

use crate::volume::{Layout, long, short, word};

/// Tipi degli attributi che servono.
pub(crate) const INFORMATION: u32 = 0x10;
/// Attributi che stanno in altre descrizioni.
pub(crate) const LIST: u32 = 0x20;
pub(crate) const VOLUME_NAME: u32 = 0x60;
pub(crate) const DATA: u32 = 0x80;
pub(crate) const INDEX_ROOT: u32 = 0x90;
pub(crate) const INDEX_BLOCKS: u32 = 0xa0;
pub(crate) const BITMAP: u32 = 0xb0;
/// Collegamenti e altri elementi speciali.
pub(crate) const REPARSE: u32 = 0xc0;
const END: u32 = u32::MAX;

const COMPRESSED: u16 = 0x00ff;
const ENCRYPTED: u16 = 0x4000;
/// Blocchi in una sola volta: una descrizione può elencarne molti, ma non all'infinito.
const MAX_RUNS: usize = 1 << 18;

/// Nome degli attributi che descrivono una cartella.
pub(crate) const FILES: &[u16] = &[b'$' as u16, b'I' as u16, b'3' as u16, b'0' as u16];

/// Descrizione letta dal disco e già controllata.
pub(crate) struct Record(pub(crate) Vec<u8>);

impl Record {
    pub(crate) fn is_used(&self) -> Result<bool, Error> {
        Ok(short(&self.0, 22)? & 1 != 0)
    }

    pub(crate) fn is_directory(&self) -> Result<bool, Error> {
        Ok(short(&self.0, 22)? & 2 != 0)
    }

    /// Quante volte questo posto della tabella è stato usato.
    pub(crate) fn sequence(&self) -> Result<u16, Error> {
        short(&self.0, 16)
    }

    /// Descrizione principale, se questa ne contiene solo il seguito. Zero se è la principale.
    pub(crate) fn base(&self) -> Result<u64, Error> {
        long(&self.0, 32)
    }

    pub(crate) fn attributes(&self) -> Result<Attributes<'_>, Error> {
        let start = usize::from(short(&self.0, 20)?);
        let end = word(&self.0, 24)? as usize;
        let data = self.0.get(start..end).ok_or(Error::Damaged)?;
        Ok(Attributes(data))
    }

    /// Primo attributo con questo tipo e questo nome.
    pub(crate) fn find(&self, kind: u32, name: &[u16]) -> Result<Option<Attribute<'_>>, Error> {
        for attribute in self.attributes()? {
            let attribute = attribute?;
            if attribute.kind == kind && attribute.has_name(name)? {
                return Ok(Some(attribute));
            }
        }
        Ok(None)
    }
}

pub(crate) struct Attributes<'a>(&'a [u8]);

impl<'a> Attributes<'a> {
    fn read(&mut self) -> Result<Option<Attribute<'a>>, Error> {
        let kind = word(self.0, 0)?;
        if kind == END {
            return Ok(None);
        }
        let length = word(self.0, 4)? as usize;
        if length < 24 || !length.is_multiple_of(8) {
            return Err(Error::Damaged);
        }
        let (data, rest) = self.0.split_at_checked(length).ok_or(Error::Damaged)?;
        self.0 = rest;
        Ok(Some(Attribute { kind, data }))
    }
}

impl<'a> Iterator for Attributes<'a> {
    type Item = Result<Attribute<'a>, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        let result = self.read().transpose();
        if !matches!(result, Some(Ok(_))) {
            // Dopo un errore non si sa dove cominci il successivo.
            self.0 = &[0xff; 4];
        }
        result
    }
}

pub(crate) struct Attribute<'a> {
    pub(crate) kind: u32,
    data: &'a [u8],
}

/// Blocchi vicini di un contenuto. Senza una posizione valgono zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    /// Posizione nel contenuto.
    pub(crate) start: u64,
    pub(crate) count: u64,
    /// Posizione nel volume.
    pub(crate) place: Option<u64>,
}

/// Contenuto fuori dalla descrizione.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Extents {
    pub(crate) runs: Vec<Run>,
    pub(crate) length: u64,
    /// Byte già scritti: quelli che seguono valgono zero.
    pub(crate) written: u64,
    pub(crate) coding: Coding,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Coding {
    #[default]
    Plain,
    /// Compresso a gruppi di [`UNIT`] blocchi.
    Compressed,
    /// Cifrato, o compresso in un modo non previsto dal formato.
    Unknown,
}

/// Blocchi che si comprimono insieme.
pub(crate) const UNIT: u64 = 16;

#[derive(Clone, Debug)]
pub(crate) enum Content {
    /// Contenuto piccolo, conservato nella descrizione.
    Inside(Vec<u8>),
    Outside(Extents),
}

impl Content {
    /// Inizio della tabella, prima di averne letto la descrizione.
    pub(crate) fn first_record(layout: &Layout) -> Self {
        let record = layout.record as u64;
        Self::Outside(Extents {
            runs: vec![Run {
                start: 0,
                count: record.div_ceil(layout.cluster),
                place: Some(layout.table),
            }],
            length: record,
            written: record,
            coding: Coding::Plain,
        })
    }

    pub(crate) fn length(&self) -> u64 {
        match self {
            Self::Inside(data) => data.len() as u64,
            Self::Outside(extents) => extents.length,
        }
    }

    /// Controlla che i blocchi bastino, e che siano nel volume.
    pub(crate) fn check(self, layout: &Layout) -> Result<Self, Error> {
        if let Self::Outside(extents) = &self {
            let end = extents.runs.last().map_or(0, |run| run.start + run.count);
            let is_valid = extents.length <= end.saturating_mul(layout.cluster);
            if !is_valid || extents.written > extents.length {
                return Err(Error::Damaged);
            }
            for run in &extents.runs {
                if let Some(place) = run.place {
                    layout.check(place, run.count)?;
                }
            }
        }
        Ok(self)
    }
}

impl<'a> Attribute<'a> {
    /// Numero dell'attributo, unico nella sua descrizione.
    pub(crate) fn number(&self) -> Result<u16, Error> {
        short(self.data, 14)
    }

    fn has_name(&self, name: &[u16]) -> Result<bool, Error> {
        let length = usize::from(self.data[9]);
        let start = usize::from(short(self.data, 10)?);
        let data = self.data.get(start..start + length * 2);
        Ok(units(data.ok_or(Error::Damaged)?).eq(name.iter().copied()))
    }

    fn is_outside(&self) -> bool {
        self.data[8] != 0
    }

    /// Contenuto conservato nella descrizione.
    pub(crate) fn inside(&self) -> Result<&'a [u8], Error> {
        if self.is_outside() {
            return Err(Error::Damaged);
        }
        let length = word(self.data, 16)? as usize;
        let start = usize::from(short(self.data, 20)?);
        let data = self.data.get(start..).and_then(|data| data.get(..length));
        data.ok_or(Error::Damaged)
    }

    /// Aggiunge questo attributo al contenuto già letto: un file molto diviso ne ha più di uno.
    pub(crate) fn add_to(&self, content: &mut Option<Content>) -> Result<(), Error> {
        if !self.is_outside() {
            if content.is_some() {
                return Err(Error::Damaged);
            }
            *content = Some(Content::Inside(self.inside()?.into()));
            return Ok(());
        }
        let start = long(self.data, 16)?;
        if start == 0 {
            if content.is_some() {
                return Err(Error::Damaged);
            }
            let flags = short(self.data, 12)?;
            let exponent = short(self.data, 34)?;
            let coding = match (flags & ENCRYPTED != 0, flags & COMPRESSED != 0, exponent) {
                (false, false, _) => Coding::Plain,
                (false, true, 4) => Coding::Compressed,
                _ => Coding::Unknown,
            };
            *content = Some(Content::Outside(Extents {
                runs: Vec::new(),
                length: long(self.data, 48)?,
                written: long(self.data, 56)?,
                coding,
            }));
        }
        let Some(Content::Outside(extents)) = content else {
            return Err(Error::Damaged);
        };
        let end = extents.runs.last().map_or(0, |run| run.start + run.count);
        if start != end {
            return Err(Error::Damaged);
        }
        let list = usize::from(short(self.data, 32)?);
        let list = self.data.get(list..).ok_or(Error::Damaged)?;
        read_runs(list, &mut extents.runs)
    }
}

/// Caratteri di un nome.
pub(crate) fn units(data: &[u8]) -> impl Iterator<Item = u16> + Clone + '_ {
    data.as_chunks().0.iter().copied().map(u16::from_le_bytes)
}

/// Interpreta un elenco di blocchi, che continua quello già letto. Ogni voce indica quanti sono e quanto distano dai
/// precedenti, con numeri di lunghezza variabile.
fn read_runs(mut list: &[u8], runs: &mut Vec<Run>) -> Result<(), Error> {
    let mut start = runs.last().map_or(0, |run| run.start + run.count);
    let mut place = 0_i64;
    while let Some((&sizes, rest)) = list.split_first()
        && sizes != 0
    {
        let (count_size, place_size) = (usize::from(sizes & 0xf), usize::from(sizes >> 4));
        let (count, rest) = rest.split_at_checked(count_size).ok_or(Error::Damaged)?;
        let (distance, rest) = rest.split_at_checked(place_size).ok_or(Error::Damaged)?;
        let count = signed(count)?;
        let end = u64::try_from(count)
            .ok()
            .and_then(|count| start.checked_add(count));
        let end = end.filter(|end| *end > start && i64::try_from(*end).is_ok());
        let end = end.ok_or(Error::Damaged)?;
        let mut run = Run {
            start,
            count: end - start,
            place: None,
        };
        if place_size > 0 {
            place = place.checked_add(signed(distance)?).ok_or(Error::Damaged)?;
            run.place = Some(u64::try_from(place).map_err(|_| Error::Damaged)?);
        }
        if runs.len() >= MAX_RUNS {
            return Err(Error::TooLarge);
        }
        runs.try_reserve(1).map_err(|_| Error::Memory)?;
        runs.push(run);
        (start, list) = (end, rest);
    }
    Ok(())
}

/// Numero con segno, da uno a otto byte.
fn signed(bytes: &[u8]) -> Result<i64, Error> {
    let last = bytes.last().ok_or(Error::Damaged)?;
    let mut value = [if *last >= 0x80 { 0xff } else { 0 }; 8];
    value
        .get_mut(..bytes.len())
        .ok_or(Error::Damaged)?
        .copy_from_slice(bytes);
    Ok(i64::from_le_bytes(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_are_relative_to_the_previous_ones() {
        let mut runs = Vec::new();
        // 24 blocchi da 0x5634, 16 vuoti, 1 all'indietro.
        let list = [0x21, 0x18, 0x34, 0x56, 0x01, 0x10, 0x11, 0x01, 0xff, 0];
        read_runs(&list, &mut runs).unwrap();
        let run = |start, count, place| Run {
            start,
            count,
            place,
        };
        let expected = vec![
            run(0, 24, Some(0x5634)),
            run(24, 16, None),
            run(40, 1, Some(0x5633)),
        ];
        assert_eq!(runs, expected);
        // Il seguito in un'altra descrizione riparte da zero.
        read_runs(&[0x11, 2, 5, 0], &mut runs).unwrap();
        assert_eq!(runs.last(), Some(&run(41, 2, Some(5))));
    }

    #[test]
    fn impossible_runs_are_refused() {
        for list in [
            &[0x11, 0x01][..],
            &[0x10, 0x01],
            &[0x11, 0x00, 0x01],
            &[0x11, 0xff, 0x01],
            &[0x11, 0x01, 0xff],
            &[0x91, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 1],
            &[
                0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f, 0x01, 0x01,
            ],
        ] {
            assert_eq!(
                read_runs(list, &mut Vec::new()),
                Err(Error::Damaged),
                "{list:x?}"
            );
        }
    }
}
