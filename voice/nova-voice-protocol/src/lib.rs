//! Messaggi tra il lettore dello schermo e il programma della voce naturale, sull'ingresso e sull'uscita di quest'ultimo.
//!
//! Ogni frase ha un numero, maggiore di quello della precedente. Una frase nuova interrompe quella in corso; una frase
//! vuota la interrompe e basta. I numeri sono in ordine little-endian.

use std::io::{self, ErrorKind, Read, Write};

/// Campioni al secondo, su un solo canale.
pub const RATE: usize = 24_000;
/// Byte di una frase.
pub const MAX_TEXT: usize = 1024;
/// Campioni in un solo messaggio: un secondo.
pub const MAX_SAMPLES: usize = RATE;

/// Richiesta al programma della voce.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Phrase {
    pub number: u32,
    pub text: String,
}

/// Risposta del programma della voce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Può ricevere frasi. Indica quanti centesimi di secondo di voce prepara in un secondo: con 100 riesce appena a
    /// stare al passo.
    Ready(u32),
    /// Parte della frase con quel numero.
    Samples(u32, Vec<i16>),
    /// La frase con quel numero è finita.
    End(u32),
}

const READY: u32 = 1;
const SAMPLES: u32 = 2;
const END: u32 = 3;

impl Phrase {
    /// `None` se chi scrive ha chiuso.
    pub fn read(source: &mut impl Read) -> io::Result<Option<Self>> {
        let Some([number, length]) = header(source)? else {
            return Ok(None);
        };
        let mut text = vec![0; limited(length, MAX_TEXT)?];
        source.read_exact(&mut text)?;
        let text = String::from_utf8(text).map_err(|_| invalid())?;
        Ok(Some(Self { number, text }))
    }

    pub fn write(&self, target: &mut impl Write) -> io::Result<()> {
        let length = limited(self.text.len() as u32, MAX_TEXT)?;
        let mut data = Vec::with_capacity(8 + length);
        data.extend(self.number.to_le_bytes());
        data.extend((length as u32).to_le_bytes());
        data.extend(self.text.as_bytes());
        target.write_all(&data)?;
        target.flush()
    }
}

impl Reply {
    /// `None` se chi scrive ha chiuso.
    pub fn read(source: &mut impl Read) -> io::Result<Option<Self>> {
        let Some([kind, value]) = header(source)? else {
            return Ok(None);
        };
        Ok(Some(match kind {
            READY => Self::Ready(value),
            END => Self::End(value),
            SAMPLES => {
                let mut length = [0; 4];
                source.read_exact(&mut length)?;
                let length = limited(u32::from_le_bytes(length), MAX_SAMPLES)?;
                let mut data = vec![0; length * 2];
                source.read_exact(&mut data)?;
                let (samples, _) = data.as_chunks();
                Self::Samples(
                    value,
                    samples.iter().copied().map(i16::from_le_bytes).collect(),
                )
            }
            _ => return Err(invalid()),
        }))
    }

    pub fn write(&self, target: &mut impl Write) -> io::Result<()> {
        let mut data = Vec::new();
        match self {
            Self::Ready(speed) => {
                data.extend([READY, *speed].map(u32::to_le_bytes).as_flattened());
            }
            Self::End(number) => {
                data.extend([END, *number].map(u32::to_le_bytes).as_flattened());
            }
            Self::Samples(number, samples) => {
                let length = limited(samples.len() as u32, MAX_SAMPLES)? as u32;
                data.extend(
                    [SAMPLES, *number, length]
                        .map(u32::to_le_bytes)
                        .as_flattened(),
                );
                data.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
            }
        }
        target.write_all(&data)?;
        target.flush()
    }
}

fn header(source: &mut impl Read) -> io::Result<Option<[u32; 2]>> {
    let mut data = [0; 8];
    let first = loop {
        match source.read(&mut data) {
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            other => break other?,
        }
    };
    if first == 0 {
        return Ok(None);
    }
    source.read_exact(&mut data[first..])?;
    let [a, b, c, d, e, f, g, h] = data;
    Ok(Some([[a, b, c, d], [e, f, g, h]].map(u32::from_le_bytes)))
}

fn limited(length: u32, limit: usize) -> io::Result<usize> {
    let length = length as usize;
    if length > limit {
        return Err(invalid());
    }
    Ok(length)
}

fn invalid() -> io::Error {
    io::Error::new(ErrorKind::InvalidData, "messaggio non valido")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_as_written() {
        let phrases = ["Però, è così?", ""].map(|text| Phrase {
            number: 7,
            text: text.into(),
        });
        let replies = [
            Reply::Ready(250),
            Reply::Samples(7, vec![i16::MIN, -1, 0, i16::MAX]),
            Reply::Samples(8, Vec::new()),
            Reply::End(u32::MAX),
        ];
        let mut data = Vec::new();
        for phrase in &phrases {
            phrase.write(&mut data).unwrap();
        }
        let mut source = data.as_slice();
        for phrase in phrases {
            assert_eq!(Phrase::read(&mut source).unwrap(), Some(phrase));
        }
        assert_eq!(Phrase::read(&mut source).unwrap(), None);

        let mut data = Vec::new();
        for reply in &replies {
            reply.write(&mut data).unwrap();
        }
        let mut source = data.as_slice();
        for reply in replies {
            assert_eq!(Reply::read(&mut source).unwrap(), Some(reply));
        }
        assert_eq!(Reply::read(&mut source).unwrap(), None);
    }

    #[test]
    fn altered_messages_are_errors() {
        let long = [1, MAX_TEXT as u32 + 1].map(u32::to_le_bytes);
        assert!(Phrase::read(&mut long.as_flattened()).is_err());
        assert!(Phrase::read(&mut &[1, 0, 0, 0, 1, 0, 0, 0, 0xff][..]).is_err());
        assert!(Phrase::read(&mut &[1, 0, 0][..]).is_err());
        let unknown = [9, 0].map(u32::to_le_bytes);
        assert!(Reply::read(&mut unknown.as_flattened()).is_err());
        let long = [SAMPLES, 1, MAX_SAMPLES as u32 + 1].map(u32::to_le_bytes);
        assert!(Reply::read(&mut long.as_flattened()).is_err());
        let short = [SAMPLES, 1, 2, 0].map(u32::to_le_bytes);
        assert!(Reply::read(&mut &short.as_flattened()[..14]).is_err());
        let text = "a".repeat(MAX_TEXT + 1);
        assert!(Phrase { number: 1, text }.write(&mut Vec::new()).is_err());
    }
}
