//! Lettura della descrizione dei rapporti.

use crate::MAX_REPORT;

/// Valori diversi che un dispositivo può inviare, al massimo.
pub(crate) const MAX_FIELDS: usize = 24;
/// Rapporti che contengono tasti o pulsanti, al massimo.
pub(crate) const MAX_GROUPS: usize = 4;
const MAX_USAGES: usize = 16;
const MAX_SAVED: usize = 4;
const MAX_DEPTH: usize = 16;

/// Pagine dei significati.
mod page {
    pub(super) const DESKTOP: u16 = 0x01;
    pub(super) const KEYS: u16 = 0x07;
    pub(super) const BUTTONS: u16 = 0x09;
    pub(super) const CONSUMER: u16 = 0x0c;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// La descrizione si interrompe o si contraddice.
    Malformed,
    /// Descrive più valori, o rapporti più lunghi, di quelli previsti.
    TooLarge,
    /// Non è una tastiera né un mouse.
    Unsupported,
}

impl Error {
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Malformed => "descrizione dei dati errata",
            Self::TooLarge => "descrizione dei dati troppo complessa",
            Self::Unsupported => "né tastiera né mouse",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    X,
    Y,
    WheelX,
    WheelY,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Meaning {
    /// Un bit per tasto, dal codice indicato.
    Keys {
        first: u8,
    },
    /// Codici dei tasti premuti; il valore `minimum` corrisponde al tasto `first`.
    PressedKeys {
        first: u8,
    },
    /// Un bit per pulsante, dal numero indicato. Il primo è 1.
    Buttons {
        first: u8,
    },
    Movement(Axis),
    Position(Axis),
}

/// Valori uguali e consecutivi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Field {
    /// Numero del rapporto, zero se il dispositivo ne ha uno solo.
    pub(crate) report: u8,
    /// Posto del rapporto tra quelli con tasti o pulsanti, inferiore a [`MAX_GROUPS`].
    pub(crate) group: u8,
    pub(crate) meaning: Meaning,
    /// Primo bit, escluso il numero del rapporto.
    pub(crate) start: u16,
    /// Bit di ogni valore, da 1 a 32.
    pub(crate) size: u8,
    pub(crate) count: u16,
    pub(crate) minimum: i32,
    pub(crate) maximum: i32,
}

pub(crate) struct Layout {
    pub(crate) fields: [Option<Field>; MAX_FIELDS],
    /// I rapporti cominciano con il proprio numero.
    pub(crate) has_numbers: bool,
    /// Bit del rapporto più lungo, escluso il numero.
    pub(crate) longest: u16,
}

/// Intervallo di significati: pagina, primo e ultimo.
type Usages = (u16, u16, u16);

/// Valori che restano validi fino a una modifica.
#[derive(Clone, Copy, Default)]
struct Global {
    page: u16,
    minimum: i32,
    maximum: i32,
    size: u32,
    count: u32,
    report: u8,
}

/// Valori che valgono solo per l'elemento successivo.
#[derive(Clone, Copy, Default)]
struct Local {
    usages: [Usages; MAX_USAGES],
    count: usize,
    /// Primo significato di un intervallo non ancora concluso.
    first: Option<(u16, u16)>,
}

impl Local {
    fn add(&mut self, usages: Usages) -> Result<(), Error> {
        *self.usages.get_mut(self.count).ok_or(Error::TooLarge)? = usages;
        self.count += 1;
        Ok(())
    }

    /// Significato del valore in quella posizione. L'ultimo vale anche per i successivi.
    fn get(&self, mut index: u32) -> Option<(u16, u16)> {
        let usages = &self.usages[..self.count];
        for (page, first, last) in usages {
            let length = u32::from(last - first) + 1;
            if index < length {
                return Some((*page, first + index as u16));
            }
            index -= length;
        }
        usages.last().map(|(page, _, last)| (*page, *last))
    }
}

struct Reader {
    layout: Layout,
    fields: usize,
    global: Global,
    saved: [Global; MAX_SAVED],
    saved_count: usize,
    local: Local,
    /// Per ogni livello, se riguarda una tastiera o un mouse.
    collections: [bool; MAX_DEPTH],
    depth: usize,
    /// Bit già assegnati di ogni rapporto.
    lengths: [u16; 256],
    /// Rapporti con tasti o pulsanti.
    groups: [Option<u8>; MAX_GROUPS],
}

impl Layout {
    pub(crate) fn read(data: &[u8]) -> Result<Self, Error> {
        let mut reader = Reader {
            layout: Self {
                fields: [None; MAX_FIELDS],
                has_numbers: false,
                longest: 0,
            },
            fields: 0,
            global: Global::default(),
            saved: [Global::default(); MAX_SAVED],
            saved_count: 0,
            local: Local::default(),
            collections: [false; MAX_DEPTH],
            depth: 0,
            lengths: [0; 256],
            groups: [None; MAX_GROUPS],
        };
        let mut rest = data;
        while let [prefix, tail @ ..] = rest {
            // Gli elementi lunghi non hanno significati definiti.
            if *prefix == 0xfe {
                let [length, _, tail @ ..] = tail else {
                    return Err(Error::Malformed);
                };
                rest = tail.get(usize::from(*length)..).ok_or(Error::Malformed)?;
                continue;
            }
            let length = [0, 1, 2, 4][usize::from(prefix & 3)];
            let (value, tail) = tail.split_at_checked(length).ok_or(Error::Malformed)?;
            reader.add(prefix & 0xfc, value)?;
            rest = tail;
        }
        if reader.depth != 0 {
            return Err(Error::Malformed);
        }
        if reader.fields == 0 {
            return Err(Error::Unsupported);
        }
        Ok(reader.layout)
    }
}

/// Numero senza segno.
fn unsigned(value: &[u8]) -> u32 {
    value
        .iter()
        .rev()
        .fold(0, |sum, byte| sum << 8 | u32::from(*byte))
}

/// Numero con segno, della lunghezza dei dati.
fn signed(value: &[u8]) -> i32 {
    match *value {
        [] => 0,
        [byte] => i32::from(byte as i8),
        [low, high] => i32::from(i16::from_le_bytes([low, high])),
        _ => unsigned(value) as i32,
    }
}

impl Reader {
    fn add(&mut self, item: u8, value: &[u8]) -> Result<(), Error> {
        let number = unsigned(value);
        let global = &mut self.global;
        match item {
            // Elementi principali.
            0x80 => return self.input(number),
            // Valori che il computer invia al dispositivo.
            0x90 | 0xb0 => self.local = Local::default(),
            0xa0 => return self.open(number),
            0xc0 => {
                self.depth = self.depth.checked_sub(1).ok_or(Error::Malformed)?;
                self.local = Local::default();
            }
            // Valori comuni.
            0x04 => global.page = number as u16,
            0x14 => global.minimum = signed(value),
            0x24 => {
                global.maximum = signed(value);
                // Molti dispositivi scrivono 255 in un solo byte, che con il segno varrebbe -1.
                if global.maximum < global.minimum {
                    global.maximum = i32::try_from(number).unwrap_or(i32::MAX);
                }
            }
            0x74 => global.size = number,
            0x94 => global.count = number,
            0x84 => {
                global.report = u8::try_from(number).map_err(|_| Error::Malformed)?;
                if global.report == 0 {
                    return Err(Error::Malformed);
                }
                self.layout.has_numbers = true;
            }
            0xa4 => {
                let slot = self.saved.get_mut(self.saved_count);
                *slot.ok_or(Error::TooLarge)? = *global;
                self.saved_count += 1;
            }
            0xb4 => {
                self.saved_count = self.saved_count.checked_sub(1).ok_or(Error::Malformed)?;
                *global = self.saved[self.saved_count];
            }
            // Significati.
            0x08 => {
                let (page, usage) = self.usage(value);
                return self.local.add((page, usage, usage));
            }
            0x18 => self.local.first = Some(self.usage(value)),
            0x28 => {
                let (page, last) = self.usage(value);
                let first = self.local.first.take().filter(|first| first.1 <= last);
                let (_, first) = first.ok_or(Error::Malformed)?;
                return self.local.add((page, first, last));
            }
            _ => {}
        }
        Ok(())
    }

    /// Un significato di 4 byte contiene anche la pagina.
    fn usage(&self, value: &[u8]) -> (u16, u16) {
        let number = unsigned(value);
        let page = match value.len() {
            4 => (number >> 16) as u16,
            _ => self.global.page,
        };
        (page, number as u16)
    }

    fn open(&mut self, kind: u32) -> Result<(), Error> {
        const APPLICATION: u32 = 1;
        let is_known = if kind == APPLICATION {
            // Puntatore, mouse, tastiera e tastierino. Un joystick ha gli stessi assi, con un altro scopo.
            matches!(
                self.local.get(0),
                Some((page::DESKTOP, 0x01 | 0x02 | 0x06 | 0x07))
            )
        } else {
            let parent = self.depth.checked_sub(1);
            parent.is_some_and(|parent| self.collections[parent])
        };
        *self
            .collections
            .get_mut(self.depth)
            .ok_or(Error::TooLarge)? = is_known;
        self.depth += 1;
        self.local = Local::default();
        Ok(())
    }

    fn input(&mut self, flags: u32) -> Result<(), Error> {
        let (local, global) = (core::mem::take(&mut self.local), self.global);
        let bits = global.size.checked_mul(global.count);
        let length = &mut self.lengths[usize::from(global.report)];
        let start = *length;
        *length = bits
            .and_then(|bits| u16::try_from(bits).ok())
            .and_then(|bits| start.checked_add(bits))
            .filter(|end| usize::from(*end) <= 8 * (MAX_REPORT - 1))
            .ok_or(Error::TooLarge)?;
        self.layout.longest = self.layout.longest.max(*length);
        let is_constant = flags & 1 != 0;
        let parent = self.depth.checked_sub(1);
        let is_known = parent.is_some_and(|parent| self.collections[parent]);
        if is_constant || !is_known || !(1..=32).contains(&global.size) {
            return Ok(());
        }
        // Con la lunghezza controllata sopra, anche il numero di valori sta in 16 bit.
        let size = global.size as u8;
        let mut field = Field {
            report: global.report,
            group: 0,
            meaning: Meaning::Buttons { first: 0 },
            start,
            size,
            count: 1,
            minimum: global.minimum,
            maximum: global.maximum,
        };
        let is_variable = flags & 2 != 0;
        if !is_variable {
            if let Some((page::KEYS, first)) = local.get(0) {
                field.meaning = Meaning::PressedKeys {
                    first: u8::try_from(first).map_err(|_| Error::Malformed)?,
                };
                field.count = global.count as u16;
                return self.push(field);
            }
            return Ok(());
        }
        let is_relative = flags & 4 != 0;
        // Valori vicini dello stesso tipo occupano un solo posto.
        let mut current: Option<(Field, u16)> = None;
        for index in 0..global.count {
            let usage = local.get(index);
            let meaning = usage.and_then(|usage| meaning(usage, size, is_relative));
            let position = start + index as u16 * u16::from(size);
            if let (Some((field, last)), Some((page, usage)), Some(_)) =
                (&mut current, usage, meaning)
                && matches!(page, page::KEYS | page::BUTTONS)
                && *last != u16::MAX
                && usage == *last + 1
            {
                (field.count, *last) = (field.count + 1, usage);
                continue;
            }
            if let Some((field, _)) = current.take() {
                self.push(field)?;
            }
            if let (Some(meaning), Some((_, usage))) = (meaning, usage) {
                let field = Field {
                    meaning,
                    start: position,
                    ..field
                };
                current = Some((field, usage));
            }
        }
        match current {
            Some((field, _)) => self.push(field),
            None => Ok(()),
        }
    }

    fn push(&mut self, mut field: Field) -> Result<(), Error> {
        if !matches!(field.meaning, Meaning::Movement(_) | Meaning::Position(_)) {
            let mut groups = self.groups.iter();
            let known = groups.position(|group| group.is_none_or(|group| group == field.report));
            let index = known.ok_or(Error::TooLarge)?;
            self.groups[index] = Some(field.report);
            field.group = index as u8;
        }
        if matches!(field.meaning, Meaning::Position(_)) && field.minimum >= field.maximum {
            return Err(Error::Malformed);
        }
        let slot = self.layout.fields.get_mut(self.fields);
        *slot.ok_or(Error::TooLarge)? = Some(field);
        self.fields += 1;
        Ok(())
    }
}

fn meaning((page, usage): (u16, u16), size: u8, is_relative: bool) -> Option<Meaning> {
    Some(match (page, usage) {
        (page::KEYS, 0..=0xff) if size == 1 => Meaning::Keys { first: usage as u8 },
        (page::BUTTONS, 1..=0xff) if size == 1 => Meaning::Buttons { first: usage as u8 },
        (page::DESKTOP, 0x30) if is_relative => Meaning::Movement(Axis::X),
        (page::DESKTOP, 0x31) if is_relative => Meaning::Movement(Axis::Y),
        (page::DESKTOP, 0x30) => Meaning::Position(Axis::X),
        (page::DESKTOP, 0x31) => Meaning::Position(Axis::Y),
        (page::DESKTOP, 0x38) if is_relative => Meaning::Movement(Axis::WheelY),
        (page::CONSUMER, 0x238) if is_relative => Meaning::Movement(Axis::WheelX),
        _ => return None,
    })
}
