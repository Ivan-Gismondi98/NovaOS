//! Messaggi di D-Bus: l'intestazione, e il contenuto che ognuno interpreta da sé.

use alloc::vec::Vec;

use crate::wire::{Reader, Writer};

/// Byte che bastano per conoscere la lunghezza di un messaggio.
const FIXED: usize = 16;
/// Le richieste al portale sono piccole.
const MAX_LENGTH: usize = 1 << 20;
const LITTLE: u8 = b'l';
const VERSION: u8 = 1;
/// Chi invia non attende una risposta.
const NO_REPLY: u8 = 1;

pub(crate) const CALL: u8 = 1;
const RETURN: u8 = 2;
const ERROR: u8 = 3;
const SIGNAL: u8 = 4;

const PATH: u8 = 1;
const INTERFACE: u8 = 2;
const MEMBER: u8 = 3;
const ERROR_NAME: u8 = 4;
const REPLY_TO: u8 = 5;
const DESTINATION: u8 = 6;
const SENDER: u8 = 7;
const SIGNATURE: u8 = 8;

/// Messaggio che non si capisce.
#[derive(Debug)]
pub(crate) struct Broken;

#[derive(Default)]
pub(crate) struct Message<'a> {
    pub(crate) kind: u8,
    pub(crate) wants_reply: bool,
    pub(crate) serial: u32,
    pub(crate) path: &'a str,
    pub(crate) interface: &'a str,
    pub(crate) member: &'a str,
    pub(crate) destination: &'a str,
    pub(crate) signature: &'a str,
    pub(crate) body: &'a [u8],
}

/// Lunghezza del messaggio con cui iniziano i dati. `None` se non è ancora arrivato tutto.
pub(crate) fn length(data: &[u8]) -> Result<Option<usize>, Broken> {
    let Some(start) = data.first_chunk::<FIXED>() else {
        return Ok(None);
    };
    if start[0] != LITTLE || start[3] != VERSION {
        return Err(Broken);
    }
    let number = |offset: usize| {
        let bytes = [0, 1, 2, 3].map(|index| start[offset + index]);
        u32::from_le_bytes(bytes) as usize
    };
    let [body, fields] = [number(4), number(12)];
    if body > MAX_LENGTH || fields > MAX_LENGTH {
        return Err(Broken);
    }
    let length = (FIXED + fields).next_multiple_of(8) + body;
    Ok((length <= data.len()).then_some(length))
}

impl<'a> Message<'a> {
    /// Un messaggio intero, della lunghezza calcolata da [`length`].
    pub(crate) fn read(data: &'a [u8]) -> Option<Self> {
        let mut reader = Reader::new(data);
        reader.byte()?;
        let kind = reader.byte()?;
        let wants_reply = reader.byte()? & NO_REPLY == 0;
        reader.byte()?;
        reader.number()?;
        let serial = reader.number()?;
        let mut message = Self {
            kind,
            wants_reply,
            serial,
            ..Self::default()
        };
        reader.list(b'(', |reader| {
            let field = reader.byte()?;
            let kind = reader.variant()?;
            let target = match (field, kind) {
                (PATH, "o") => &mut message.path,
                (INTERFACE, "s") => &mut message.interface,
                (MEMBER, "s") => &mut message.member,
                (DESTINATION, "s") => &mut message.destination,
                (SIGNATURE, "g") => {
                    message.signature = reader.signature()?;
                    return Some(());
                }
                _ => return reader.skip(kind.as_bytes()),
            };
            *target = reader.text()?;
            Some(())
        })?;
        reader.align(8)?;
        message.body = &data[reader.offset()..];
        Some(message)
    }
}

/// Un messaggio da inviare al programma.
pub(crate) struct Sent<'a> {
    kind: u8,
    /// Campi con un testo, e il loro tipo.
    fields: Vec<(u8, &'static str, &'a str)>,
    reply_to: Option<u32>,
}

impl<'a> Sent<'a> {
    pub(crate) fn reply(serial: u32) -> Self {
        Self {
            kind: RETURN,
            fields: Vec::new(),
            reply_to: Some(serial),
        }
    }

    pub(crate) fn error(serial: u32, name: &'a str) -> Self {
        Self {
            kind: ERROR,
            fields: [(ERROR_NAME, "s", name)].into(),
            reply_to: Some(serial),
        }
    }

    pub(crate) fn signal(path: &'a str, interface: &'a str, member: &'a str) -> Self {
        Self {
            kind: SIGNAL,
            fields: [
                (PATH, "o", path),
                (INTERFACE, "s", interface),
                (MEMBER, "s", member),
            ]
            .into(),
            reply_to: None,
        }
    }

    pub(crate) fn write(
        mut self,
        serial: u32,
        sender: &'a str,
        destination: &'a str,
        signature: &str,
        body: &[u8],
        output: &mut Vec<u8>,
    ) {
        self.fields.push((SENDER, "s", sender));
        self.fields.push((DESTINATION, "s", destination));
        // Chi non attende una risposta è libero di ignorarla.
        let mut writer = Writer([LITTLE, self.kind, NO_REPLY, VERSION].into());
        writer.number(body.len() as u32);
        writer.number(serial);
        writer.list(b'(', |writer| {
            for (field, kind, text) in self.fields {
                writer.align(8);
                writer.0.push(field);
                writer.signature(kind);
                writer.text(text);
            }
            if let Some(serial) = self.reply_to {
                writer.align(8);
                writer.0.push(REPLY_TO);
                writer.signature("u");
                writer.number(serial);
            }
            if !signature.is_empty() {
                writer.align(8);
                writer.0.push(SIGNATURE);
                writer.signature("g");
                writer.signature(signature);
            }
        });
        writer.align(8);
        output.extend(writer.0);
        output.extend(body);
    }
}
