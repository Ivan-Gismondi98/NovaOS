//! Valori del protocollo: un byte con il tipo, poi il contenuto dal byte più significativo.

use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

/// Richiesta che non si capisce.
#[derive(Debug)]
pub(crate) struct Malformed;

/// Chiave e valore, di solito un testo che finisce con zero.
pub(crate) type Properties = Vec<(String, Vec<u8>)>;

mod kind {
    pub(super) const TEXT: u8 = b't';
    pub(super) const NO_TEXT: u8 = b'N';
    pub(super) const NUMBER: u8 = b'L';
    pub(super) const BYTE: u8 = b'B';
    pub(super) const LONG: u8 = b'R';
    pub(super) const SIGNED: u8 = b'r';
    pub(super) const SAMPLES: u8 = b'a';
    pub(super) const DATA: u8 = b'x';
    pub(super) const TRUE: u8 = b'1';
    pub(super) const FALSE: u8 = b'0';
    pub(super) const TIME: u8 = b'T';
    pub(super) const MICROSECONDS: u8 = b'U';
    pub(super) const CHANNELS: u8 = b'm';
    pub(super) const VOLUMES: u8 = b'v';
    pub(super) const PROPERTIES: u8 = b'P';
    pub(super) const VOLUME: u8 = b'V';
    pub(super) const FORMAT: u8 = b'f';
}

/// Numero di un oggetto che non c'è.
pub(crate) const NONE: u32 = u32::MAX;

/// Campioni come li descrive il programma: codice del formato, canali e campioni al secondo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Specification {
    pub(crate) code: u8,
    pub(crate) channels: u8,
    pub(crate) rate: u32,
}

pub(crate) struct Reader<'a>(pub(crate) &'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], Malformed> {
        let (first, rest) = self.0.split_at_checked(count).ok_or(Malformed)?;
        self.0 = rest;
        Ok(first)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Malformed> {
        let (first, rest) = self.0.split_first_chunk().ok_or(Malformed)?;
        self.0 = rest;
        Ok(*first)
    }

    fn expect(&mut self, kind: u8) -> Result<(), Malformed> {
        let [found] = self.array()?;
        (found == kind).then_some(()).ok_or(Malformed)
    }

    pub(crate) fn number(&mut self) -> Result<u32, Malformed> {
        self.expect(kind::NUMBER)?;
        self.array().map(u32::from_be_bytes)
    }

    pub(crate) fn byte(&mut self) -> Result<u8, Malformed> {
        self.expect(kind::BYTE)?;
        self.array().map(|[value]| value)
    }

    pub(crate) fn boolean(&mut self) -> Result<bool, Malformed> {
        match self.array()? {
            [kind::TRUE] => Ok(true),
            [kind::FALSE] => Ok(false),
            _ => Err(Malformed),
        }
    }

    pub(crate) fn booleans<const N: usize>(&mut self) -> Result<[bool; N], Malformed> {
        let mut values = [false; N];
        for value in &mut values {
            *value = self.boolean()?;
        }
        Ok(values)
    }

    pub(crate) fn text(&mut self) -> Result<Option<&'a str>, Malformed> {
        match self.array()? {
            [kind::NO_TEXT] => Ok(None),
            [kind::TEXT] => {
                let length = self.0.iter().position(|byte| *byte == 0).ok_or(Malformed)?;
                let text = self.take(length)?;
                self.take(1)?;
                core::str::from_utf8(text).map(Some).map_err(|_| Malformed)
            }
            _ => Err(Malformed),
        }
    }

    pub(crate) fn data(&mut self) -> Result<&'a [u8], Malformed> {
        self.expect(kind::DATA)?;
        let length = u32::from_be_bytes(self.array()?);
        self.take(length as usize)
    }

    /// Istante dell'orologio del programma, da restituire com'è.
    pub(crate) fn time(&mut self) -> Result<[u8; 8], Malformed> {
        self.expect(kind::TIME)?;
        self.array()
    }

    pub(crate) fn specification(&mut self) -> Result<Specification, Malformed> {
        self.expect(kind::SAMPLES)?;
        let [code, channels] = self.array()?;
        let rate = u32::from_be_bytes(self.array()?);
        Ok(Specification {
            code,
            channels,
            rate,
        })
    }

    /// Posizione di ogni canale.
    pub(crate) fn channels(&mut self) -> Result<&'a [u8], Malformed> {
        self.expect(kind::CHANNELS)?;
        let [count] = self.array()?;
        self.take(count.into())
    }

    /// Volume di ogni canale.
    pub(crate) fn volumes(&mut self) -> Result<Vec<u32>, Malformed> {
        self.expect(kind::VOLUMES)?;
        let [count] = self.array()?;
        let data = self.take(usize::from(count) * 4)?;
        let values = data.as_chunks().0.iter();
        Ok(values.map(|value| u32::from_be_bytes(*value)).collect())
    }

    pub(crate) fn properties(&mut self) -> Result<Properties, Malformed> {
        self.expect(kind::PROPERTIES)?;
        let mut properties = Vec::new();
        while let Some(key) = self.text()? {
            let length = self.number()? as usize;
            let data = self.data()?;
            if data.len() != length {
                return Err(Malformed);
            }
            properties.push((key.into(), data.into()));
        }
        Ok(properties)
    }

    /// Codifica del suono e sue proprietà.
    pub(crate) fn format(&mut self) -> Result<(u8, Properties), Malformed> {
        self.expect(kind::FORMAT)?;
        Ok((self.byte()?, self.properties()?))
    }
}

#[derive(Default)]
pub(crate) struct Writer(pub(crate) Vec<u8>);

impl Writer {
    pub(crate) fn number(&mut self, value: u32) -> &mut Self {
        self.0.push(kind::NUMBER);
        self.0.extend(value.to_be_bytes());
        self
    }

    pub(crate) fn byte(&mut self, value: u8) -> &mut Self {
        self.0.extend([kind::BYTE, value]);
        self
    }

    pub(crate) fn long(&mut self, value: u64) -> &mut Self {
        self.0.push(kind::LONG);
        self.0.extend(value.to_be_bytes());
        self
    }

    pub(crate) fn signed(&mut self, value: i64) -> &mut Self {
        self.0.push(kind::SIGNED);
        self.0.extend(value.to_be_bytes());
        self
    }

    pub(crate) fn boolean(&mut self, value: bool) -> &mut Self {
        self.0.push(if value { kind::TRUE } else { kind::FALSE });
        self
    }

    pub(crate) fn text(&mut self, value: &str) -> &mut Self {
        self.0.push(kind::TEXT);
        self.0.extend(value.bytes().filter(|byte| *byte != 0));
        self.0.push(0);
        self
    }

    pub(crate) fn no_text(&mut self) -> &mut Self {
        self.0.push(kind::NO_TEXT);
        self
    }

    /// Istante ricevuto con [`Reader::time`].
    pub(crate) fn same_time(&mut self, value: [u8; 8]) -> &mut Self {
        self.0.push(kind::TIME);
        self.0.extend(value);
        self
    }

    pub(crate) fn time(&mut self, value: Duration) -> &mut Self {
        let numbers = [value.as_secs() as u32, value.subsec_micros()];
        let [first, second] = numbers.map(u32::to_be_bytes);
        self.0.push(kind::TIME);
        self.0.extend(first);
        self.0.extend(second);
        self
    }

    pub(crate) fn duration(&mut self, value: Duration) -> &mut Self {
        self.0.push(kind::MICROSECONDS);
        self.0.extend((value.as_micros() as u64).to_be_bytes());
        self
    }

    pub(crate) fn specification(&mut self, value: Specification) -> &mut Self {
        self.0.extend([kind::SAMPLES, value.code, value.channels]);
        self.0.extend(value.rate.to_be_bytes());
        self
    }

    pub(crate) fn channels(&mut self, value: &[u8]) -> &mut Self {
        self.0.extend([kind::CHANNELS, value.len() as u8]);
        self.0.extend(value);
        self
    }

    pub(crate) fn volumes(&mut self, values: &[u32]) -> &mut Self {
        self.0.extend([kind::VOLUMES, values.len() as u8]);
        for value in values {
            self.0.extend(value.to_be_bytes());
        }
        self
    }

    pub(crate) fn volume(&mut self, value: u32) -> &mut Self {
        self.0.push(kind::VOLUME);
        self.0.extend(value.to_be_bytes());
        self
    }

    pub(crate) fn properties(&mut self, values: &[(String, Vec<u8>)]) -> &mut Self {
        self.0.push(kind::PROPERTIES);
        for (key, value) in values {
            self.text(key).number(value.len() as u32);
            self.0.push(kind::DATA);
            self.0.extend((value.len() as u32).to_be_bytes());
            self.0.extend(value);
        }
        self.no_text()
    }

    pub(crate) fn format(&mut self, encoding: u8, properties: &[(String, Vec<u8>)]) -> &mut Self {
        self.0.push(kind::FORMAT);
        self.byte(encoding).properties(properties)
    }
}
