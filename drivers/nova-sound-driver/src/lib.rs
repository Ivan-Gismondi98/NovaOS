//! Scheda audio VirtIO: dichiarazione e driver. Il protocollo per i client è in `nova-sound`.
//!
//! La scheda lavora solo con la memoria del driver: i periodi si copiano da e verso la porta del
//! client, che così non può raggiungere le code della scheda e si può sostituire senza ripristinarla.

#![no_std]

mod device;
mod periods;

use nova_driver::virtio::transport;
use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_rt::CallError;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_sound::{
    Broken, CLOSE, DESCRIBE, Description, Direction, OPEN, PERIOD_LENGTH, PROTOCOL, reply,
};
use nova_sound_port::{Handles, Receiver, Sender};
use nova_virtio::{FIRST_DEVICE, Transport, VENDOR, kind};

use crate::device::Commands;
use crate::periods::{Periods, Returned};

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "audio",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: [
        Some(Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::SOUND,
        }),
        None,
        None,
        None,
    ],
    memory_access: true,
    is_realtime: true,
    pages: 400,
    response_limit: 4000,
};

/// Posizione, nei registri della scheda, del numero di flussi.
const STREAMS: usize = 4;

pub struct SoundDriver {
    commands: Commands,
    playback: Stream,
    capture: Stream,
    data: [u8; PERIOD_LENGTH],
    // Finché esiste, la scheda resta del driver.
    _control: Control,
}

/// Una direzione della scheda.
struct Stream {
    /// Flusso della scheda, se ne ha uno adatto.
    number: Option<u32>,
    periods: Periods,
    client: Option<Client>,
}

/// Client che usa una direzione. Finché c'è, il flusso della scheda è preparato.
struct Client {
    number: usize,
    port: Port,
    is_started: bool,
}

/// Lato del driver di una porta.
enum Port {
    Playback(Receiver),
    Capture(Sender),
}

impl Port {
    fn create(direction: Direction) -> Result<(Self, Handles), CallError> {
        Ok(match direction {
            Direction::Playback => {
                let (port, handles) = Receiver::create()?;
                (Self::Playback(port), handles)
            }
            Direction::Capture => {
                let (port, handles) = Sender::create()?;
                (Self::Capture(port), handles)
            }
        })
    }

    fn event(&self) -> &Handle {
        match self {
            Self::Playback(port) => port.event(),
            Self::Capture(port) => port.event(),
        }
    }

    fn notify(&mut self) -> Result<(), CallError> {
        match self {
            Self::Playback(port) => port.notify(),
            Self::Capture(port) => port.notify(),
        }
    }
}

impl Driver for SoundDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let transport = transport(&control)?;
        transport.start(0)?;
        let registers = transport
            .device_registers()
            .filter(|registers| registers.length() >= STREAMS + 4)
            .ok_or(nova_virtio::Error::Layout)?;
        let mut commands = Commands::new(&control, &transport)?;
        let mut playback = Stream::new(&control, &transport, Direction::Playback)?;
        let mut capture = Stream::new(&control, &transport, Direction::Capture)?;
        // La scheda risponde ai comandi solo quando tutte le code sono pronte.
        transport.finish();
        let count = registers.read(STREAMS);
        playback.number = commands.find(count, Direction::Playback)?;
        capture.number = commands.find(count, Direction::Capture)?;
        Ok(Self {
            commands,
            playback,
            capture,
            data: [0; PERIOD_LENGTH],
            _control: control,
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        let direction = Direction::decode(&buffer[..request.length]);
        match (request.kind, direction) {
            (DESCRIBE, _) if request.length == 0 => {
                let description = Description {
                    playback: self.playback.number.is_some(),
                    capture: self.capture.number.is_some(),
                };
                buffer[..Description::LENGTH].copy_from_slice(&description.encode());
                Ok(Reply {
                    length: Description::LENGTH,
                    ..Reply::new(reply::DESCRIPTION)
                })
            }
            (OPEN, Some(direction)) => self.open(request.client, direction),
            (CLOSE, Some(direction)) => {
                let commands = &mut self.commands;
                let stream = match direction {
                    Direction::Playback => &mut self.playback,
                    Direction::Capture => &mut self.capture,
                };
                if stream.belongs_to(request.client) {
                    stream.close(commands, &mut self.data)?;
                }
                Ok(Reply::new(reply::CLOSED))
            }
            _ => Ok(Reply::new(reply::REFUSED)),
        }
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        for stream in [&mut self.playback, &mut self.capture] {
            if stream.belongs_to(client) {
                stream.close(&mut self.commands, &mut self.data)?;
            }
        }
        Ok(())
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        [&self.playback, &self.capture]
            .into_iter()
            .flat_map(|stream| {
                let port = stream.client.as_ref().map(|client| client.port.event());
                [Some(stream.periods.interrupt()), port]
            })
            .flatten()
    }

    fn update(&mut self) -> Result<(), Error> {
        for stream in [&mut self.playback, &mut self.capture] {
            stream.update(&mut self.commands, &mut self.data)?;
        }
        Ok(())
    }
}

impl SoundDriver {
    fn open(&mut self, number: usize, direction: Direction) -> Result<Reply, Error> {
        let stream = match direction {
            Direction::Playback => &mut self.playback,
            Direction::Capture => &mut self.capture,
        };
        if let Some(client) = &stream.client
            && client.number != number
        {
            return Ok(Reply::new(reply::BUSY));
        }
        stream.close(&mut self.commands, &mut self.data)?;
        // La porta si crea prima di preparare la scheda: un errore non lascia nulla a metà.
        let (Some(device), Ok((port, handles))) = (stream.number, Port::create(direction)) else {
            return Ok(Reply::new(reply::REFUSED));
        };
        if !self.commands.prepare(device)? {
            return Ok(Reply::new(reply::REFUSED));
        }
        stream.client = Some(Client {
            number,
            port,
            is_started: false,
        });
        // Una registrazione comincia senza aspettare il client.
        stream.update(&mut self.commands, &mut self.data)?;
        Ok(Reply {
            handles,
            ..Reply::new(reply::OPENED)
        })
    }
}

impl Drop for SoundDriver {
    /// Riprende i periodi in sospeso: QEMU fino alla versione 10 non li abbandona quando la scheda viene
    /// ripristinata, e più tardi ne scriverebbe l'esito in memoria ormai di altri.
    fn drop(&mut self) {
        for stream in [&mut self.playback, &mut self.capture] {
            // Il driver sta terminando: se la scheda non risponde non resta altro da fare.
            let _ = stream.close(&mut self.commands, &mut self.data);
        }
    }
}

impl Stream {
    fn new(control: &Control, transport: &Transport, direction: Direction) -> Result<Self, Error> {
        Ok(Self {
            number: None,
            periods: Periods::new(control, transport, direction)?,
            client: None,
        })
    }

    fn belongs_to(&self, number: usize) -> bool {
        let client = self.client.as_ref();
        client.is_some_and(|client| client.number == number)
    }

    /// Ferma il suono e libera la direzione.
    fn close(
        &mut self,
        commands: &mut Commands,
        data: &mut [u8; PERIOD_LENGTH],
    ) -> Result<(), Error> {
        let (Some(client), Some(number)) = (self.client.take(), self.number) else {
            return Ok(());
        };
        commands.release(number, client.is_started)?;
        while self.periods.take(data)?.is_some() {}
        if self.periods.is_idle() {
            Ok(())
        } else {
            Err(nova_virtio::Error::Response.into())
        }
    }

    fn update(
        &mut self,
        commands: &mut Commands,
        data: &mut [u8; PERIOD_LENGTH],
    ) -> Result<(), Error> {
        let (Some(client), Some(number)) = (&mut self.client, self.number) else {
            return Ok(());
        };
        let moved = match &mut client.port {
            Port::Playback(port) => play(&mut self.periods, port, number, data)?,
            Port::Capture(port) => record(&mut self.periods, port, number, data)?,
        };
        let Ok(moved) = moved else {
            // Chi non rispetta il protocollo perde la porta.
            return self.close(commands, data);
        };
        if moved {
            self.periods.notify();
            if !client.is_started {
                commands.start(number)?;
                client.is_started = true;
            }
        }
        Ok(client.port.notify()?)
    }
}

/// Affida alla scheda i periodi del client e conclude quelli suonati. Restituisce `true` se la scheda ne
/// ha ricevuti.
fn play(
    periods: &mut Periods,
    port: &mut Receiver,
    stream: u32,
    data: &mut [u8; PERIOD_LENGTH],
) -> Result<Result<bool, Broken>, Error> {
    while let Some(returned) = periods.take(data)? {
        if returned != Returned::Whole {
            return Err(nova_virtio::Error::Response.into());
        }
        port.finish();
    }
    let mut moved = false;
    // I posti sono quanti quelli della porta: chi rispetta il protocollo ne trova sempre uno.
    while periods.has_room() {
        match port.take_bytes(data) {
            Ok(true) => periods.play(stream, data)?,
            Ok(false) => break,
            Err(broken) => return Ok(Err(broken)),
        }
        moved = true;
    }
    Ok(Ok(moved))
}

/// Consegna al client i periodi registrati. Restituisce `true` se la scheda ha ricevuto posti liberi.
fn record(
    periods: &mut Periods,
    port: &mut Sender,
    stream: u32,
    data: &mut [u8; PERIOD_LENGTH],
) -> Result<Result<bool, Broken>, Error> {
    while let Some(returned) = periods.take(data)? {
        // Senza posto nella porta il periodo va perso.
        if returned == Returned::Whole
            && let Err(broken) = port.send_bytes(data)
        {
            return Ok(Err(broken));
        }
    }
    let moved = periods.has_room();
    periods.offer(stream)?;
    Ok(Ok(moved))
}
