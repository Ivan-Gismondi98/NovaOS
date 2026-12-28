//! Suono con il protocollo di PulseAudio, senza la sua libreria. Ciò che esce è controllato da `tools/nova-dev`, `sound.rs`.

use std::env;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;

use super::sound::first;

const REPLY: u32 = 2;
const PLAY: u32 = 3;
const STOP: u32 = 4;
const RECORD: u32 = 5;
const AUTHORIZE: u32 = 8;
const SET_NAME: u32 = 9;
const DRAIN: u32 = 12;
const PAUSE_RECORDING: u32 = 58;
const REQUEST: u32 = 61;

const CONTROL: u32 = u32::MAX;
const NONE: u32 = u32::MAX;
const ACCESS: u32 = 1;

const SHORT: u8 = 3;
const FLOAT: u8 = 5;

struct Client {
    stream: UnixStream,
    tag: u32,
    /// Byte che il servizio ha chiesto, oltre a quelli della prima risposta.
    requested: usize,
}

/// Messaggio ricevuto: canale e contenuto.
type Message = (u32, Vec<u8>);

fn number(value: u32) -> Vec<u8> {
    let [a, b, c, d] = value.to_be_bytes();
    vec![b'L', a, b, c, d]
}

/// Numeri di 4 byte all'inizio di un messaggio.
fn numbers<const COUNT: usize>(data: &[u8]) -> [u32; COUNT] {
    let mut parts = data.chunks(5);
    std::array::from_fn(|_| match parts.next() {
        Some(&[b'L', a, b, c, d]) => u32::from_be_bytes([a, b, c, d]),
        other => panic!("numero atteso: {other:?}"),
    })
}

/// Formato e canali di un flusso, senza scegliere il dispositivo.
fn samples(kind: u8) -> Vec<u8> {
    let mut data = vec![b'a', kind, 2];
    data.extend(48_000_u32.to_be_bytes());
    data.extend([b'm', 2, 1, 2]);
    data.extend(number(NONE));
    data.push(b'N');
    data
}

impl Client {
    fn connect() -> io::Result<Self> {
        let server = env::var("PULSE_SERVER").unwrap();
        let mut client = Self {
            stream: UnixStream::connect(server.strip_prefix("unix:").unwrap())?,
            tag: 0,
            requested: 0,
        };
        let mut key = number(32);
        key.extend([b'x', 0, 0, 1, 0]);
        key.extend([0; 256]);
        let answer = client.ask(AUTHORIZE, &key)?.unwrap();
        assert_eq!(numbers(&answer), [32]);
        client.ask(SET_NAME, b"PN")?.unwrap();
        Ok(client)
    }

    fn send(&mut self, channel: u32, body: &[u8]) -> io::Result<()> {
        let mut data = Vec::new();
        for word in [body.len() as u32, channel, 0, 0, 0] {
            data.extend(word.to_be_bytes());
        }
        data.extend(body);
        self.stream.write_all(&data)
    }

    fn receive(&mut self) -> io::Result<Message> {
        let mut words = [[0; 4]; 5];
        self.stream.read_exact(words.as_flattened_mut())?;
        let [length, channel, ..] = words.map(u32::from_be_bytes);
        let mut body = vec![0; length as usize];
        self.stream.read_exact(&mut body)?;
        if channel == CONTROL && numbers(&body[..5]) == [REQUEST] {
            let [_, _, _, count] = numbers::<4>(&body);
            self.requested += count as usize;
        }
        Ok((channel, body))
    }

    /// Invia una richiesta e attende la risposta, oppure il numero dell'errore.
    fn ask(&mut self, command: u32, content: &[u8]) -> io::Result<Result<Vec<u8>, u32>> {
        self.tag += 1;
        let body = [&number(command)[..], &number(self.tag), content].concat();
        self.send(CONTROL, &body)?;
        loop {
            let (channel, mut body) = self.receive()?;
            if channel != CONTROL {
                continue;
            }
            let [kind, tag] = numbers(&body[..10]);
            if tag == self.tag {
                let rest = body.split_off(10);
                return Ok(if kind == REPLY {
                    Ok(rest)
                } else {
                    let [error] = numbers(&rest);
                    Err(error)
                });
            }
        }
    }

    /// Suona tutto, inviando solo ciò che il servizio chiede.
    fn play(&mut self, kind: u8, sound: &[u8]) -> io::Result<()> {
        let mut content = samples(kind);
        // Attese: la più lunga, poi quella voluta, che è breve, e due da scegliere.
        content.extend(number(NONE));
        content.push(b'0');
        for value in [20_000, NONE, NONE, 0] {
            content.extend(number(value));
        }
        content.extend([b'v', 2, 0, 1, 0, 0, 0, 1, 0, 0]);
        content.extend(b"000000000PN0000000");
        content.extend([b'B', 0]);
        let answer = self.ask(PLAY, &content)?.unwrap();
        let [stream, _, first, longest, target, start, least] = numbers::<7>(&answer[..35]);
        assert!(first == target && target <= longest && start <= target && least < target);
        self.requested = first as usize;
        let mut rest = sound;
        while !rest.is_empty() {
            while self.requested == 0 {
                self.receive()?;
            }
            // Non coincide con i campioni.
            let part;
            (part, rest) = rest.split_at(rest.len().min(self.requested).min(4999));
            self.requested -= part.len();
            self.send(stream, part)?;
        }
        self.ask(DRAIN, &number(stream))?.unwrap();
        self.ask(STOP, &number(stream))?.unwrap();
        let gone = self.ask(DRAIN, &number(stream))?;
        assert_eq!(gone, Err(5));
        Ok(())
    }

    /// Comincia a registrare, subito o in pausa. Restituisce il numero del flusso.
    fn listen(&mut self, is_paused: bool) -> io::Result<Result<u32, u32>> {
        let mut content = samples(SHORT);
        content.extend(number(NONE));
        content.push(if is_paused { b'1' } else { b'0' });
        content.extend(number(4000));
        content.extend(b"000000000PN");
        content.extend(number(NONE));
        content.extend(b"000");
        content.extend([b'B', 0]);
        content.extend([b'v', 2, 0, 1, 0, 0, 0, 1, 0, 0]);
        content.extend(b"00000");
        let answer = self.ask(RECORD, &content)?;
        Ok(answer.map(|answer| {
            let [stream] = numbers(&answer[..5]);
            stream
        }))
    }
}

pub(crate) fn check() -> io::Result<()> {
    let mut client = Client::connect()?;
    let sound: Vec<u8> = first().collect();
    client.play(SHORT, &sound)?;
    let values = sound
        .as_chunks()
        .0
        .iter()
        .map(|value| i16::from_le_bytes(*value));
    let precise = values.map(|value| f32::from(value) / 32_767.0);
    let precise: Vec<u8> = precise.flat_map(f32::to_le_bytes).collect();
    client.play(FLOAT, &precise)?;
    // In pausa il microfono resta spento, ma il permesso serve già.
    assert_eq!(client.listen(true)?, Err(ACCESS));
    // Una richiesta senza senso chiude la connessione.
    client.send(CONTROL, b"??")?;
    while client.receive().is_ok() {}
    println!("PulseAudio provato");
    Ok(())
}

/// Un secondo dal microfono, a partire da una pausa.
pub(crate) fn record() -> io::Result<()> {
    const LENGTH: usize = 48_000 * 4;
    let mut client = Client::connect()?;
    let stream = client.listen(true)?.unwrap();
    client
        .ask(PAUSE_RECORDING, &[&number(stream)[..], b"0"].concat())?
        .unwrap();
    let mut sound = Vec::new();
    while sound.len() < LENGTH {
        let (channel, body) = client.receive()?;
        if channel == stream {
            sound.extend(body);
        }
    }
    sound.truncate(LENGTH);
    std::fs::write("pulse.raw", sound)
}
