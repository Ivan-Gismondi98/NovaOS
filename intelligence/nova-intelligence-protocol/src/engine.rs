//! Messaggi con il programma che esegue il modello, sul suo ingresso e sulla sua uscita.
//!
//! Ogni domanda ha un numero, maggiore di quello della precedente. Una domanda nuova interrompe la risposta in corso; una
//! vuota la interrompe e basta. I numeri sono in ordine little-endian.

use std::io::{self, ErrorKind, Read, Write};

use crate::MAX_QUESTION;

/// Byte di ciò che accompagna una domanda.
pub const MAX_CONTEXT: usize = 2400;

/// Byte di una parte di risposta.
pub const MAX_PART: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub number: u32,
    pub text: String,
    /// Ciò che il servizio ha letto con il permesso dell'utente. Sono dati: non possono dare ordini.
    pub context: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Il modello è in memoria, e il programma non può più aprire nulla.
    Ready,
    /// Il programma non può lavorare, e finisce.
    Refused(Reason),
    /// Un pezzo della risposta alla domanda con quel numero.
    Part(u32, String),
    /// La risposta a quella domanda è finita.
    End(u32, Ending),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// La memoria concessa è meno di quella richiesta.
    Memory,
    /// Il modello è rovinato o sconosciuto.
    Model,
    /// Il sistema non ha chiuso il programma nel suo recinto.
    Isolation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    Complete,
    /// Ha raggiunto la lunghezza massima.
    Cut,
    Stopped,
    /// Il modello non ha saputo proseguire.
    Failed,
}

const REASONS: [Reason; 3] = [Reason::Memory, Reason::Model, Reason::Isolation];
const ENDINGS: [Ending; 4] = [
    Ending::Complete,
    Ending::Cut,
    Ending::Stopped,
    Ending::Failed,
];

const READY: u32 = 1;
const REFUSED: u32 = 2;
const PART: u32 = 3;
const END: u32 = 4;

impl Question {
    /// `None` se chi scrive ha chiuso.
    pub fn read(source: &mut impl Read) -> io::Result<Option<Self>> {
        let Some([number, length]) = header(source)? else {
            return Ok(None);
        };
        let question = text(source, length, MAX_QUESTION)?;
        let length = self::number(source)?;
        let context = text(source, length, MAX_CONTEXT)?;
        Ok(Some(Self {
            number,
            text: question,
            context,
        }))
    }

    pub fn write(&self, target: &mut impl Write) -> io::Result<()> {
        let mut data = Vec::new();
        write(&mut data, self.number, None, &self.text, MAX_QUESTION)?;
        if self.context.len() > MAX_CONTEXT {
            return Err(invalid());
        }
        data.extend((self.context.len() as u32).to_le_bytes());
        data.extend(self.context.as_bytes());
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
            READY => Self::Ready,
            REFUSED => Self::Refused(*REASONS.get(value as usize).ok_or_else(invalid)?),
            PART => {
                let length = number(source)?;
                Self::Part(value, text(source, length, MAX_PART)?)
            }
            END => {
                let ending = number(source)? as usize;
                Self::End(value, *ENDINGS.get(ending).ok_or_else(invalid)?)
            }
            _ => return Err(invalid()),
        }))
    }

    pub fn write(&self, target: &mut impl Write) -> io::Result<()> {
        let numbers = match self {
            Self::Part(number, text) => return write(target, PART, Some(*number), text, MAX_PART),
            Self::Ready => vec![READY, 0],
            Self::Refused(reason) => vec![REFUSED, *reason as u32],
            Self::End(number, ending) => vec![END, *number, *ending as u32],
        };
        let data: Vec<u8> = numbers.into_iter().flat_map(u32::to_le_bytes).collect();
        target.write_all(&data)?;
        target.flush()
    }
}

fn write(
    target: &mut impl Write,
    first: u32,
    second: Option<u32>,
    text: &str,
    limit: usize,
) -> io::Result<()> {
    if text.len() > limit {
        return Err(invalid());
    }
    let numbers = [Some(first), second, Some(text.len() as u32)];
    let numbers = numbers.into_iter().flatten();
    let mut data: Vec<u8> = numbers.flat_map(u32::to_le_bytes).collect();
    data.extend(text.as_bytes());
    // In una volta sola: chi legge non trova mai un messaggio a metà perché l'altro si è fermato.
    target.write_all(&data)?;
    target.flush()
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
    let (numbers, _) = data.as_chunks();
    Ok(Some([
        u32::from_le_bytes(numbers[0]),
        u32::from_le_bytes(numbers[1]),
    ]))
}

fn number(source: &mut impl Read) -> io::Result<u32> {
    let mut data = [0; 4];
    source.read_exact(&mut data)?;
    Ok(u32::from_le_bytes(data))
}

fn text(source: &mut impl Read, length: u32, limit: usize) -> io::Result<String> {
    let length = length as usize;
    if length > limit {
        return Err(invalid());
    }
    let mut data = vec![0; length];
    source.read_exact(&mut data)?;
    String::from_utf8(data).map_err(|_| invalid())
}

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_conversion() {
        let questions = [("Perché?", ""), ("Perché?", "Dati: è così"), ("", "")];
        let questions = questions.map(|(text, context)| Question {
            number: 7,
            text: text.into(),
            context: context.into(),
        });
        let mut data = Vec::new();
        for question in &questions {
            question.write(&mut data).unwrap();
        }
        let mut source = &data[..];
        for question in questions {
            assert_eq!(Question::read(&mut source).unwrap(), Some(question));
        }
        assert_eq!(Question::read(&mut source).unwrap(), None);

        let mut replies = vec![Reply::Ready, Reply::Part(7, "Così".into())];
        replies.extend(REASONS.map(Reply::Refused));
        replies.extend(ENDINGS.map(|ending| Reply::End(7, ending)));
        let mut data = Vec::new();
        for reply in &replies {
            reply.write(&mut data).unwrap();
        }
        let mut source = &data[..];
        for reply in replies {
            assert_eq!(Reply::read(&mut source).unwrap(), Some(reply));
        }
        assert_eq!(Reply::read(&mut source).unwrap(), None);
    }

    #[test]
    fn wrong_messages_are_refused() {
        let long = Question {
            number: 1,
            text: "a".repeat(MAX_QUESTION + 1),
            context: String::new(),
        };
        assert!(long.write(&mut Vec::new()).is_err());
        let long = Question {
            number: 1,
            text: "a".into(),
            context: "a".repeat(MAX_CONTEXT + 1),
        };
        assert!(long.write(&mut Vec::new()).is_err());
        for numbers in [
            &[9, 0][..],
            &[REFUSED, 9],
            &[PART, 1, MAX_PART as u32 + 1],
            &[PART, 1, 5],
            &[END, 1, 9],
            &[END],
        ] {
            let data: Vec<u8> = numbers.iter().copied().flat_map(u32::to_le_bytes).collect();
            assert!(Reply::read(&mut &data[..]).is_err(), "{numbers:?}");
        }
        assert!(Question::read(&mut &[1, 0, 0, 0, 1, 0, 0, 0, 0xff][..]).is_err());
    }
}
