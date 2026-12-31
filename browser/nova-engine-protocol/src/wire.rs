//! Forma dei messaggi: tipo in un byte, lunghezza in quattro, contenuto.

use std::io::{self, Read, Write};

use crate::{
    Answer, Area, Button, Choice, Command, Cursor, Event, Header, Key, MAX_ADDRESS, MAX_CHOICE,
    MAX_CHOICES, MAX_CLIPBOARD, MAX_COOKIES, MAX_FOUND, MAX_HEADER, MAX_HEADERS, MAX_HOST,
    MAX_KINDS, MAX_LENGTH, MAX_PART, MAX_SITES, MAX_TEXT, Modifiers, OWN_TABS, Point, Question,
    Reply, Request, SCALES, SOUND_FRAME, Site, Size, Step, Traces, WINDOW, ZOOMS,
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

    fn huge(&mut self, number: u64) {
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

    fn flags(&mut self, flags: &[bool]) {
        self.0.extend(flags.iter().copied().map(u8::from));
    }

    fn modifiers(&mut self, held: Modifiers) {
        self.flags(&[held.shift, held.control, held.alt]);
    }

    fn question(&mut self, question: &Question) -> Option<()> {
        match question {
            Question::Alert(message) => {
                self.0.push(0);
                self.bytes(message.as_bytes(), MAX_TEXT)
            }
            Question::Confirm(message) => {
                self.0.push(1);
                self.bytes(message.as_bytes(), MAX_TEXT)
            }
            Question::Text { message, value } => {
                self.0.push(2);
                self.bytes(message.as_bytes(), MAX_TEXT)?;
                self.bytes(value.as_bytes(), MAX_TEXT)
            }
            Question::Choice {
                area,
                is_multiple,
                choices,
            } => {
                self.0.push(3);
                self.point(area.start);
                self.number(area.width);
                self.number(area.height);
                self.flags(&[*is_multiple]);
                if choices.len() > MAX_CHOICES {
                    return None;
                }
                self.number(choices.len() as u16);
                for choice in choices {
                    self.bytes(choice.label.as_bytes(), MAX_CHOICE)?;
                    self.flags(&[choice.is_title, choice.is_disabled, choice.is_selected]);
                }
                Some(())
            }
            Question::Notifications => {
                self.0.push(4);
                Some(())
            }
        }
    }

    fn answer(&mut self, answer: &Answer) -> Option<()> {
        match answer {
            Answer::Dismiss => self.0.push(0),
            Answer::Confirm => self.0.push(1),
            Answer::Text(text) => {
                self.0.push(2);
                self.bytes(text.as_bytes(), MAX_TEXT)?;
            }
            Answer::Choices(places) => {
                self.0.push(3);
                if places.len() > MAX_CHOICES {
                    return None;
                }
                self.number(places.len() as u16);
                places.iter().for_each(|place| self.number(*place));
            }
        }
        Some(())
    }

    fn reply(&mut self, reply: &Reply) -> Option<()> {
        match reply {
            Reply::Connected { is_multiplexed } => {
                self.0.push(0);
                self.flags(&[*is_multiplexed]);
            }
            Reply::Data(data) => {
                self.0.push(1);
                self.bytes(data, MAX_PART)?;
            }
            Reply::Sent(count) => {
                self.0.push(2);
                self.long(*count);
            }
            Reply::Ended => self.0.push(3),
            Reply::Broken => self.0.push(4),
            Reply::Stopped => self.0.push(5),
            Reply::Useless => self.0.push(6),
        }
        Some(())
    }

    fn sites(&mut self, count: usize) -> Option<()> {
        self.number(u16::try_from(count).ok().filter(|_| count <= MAX_SITES)?);
        Some(())
    }

    fn request(&mut self, request: &Request) -> Option<()> {
        match request {
            Request::Connect {
                host,
                port,
                is_encrypted,
                can_multiplex,
            } => {
                self.0.push(0);
                self.bytes(host.as_bytes(), MAX_HOST)?;
                self.number(*port);
                self.flags(&[*is_encrypted, *can_multiplex]);
            }
            Request::Data(data) => {
                self.0.push(1);
                self.bytes(data, MAX_PART)?;
            }
            Request::Read(count) => {
                self.0.push(2);
                self.long(*count);
            }
            Request::Finish => self.0.push(3),
            Request::Close => self.0.push(4),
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

    fn huge(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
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

    fn modifiers(&mut self) -> Option<Modifiers> {
        Some(Modifiers {
            shift: self.flag()?,
            control: self.flag()?,
            alt: self.flag()?,
        })
    }

    fn cursor(&mut self) -> Option<Cursor> {
        CURSORS.get(usize::from(self.byte()?)).copied()
    }

    /// Numero di elementi che seguono, al massimo [`MAX_CHOICES`].
    fn count(&mut self) -> Option<usize> {
        Some(usize::from(self.number()?)).filter(|count| *count <= MAX_CHOICES)
    }

    fn sites(&mut self) -> Option<usize> {
        Some(usize::from(self.number()?)).filter(|count| *count <= MAX_SITES)
    }

    fn question(&mut self) -> Option<Question> {
        Some(match self.byte()? {
            0 => Question::Alert(self.text(MAX_TEXT)?),
            1 => Question::Confirm(self.text(MAX_TEXT)?),
            2 => Question::Text {
                message: self.text(MAX_TEXT)?,
                value: self.text(MAX_TEXT)?,
            },
            3 => Question::Choice {
                area: Area {
                    start: self.point()?,
                    width: self.number()?,
                    height: self.number()?,
                },
                is_multiple: self.flag()?,
                choices: (0..self.count()?)
                    .map(|_| {
                        Some(Choice {
                            label: self.text(MAX_CHOICE)?,
                            is_title: self.flag()?,
                            is_disabled: self.flag()?,
                            is_selected: self.flag()?,
                        })
                    })
                    .collect::<Option<_>>()?,
            },
            4 => Question::Notifications,
            _ => return None,
        })
    }

    fn answer(&mut self) -> Option<Answer> {
        Some(match self.byte()? {
            0 => Answer::Dismiss,
            1 => Answer::Confirm,
            2 => Answer::Text(self.text(MAX_TEXT)?),
            3 => {
                let count = self.count()?;
                Answer::Choices((0..count).map(|_| self.number()).collect::<Option<_>>()?)
            }
            _ => return None,
        })
    }

    /// Byte che si possono mandare in più.
    fn credit(&mut self) -> Option<u32> {
        self.long().filter(|count| (1..=WINDOW).contains(count))
    }

    fn reply(&mut self) -> Option<Reply> {
        Some(match self.byte()? {
            0 => Reply::Connected {
                is_multiplexed: self.flag()?,
            },
            1 => Reply::Data(self.bytes(MAX_PART)?),
            2 => Reply::Sent(self.credit()?),
            3 => Reply::Ended,
            4 => Reply::Broken,
            5 => Reply::Stopped,
            6 => Reply::Useless,
            _ => return None,
        })
    }

    fn request(&mut self) -> Option<Request> {
        Some(match self.byte()? {
            0 => Request::Connect {
                host: self.text(MAX_HOST)?,
                port: self.number()?,
                is_encrypted: self.flag()?,
                can_multiplex: self.flag()?,
            },
            1 => Request::Data(self.bytes(MAX_PART)?),
            2 => Request::Read(self.credit()?),
            3 => Request::Finish,
            4 => Request::Close,
            _ => return None,
        })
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

/// Il numero di una forma è il suo posto.
const CURSORS: [Cursor; 10] = [
    Cursor::Arrow,
    Cursor::Text,
    Cursor::Hand,
    Cursor::Wait,
    Cursor::Forbidden,
    Cursor::ResizeHorizontal,
    Cursor::ResizeVertical,
    Cursor::ResizeFalling,
    Cursor::ResizeRising,
    Cursor::Hidden,
];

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
            Self::KeyDown(key, held) => {
                writer.key(*key);
                writer.modifiers(*held);
                9
            }
            Self::KeyUp(key, held) => {
                writer.key(*key);
                writer.modifiers(*held);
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
            Self::Go(request) => {
                writer.long(*request);
                39
            }
            Self::Follow(address) => {
                writer.bytes(address.as_bytes(), MAX_ADDRESS)?;
                40
            }
            Self::Rest => 41,
            Self::Cookies(site, cookies) => {
                writer.bytes(site.as_bytes(), MAX_HOST)?;
                writer.bytes(cookies.as_bytes(), MAX_COOKIES)?;
                42
            }
            Self::Ping(number) => {
                writer.long(*number);
                16
            }
            Self::Reload => 17,
            Self::Scale(percent) => {
                writer.number(*percent);
                18
            }
            Self::Zoom(percent) => {
                writer.number(*percent);
                32
            }
            Self::Find(text, step) => {
                writer.bytes(text.as_bytes(), MAX_FOUND)?;
                writer.0.push(match step {
                    Step::Here => 0,
                    Step::Next => 1,
                    Step::Previous => 2,
                });
                33
            }
            Self::Leave => 19,
            Self::Copy => 20,
            Self::Cut => 21,
            Self::Paste(text) => {
                writer.bytes(text.as_bytes(), MAX_CLIPBOARD)?;
                22
            }
            Self::Answer(question, answer) => {
                writer.long(*question);
                writer.answer(answer)?;
                23
            }
            Self::Link(connection, reply) => {
                writer.long(*connection);
                writer.reply(reply)?;
                24
            }
            Self::Tab(tab) => {
                writer.long(*tab);
                25
            }
            Self::Show(tab) => {
                writer.long(*tab);
                26
            }
            Self::Close(tab) => {
                writer.long(*tab);
                27
            }
            Self::Sites => 28,
            Self::Forget(site, traces) => {
                writer.flags(&[site.is_some(), traces.cookies, traces.data, traces.copies]);
                writer.bytes(site.as_deref().unwrap_or_default().as_bytes(), MAX_HOST)?;
                29
            }
            Self::Trust(sites) => {
                writer.sites(sites.len())?;
                for site in sites {
                    writer.bytes(site.as_bytes(), MAX_HOST)?;
                }
                30
            }
            Self::Shield { kinds, allowed } => {
                writer
                    .0
                    .push(Some(*kinds).filter(|kinds| *kinds <= MAX_KINDS)?);
                writer.sites(allowed.len())?;
                for site in allowed {
                    writer.bytes(site.as_bytes(), MAX_HOST)?;
                }
                38
            }
            Self::Restore(cookies) => {
                writer.bytes(cookies.as_bytes(), MAX_COOKIES)?;
                34
            }
            Self::Programs(part) => {
                writer.bytes(part, MAX_PART)?;
                35
            }
            Self::Finish => 36,
            Self::Heard(sound, count) => {
                writer.long(*sound);
                writer.huge(*count);
                37
            }
            Self::Download(number, is_wanted) => {
                writer.long(*number);
                writer.flags(&[*is_wanted]);
                31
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
            9 => Self::KeyDown(reader.key()?, reader.modifiers()?),
            10 => Self::KeyUp(reader.key()?, reader.modifiers()?),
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
            17 => Self::Reload,
            18 => Self::Scale(reader.number().filter(|percent| SCALES.contains(percent))?),
            19 => Self::Leave,
            20 => Self::Copy,
            21 => Self::Cut,
            22 => Self::Paste(reader.text(MAX_CLIPBOARD)?),
            23 => Self::Answer(reader.long()?, reader.answer()?),
            24 => Self::Link(reader.long()?, reader.reply()?),
            25 => Self::Tab(reader.long()?),
            26 => Self::Show(reader.long()?),
            27 => Self::Close(reader.long()?),
            28 => Self::Sites,
            29 => {
                let is_one = reader.flag()?;
                let traces = Traces {
                    cookies: reader.flag()?,
                    data: reader.flag()?,
                    copies: reader.flag()?,
                };
                let site = reader.text(MAX_HOST)?;
                if site.is_empty() == is_one {
                    return None;
                }
                Self::Forget(is_one.then_some(site), traces)
            }
            30 => {
                let count = reader.sites()?;
                let sites = (0..count).map(|_| reader.text(MAX_HOST));
                Self::Trust(sites.collect::<Option<_>>()?)
            }
            31 => Self::Download(reader.long()?, reader.flag()?),
            32 => Self::Zoom(reader.number().filter(|percent| ZOOMS.contains(percent))?),
            33 => Self::Find(
                reader.text(MAX_FOUND)?,
                match reader.byte()? {
                    0 => Step::Here,
                    1 => Step::Next,
                    2 => Step::Previous,
                    _ => return None,
                },
            ),
            39 => Self::Go(reader.long()?),
            40 => Self::Follow(reader.text(MAX_ADDRESS)?),
            41 => Self::Rest,
            42 => Self::Cookies(reader.text(MAX_HOST)?, reader.text(MAX_COOKIES)?),
            34 => Self::Restore(reader.text(MAX_COOKIES)?),
            35 => Self::Programs(reader.bytes(MAX_PART)?),
            36 => Self::Finish,
            37 => Self::Heard(reader.long()?, reader.huge()?),
            38 => {
                let kinds = reader.byte().filter(|kinds| *kinds <= MAX_KINDS)?;
                let count = reader.sites()?;
                let allowed = (0..count).map(|_| reader.text(MAX_HOST));
                Self::Shield {
                    kinds,
                    allowed: allowed.collect::<Option<_>>()?,
                }
            }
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
                is_page,
                method,
                address,
                headers,
            } => {
                writer.long(*request);
                writer.flags(&[*is_page]);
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
            Self::Loading => 10,
            Self::Cursor(cursor) => {
                let place = CURSORS.iter().position(|other| other == cursor)?;
                writer.0.push(place as u8);
                11
            }
            Self::Copied(text) => {
                writer.bytes(text.as_bytes(), MAX_CLIPBOARD)?;
                12
            }
            Self::Ask(number, question) => {
                writer.long(*number);
                writer.question(question)?;
                13
            }
            Self::Withdraw(number) => {
                writer.long(*number);
                14
            }
            Self::Visit {
                request,
                address,
                can_move,
            } => {
                writer.long(*request);
                writer.flags(&[*can_move]);
                writer.bytes(address.as_bytes(), MAX_ADDRESS)?;
                15
            }
            Self::Link(connection, request) => {
                writer.long(*connection);
                writer.request(request)?;
                16
            }
            Self::Failed(address) => {
                writer.bytes(address.as_bytes(), MAX_ADDRESS)?;
                17
            }
            Self::Tab(tab) => {
                writer.long(*tab);
                18
            }
            Self::Opened(tab) => {
                writer.long(*tab);
                19
            }
            Self::Closed => 20,
            Self::Sites(sites) => {
                writer.sites(sites.len())?;
                for site in sites {
                    writer.bytes(site.name.as_bytes(), MAX_HOST)?;
                    writer.flags(&[site.has_cookies, site.has_data]);
                }
                21
            }
            Self::Notify { title, text } => {
                writer.bytes(title.as_bytes(), MAX_TEXT)?;
                writer.bytes(text.as_bytes(), MAX_TEXT)?;
                22
            }
            Self::Download {
                number,
                tab,
                host,
                name,
                length,
            } => {
                writer.long(*number);
                writer.long(*tab);
                writer.bytes(host.as_bytes(), MAX_HOST)?;
                writer.bytes(name.as_bytes(), MAX_TEXT)?;
                writer.flags(&[length.is_some()]);
                let length = length.unwrap_or_default();
                writer.long((length >> 32) as u32);
                writer.long(length as u32);
                23
            }
            Self::Piece(number, data) => {
                writer.long(*number);
                writer.bytes(data, MAX_PART)?;
                24
            }
            Self::Downloaded(number, is_complete) => {
                writer.long(*number);
                writer.flags(&[*is_complete]);
                25
            }
            Self::Found(place, count) => {
                writer.long(*place);
                writer.long(*count);
                26
            }
            Self::Cookies {
                known,
                lasting,
                passing,
            } => {
                writer.long(*known);
                writer.bytes(lasting.as_bytes(), MAX_COOKIES)?;
                writer.bytes(passing.as_bytes(), MAX_COOKIES)?;
                27
            }
            Self::Programs(part) => {
                writer.bytes(part, MAX_PART)?;
                28
            }
            Self::Sound(sound, part) => {
                writer.long(*sound);
                writer.bytes(part, MAX_PART)?;
                29
            }
            Self::Hush(sound) => {
                writer.long(*sound);
                30
            }
            Self::Blocked(host) => {
                writer.bytes(host.as_bytes(), MAX_HOST)?;
                31
            }
            Self::Password => 32,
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
                is_page: reader.flag()?,
                method: reader.text(MAX_TEXT)?,
                address: reader.text(MAX_ADDRESS)?,
                headers: reader.headers()?,
            },
            7 => Self::Cancel(reader.long()?),
            8 => Self::Crashed(reader.text(MAX_TEXT)?),
            9 => Self::Alive(reader.long()?),
            10 => Self::Loading,
            11 => Self::Cursor(reader.cursor()?),
            12 => Self::Copied(reader.text(MAX_CLIPBOARD)?),
            13 => Self::Ask(reader.long()?, reader.question()?),
            14 => Self::Withdraw(reader.long()?),
            15 => Self::Visit {
                request: reader.long()?,
                can_move: reader.flag()?,
                address: reader.text(MAX_ADDRESS)?,
            },
            16 => Self::Link(reader.long()?, reader.request()?),
            17 => Self::Failed(reader.text(MAX_ADDRESS)?),
            18 => Self::Tab(reader.long()?),
            19 => Self::Opened(reader.long().filter(|tab| *tab >= OWN_TABS)?),
            20 => Self::Closed,
            21 => {
                let count = reader.sites()?;
                let site = |_| {
                    Some(Site {
                        name: reader.text(MAX_HOST)?,
                        has_cookies: reader.flag()?,
                        has_data: reader.flag()?,
                    })
                };
                Self::Sites((0..count).map(site).collect::<Option<_>>()?)
            }
            22 => Self::Notify {
                title: reader.text(MAX_TEXT)?,
                text: reader.text(MAX_TEXT)?,
            },
            23 => Self::Download {
                number: reader.long()?,
                tab: reader.long()?,
                host: reader.text(MAX_HOST)?,
                name: reader.text(MAX_TEXT)?,
                length: {
                    let is_known = reader.flag()?;
                    let length = u64::from(reader.long()?) << 32 | u64::from(reader.long()?);
                    is_known.then_some(length)
                },
            },
            24 => Self::Piece(reader.long()?, reader.bytes(MAX_PART)?),
            25 => Self::Downloaded(reader.long()?, reader.flag()?),
            26 => {
                let (place, count) = (reader.long()?, reader.long()?);
                // Uno selezionato c'è sempre, se ce n'è almeno uno.
                if place > count || (place == 0) != (count == 0) {
                    return None;
                }
                Self::Found(place, count)
            }
            27 => Self::Cookies {
                known: reader.long()?,
                lasting: reader.text(MAX_COOKIES)?,
                passing: reader.text(MAX_COOKIES)?,
            },
            28 => Self::Programs(reader.bytes(MAX_PART)?),
            29 => {
                let sound = reader.long()?;
                let part = reader.bytes(MAX_PART)?;
                Self::Sound(
                    sound,
                    Some(part).filter(|part| part.len().is_multiple_of(SOUND_FRAME))?,
                )
            }
            30 => Self::Hush(reader.long()?),
            31 => Self::Blocked(reader.text(MAX_HOST)?),
            32 => Self::Password,
            _ => return None,
        })
    }
}
