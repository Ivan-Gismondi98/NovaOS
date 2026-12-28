//! Forma dei messaggi: tipo in un byte, lunghezza in quattro, contenuto.

use std::io::{self, Read, Write};

use crate::{
    Button, Command, Event, Header, Key, MAX_ADDRESS, MAX_HEADER, MAX_HEADERS, MAX_LENGTH,
    MAX_PART, MAX_TEXT, Point, Size,
};

const HEAD: usize = 5;

/// Un messaggio che si può scambiare.
pub trait Message: Sized {
    #[doc(hidden)]
    fn encode(&self, writer: &mut Writer) -> Option<u8>;
    #[doc(hidden)]
    fn decode(kind: u8, reader: &mut Reader<'_>) -> Option<Self>;
}

#[derive(Debug)]
pub enum Fault {
    /// L'altra parte ha chiuso, tra un messaggio e l'altro.
    Closed,
    Stream(io::Error),
    /// Il messaggio non segue il protocollo.
    Format,
}

impl From<io::Error> for Fault {
    fn from(error: io::Error) -> Self {
        Self::Stream(error)
    }
}

/// Invia un messaggio con una sola scrittura. Uno che supera i limiti non parte.
pub fn send(message: &impl Message, target: &mut impl Write) -> Result<(), Fault> {
    let mut writer = Writer(vec![0; HEAD]);
    let kind = message.encode(&mut writer).ok_or(Fault::Format)?;
    let mut data = writer.0;
    let length = data.len() - HEAD;
    if length > MAX_LENGTH {
        return Err(Fault::Format);
    }
    data[0] = kind;
    data[1..HEAD].copy_from_slice(&(length as u32).to_le_bytes());
    target.write_all(&data)?;
    Ok(target.flush()?)
}

/// Attende il messaggio successivo. La memoria occupata non dipende da ciò che dichiara l'altra parte, se non entro
/// [`MAX_LENGTH`].
pub fn receive<M: Message>(source: &mut impl Read) -> Result<M, Fault> {
    let mut head = [0; HEAD];
    let count = loop {
        match source.read(&mut head) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            result => break result?,
        }
    };
    if count == 0 {
        return Err(Fault::Closed);
    }
    source.read_exact(&mut head[count..])?;
    let [kind, length @ ..] = head;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_LENGTH {
        return Err(Fault::Format);
    }
    let mut data = vec![0; length];
    source.read_exact(&mut data)?;
    let mut reader = Reader(&data);
    let message = M::decode(kind, &mut reader).ok_or(Fault::Format)?;
    if !reader.0.is_empty() {
        return Err(Fault::Format);
    }
    Ok(message)
}

pub struct Writer(Vec<u8>);

impl Writer {
    fn number(&mut self, number: u16) {
        self.0.extend(number.to_le_bytes());
    }

    fn long(&mut self, number: u32) {
        self.0.extend(number.to_le_bytes());
    }

    fn point(&mut self, point: Point) {
        self.0.extend(point.x.to_le_bytes());
        self.0.extend(point.y.to_le_bytes());
    }

    fn bytes(&mut self, bytes: &[u8], most: usize) -> Option<()> {
        if bytes.len() > most {
            return None;
        }
        self.long(bytes.len() as u32);
        self.0.extend(bytes);
        Some(())
    }

    fn headers(&mut self, headers: &[Header]) -> Option<()> {
        if headers.len() > MAX_HEADERS {
            return None;
        }
        self.number(headers.len() as u16);
        for (name, value) in headers {
            self.bytes(name.as_bytes(), MAX_TEXT)?;
            self.bytes(value, MAX_HEADER)?;
        }
        Some(())
    }

    fn key(&mut self, key: Key) {
        let (kind, letter) = match key {
            Key::Character(letter) => (0, u32::from(letter)),
            Key::Enter => (1, 0),
            Key::Tab => (2, 0),
            Key::Backspace => (3, 0),
            Key::Delete => (4, 0),
            Key::Escape => (5, 0),
            Key::Left => (6, 0),
            Key::Right => (7, 0),
            Key::Up => (8, 0),
            Key::Down => (9, 0),
            Key::Home => (10, 0),
            Key::End => (11, 0),
            Key::PageUp => (12, 0),
            Key::PageDown => (13, 0),
        };
        self.0.push(kind);
        self.long(letter);
    }
}

pub struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (field, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*field)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take().map(u8::from_le_bytes)
    }

    fn number(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }

    fn long(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }

    fn flag(&mut self) -> Option<bool> {
        match self.byte()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn point(&mut self) -> Option<Point> {
        Some(Point {
            x: i16::from_le_bytes(self.take()?),
            y: i16::from_le_bytes(self.take()?),
        })
    }

    fn size(&mut self) -> Option<Size> {
        Size::new(self.number()?, self.number()?)
    }

    fn bytes(&mut self, most: usize) -> Option<Vec<u8>> {
        let length = usize::try_from(self.long()?).ok()?;
        let (bytes, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        (length <= most).then(|| bytes.to_vec())
    }

    fn text(&mut self, most: usize) -> Option<String> {
        String::from_utf8(self.bytes(most)?).ok()
    }

    fn headers(&mut self) -> Option<Vec<Header>> {
        let count = usize::from(self.number()?);
        if count > MAX_HEADERS {
            return None;
        }
        (0..count)
            .map(|_| Some((self.text(MAX_TEXT)?, self.bytes(MAX_HEADER)?)))
            .collect()
    }

    fn button(&mut self) -> Option<Button> {
        match self.byte()? {
            0 => Some(Button::Primary),
            1 => Some(Button::Secondary),
            2 => Some(Button::Middle),
            _ => None,
        }
    }

    fn key(&mut self) -> Option<Key> {
        let (kind, letter) = (self.byte()?, self.long()?);
        if kind != 0 && letter != 0 {
            return None;
        }
        Some(match kind {
            0 => Key::Character(char::from_u32(letter)?),
            1 => Key::Enter,
            2 => Key::Tab,
            3 => Key::Backspace,
            4 => Key::Delete,
            5 => Key::Escape,
            6 => Key::Left,
            7 => Key::Right,
            8 => Key::Up,
            9 => Key::Down,
            10 => Key::Home,
            11 => Key::End,
            12 => Key::PageUp,
            13 => Key::PageDown,
            _ => return None,
        })
    }
}

fn button(button: Button) -> u8 {
    match button {
        Button::Primary => 0,
        Button::Secondary => 1,
        Button::Middle => 2,
    }
}

impl Message for Command {
    fn encode(&self, writer: &mut Writer) -> Option<u8> {
        Some(match self {
            Self::Open(address) => {
                writer.bytes(address.as_bytes(), MAX_ADDRESS)?;
                1
            }
            Self::Back => 2,
            Self::Forward => 3,
            Self::Resize(size) => {
                writer.number(size.width);
                writer.number(size.height);
                4
            }
            Self::Move(point) => {
                writer.point(*point);
                5
            }
            Self::Press(which, point) => {
                writer.0.push(button(*which));
                writer.point(*point);
                6
            }
            Self::Release(which, point) => {
                writer.0.push(button(*which));
                writer.point(*point);
                7
            }
            Self::Scroll(point, distance) => {
                writer.point(*point);
                writer.point(*distance);
                8
            }
            Self::KeyDown(key) => {
                writer.key(*key);
                9
            }
            Self::KeyUp(key) => {
                writer.key(*key);
                10
            }
            Self::Taken => 11,
            Self::Respond {
                request,
                status,
                headers,
            } => {
                writer.long(*request);
                writer.number(*status);
                writer.headers(headers)?;
                12
            }
            Self::Part(request, data) => {
                writer.long(*request);
                writer.bytes(data, MAX_PART)?;
                13
            }
            Self::Complete(request) => {
                writer.long(*request);
                14
            }
            Self::Refuse(request) => {
                writer.long(*request);
                15
            }
            Self::Ping(number) => {
                writer.long(*number);
                16
            }
        })
    }

    fn decode(kind: u8, reader: &mut Reader<'_>) -> Option<Self> {
        Some(match kind {
            1 => Self::Open(reader.text(MAX_ADDRESS)?),
            2 => Self::Back,
            3 => Self::Forward,
            4 => Self::Resize(reader.size()?),
            5 => Self::Move(reader.point()?),
            6 => Self::Press(reader.button()?, reader.point()?),
            7 => Self::Release(reader.button()?, reader.point()?),
            8 => Self::Scroll(reader.point()?, reader.point()?),
            9 => Self::KeyDown(reader.key()?),
            10 => Self::KeyUp(reader.key()?),
            11 => Self::Taken,
            12 => Self::Respond {
                request: reader.long()?,
                status: reader.number()?,
                headers: reader.headers()?,
            },
            13 => Self::Part(reader.long()?, reader.bytes(MAX_PART)?),
            14 => Self::Complete(reader.long()?),
            15 => Self::Refuse(reader.long()?),
            16 => Self::Ping(reader.long()?),
            _ => return None,
        })
    }
}

impl Message for Event {
    fn encode(&self, writer: &mut Writer) -> Option<u8> {
        Some(match self {
            Self::Ready => 1,
            Self::Image(size) => {
                writer.number(size.width);
                writer.number(size.height);
                2
            }
            Self::Title(title) => {
                writer.bytes(title.as_bytes(), MAX_TEXT)?;
                3
            }
            Self::Address {
                address,
                has_back,
                has_forward,
            } => {
                writer.bytes(address.as_bytes(), MAX_ADDRESS)?;
                writer.0.extend([*has_back, *has_forward].map(u8::from));
                4
            }
            Self::Loaded => 5,
            Self::Request {
                request,
                method,
                address,
                headers,
            } => {
                writer.long(*request);
                writer.bytes(method.as_bytes(), MAX_TEXT)?;
                writer.bytes(address.as_bytes(), MAX_ADDRESS)?;
                writer.headers(headers)?;
                6
            }
            Self::Cancel(request) => {
                writer.long(*request);
                7
            }
            Self::Crashed(reason) => {
                writer.bytes(reason.as_bytes(), MAX_TEXT)?;
                8
            }
            Self::Alive(number) => {
                writer.long(*number);
                9
            }
        })
    }

    fn decode(kind: u8, reader: &mut Reader<'_>) -> Option<Self> {
        Some(match kind {
            1 => Self::Ready,
            2 => Self::Image(reader.size()?),
            3 => Self::Title(reader.text(MAX_TEXT)?),
            4 => Self::Address {
                address: reader.text(MAX_ADDRESS)?,
                has_back: reader.flag()?,
                has_forward: reader.flag()?,
            },
            5 => Self::Loaded,
            6 => Self::Request {
                request: reader.long()?,
                method: reader.text(MAX_TEXT)?,
                address: reader.text(MAX_ADDRESS)?,
                headers: reader.headers()?,
            },
            7 => Self::Cancel(reader.long()?),
            8 => Self::Crashed(reader.text(MAX_TEXT)?),
            9 => Self::Alive(reader.long()?),
            _ => return None,
        })
    }
}
