//! Scheda audio virtuale VirtIO.

mod commands;
mod periods;

use nova_driver::Error;
use nova_driver::virtio::transport;
use nova_rt::device::Control;
use nova_sound::{Direction, PERIOD_LENGTH};
use nova_sound_port::{Receiver, Sender};
use nova_sound_server::{Card, Moved};
use nova_virtio::Transport;

use crate::card::{Device, Events};
use commands::Commands;
use periods::{Periods, Returned};

/// Posizione, nei registri della scheda, del numero di flussi.
const STREAMS: usize = 4;

pub(crate) struct VirtioCard {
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
    is_started: bool,
}

impl Stream {
    fn new(control: &Control, transport: &Transport, direction: Direction) -> Result<Self, Error> {
        Ok(Self {
            number: None,
            periods: Periods::new(control, transport, direction)?,
            is_started: false,
        })
    }

    /// Avvisa la scheda dei posti che ha ricevuto.
    fn finish(&mut self, commands: &mut Commands, number: u32) -> Result<(), Error> {
        self.periods.notify();
        if !self.is_started {
            commands.start(number)?;
            self.is_started = true;
        }
        Ok(())
    }
}

impl VirtioCard {
    pub(crate) fn start(control: Control) -> Result<Self, Error> {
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

    fn stream(&self, direction: Direction) -> &Stream {
        match direction {
            Direction::Playback => &self.playback,
            Direction::Capture => &self.capture,
        }
    }
}

impl Device for VirtioCard {
    fn events(&self) -> Events<'_> {
        [&self.playback, &self.capture].map(|stream| Some(stream.periods.interrupt()))
    }
}

impl Card for VirtioCard {
    fn has(&self, direction: Direction) -> bool {
        self.stream(direction).number.is_some()
    }

    fn open(&mut self, direction: Direction) -> Result<bool, Error> {
        match self.stream(direction).number {
            Some(number) => self.commands.prepare(number),
            None => Ok(false),
        }
    }

    fn close(&mut self, direction: Direction) -> Result<(), Error> {
        let stream = match direction {
            Direction::Playback => &mut self.playback,
            Direction::Capture => &mut self.capture,
        };
        let Some(number) = stream.number else {
            return Ok(());
        };
        let is_started = core::mem::take(&mut stream.is_started);
        self.commands.release(number, is_started)?;
        while stream.periods.take(&mut self.data)?.is_some() {}
        if stream.periods.is_idle() {
            Ok(())
        } else {
            Err(nova_virtio::Error::Response.into())
        }
    }

    fn play(&mut self, port: &mut Receiver) -> Moved {
        let stream = &mut self.playback;
        let Some(number) = stream.number else {
            return Ok(Ok(()));
        };
        let data = &mut self.data;
        while let Some(returned) = stream.periods.take(data)? {
            if returned != Returned::Whole {
                return Err(nova_virtio::Error::Response.into());
            }
            port.finish();
        }
        let mut moved = false;
        // I posti sono quanti quelli della porta: chi rispetta il protocollo ne trova sempre uno.
        while stream.periods.has_room() {
            match port.take_bytes(data) {
                Ok(true) => stream.periods.play(number, data)?,
                Ok(false) => break,
                Err(broken) => return Ok(Err(broken)),
            }
            moved = true;
        }
        if moved {
            stream.finish(&mut self.commands, number)?;
        }
        Ok(Ok(()))
    }

    fn record(&mut self, port: &mut Sender) -> Moved {
        let stream = &mut self.capture;
        let Some(number) = stream.number else {
            return Ok(Ok(()));
        };
        let data = &mut self.data;
        while let Some(returned) = stream.periods.take(data)? {
            // Senza posto nella porta il periodo va perso.
            if returned == Returned::Whole
                && let Err(broken) = port.send_bytes(data)
            {
                return Ok(Err(broken));
            }
        }
        if stream.periods.has_room() {
            stream.periods.offer(number)?;
            stream.finish(&mut self.commands, number)?;
        }
        Ok(Ok(()))
    }
}
