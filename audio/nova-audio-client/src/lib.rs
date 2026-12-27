//! Accesso dei programmi al servizio audio.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_audio_protocol::{MAX_ANSWER, MAX_LENGTH, PROTOCOL, Request, reply};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message, Received, wait};
use nova_sound::Broken;
use nova_sound_port::{Receiver, Sender};

pub use nova_audio_protocol::{
    AUTOMATIC, Access, Device, Position, Refusal, SERVICE, Status, Tone, Use, Volume, WHOLE,
};
pub use nova_sound::{CHANNELS, Direction, Frame, Name, PERIOD, Period, RATE, SILENCE};

/// Un servizio bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il servizio ha rifiutato la richiesta.
    Refused(Refusal),
    /// Il servizio non risponde, non rispetta il protocollo oppure non c'è più.
    Unavailable,
    /// Il servizio ha chiuso la porta: il permesso è stato tolto, oppure il servizio si è interrotto.
    Closed,
    TimedOut,
}

impl From<Broken> for Error {
    fn from(_: Broken) -> Self {
        Self::Closed
    }
}

/// Servizio audio.
#[derive(Debug)]
pub struct Audio(pub Channel);

impl Audio {
    /// Apre una porta per riprodurre.
    pub fn play(&self) -> Result<Playback, Error> {
        let (handles, channel) = self.open(Request::Play)?;
        let port = Sender::accept(handles).ok_or(Error::Unavailable)?;
        Ok(Playback { port, channel })
    }

    /// Apre una porta per registrare. La registrazione comincia subito.
    pub fn record(&self) -> Result<Recording, Error> {
        let (handles, channel) = self.open(Request::Record)?;
        let port = Receiver::accept(handles).ok_or(Error::Unavailable)?;
        Ok(Recording { port, channel })
    }

    /// Chiede un canale da consegnare a un altro programma, e il numero con cui controllarlo. Di `access`
    /// vale solo ciò che può fare anche questo.
    pub fn share(&self, access: Access) -> Result<(Self, u32), Error> {
        self.request_share(access, TIMEOUT)
            .and_then(|()| self.receive_share(TIMEOUT))
            .unwrap_or(Err(Error::Unavailable))
    }

    /// Prima metà di [`Self::share`], per chi intanto deve attendere anche altro.
    pub fn request_share(
        &self,
        access: Access,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        self.send(Request::Share(access), timeout)
    }

    /// Seconda metà di [`Self::share`]. L'errore esterno riguarda il canale verso il servizio.
    pub fn receive_share(
        &self,
        timeout: Option<Duration>,
    ) -> Result<Result<(Self, u32), Error>, CallError> {
        let mut data = [0; MAX_ANSWER];
        let received = self.0.receive(&mut data, timeout)?;
        Ok(check(&received, &data, reply::SHARED).and_then(|()| {
            let [channel, ..] = received.handles;
            let number = data[..received.length].try_into();
            let number = number.map_err(|_| Error::Unavailable)?;
            let channel = channel.ok_or(Error::Refused(Refusal::Full))?;
            Ok((Self(Channel(channel)), u32::from_le_bytes(number)))
        }))
    }

    /// Cambia il volume di un programma creato da questo, oppure di tutto il computer con [`WHOLE`].
    pub fn set_volume(&self, target: u32, volume: Volume) -> Result<(), Error> {
        let request = Request::SetVolume(target, volume);
        self.ask(request, reply::DONE).map(drop)
    }

    /// Cambia bassi e acuti di tutto il computer.
    pub fn set_tone(&self, tone: Tone) -> Result<(), Error> {
        self.ask(Request::SetTone(tone), reply::DONE).map(drop)
    }

    /// Sposta a sinistra o a destra il suono di un programma creato da questo.
    pub fn set_position(&self, target: u32, position: Position) -> Result<(), Error> {
        let request = Request::SetPosition(target, position);
        self.ask(request, reply::DONE).map(drop)
    }

    /// Cambia i permessi di un programma creato da questo. Le porte non più permesse si chiudono subito.
    pub fn set_access(&self, target: u32, access: Access) -> Result<(), Error> {
        let request = Request::SetAccess(target, access);
        self.ask(request, reply::DONE).map(drop)
    }

    /// Stato di un programma creato da questo, oppure di tutto il computer con [`WHOLE`].
    pub fn status(&self, target: u32) -> Result<Status, Error> {
        let (received, data) = self.ask(Request::Status(target), reply::STATUS)?;
        Status::decode(&data[..received.length]).ok_or(Error::Unavailable)
    }

    /// Dispositivi che riproducono o registrano, dal preferito. Se uno si collega o si toglie durante la lettura un altro
    /// può mancare o comparire due volte.
    pub fn devices(&self) -> impl Iterator<Item = Result<Device, Error>> {
        (0..=u8::MAX).map_while(|position| {
            match self.ask(Request::Device(position), reply::DEVICE) {
                Ok((received, data)) => {
                    let device = Device::decode(&data[..received.length]);
                    Some(device.ok_or(Error::Unavailable))
                }
                Err(Error::Refused(Refusal::NotFound)) => None,
                Err(error) => Some(Err(error)),
            }
        })
    }

    /// Sceglie il dispositivo per una direzione, finché non viene tolto. Con [`AUTOMATIC`] torna a scegliere il servizio.
    pub fn choose(&self, direction: Direction, device: u32) -> Result<(), Error> {
        let request = Request::Choose(direction, device);
        self.ask(request, reply::DONE).map(drop)
    }

    fn open(&self, request: Request) -> Result<([Handle; 3], Channel), Error> {
        match self.ask(request, reply::OPENED)?.0.handles {
            [Some(memory), Some(other), Some(wake), Some(channel)] => {
                Ok(([memory, other, wake], Channel(channel)))
            }
            _ => Err(Error::Unavailable),
        }
    }

    /// Invia una richiesta e attende la risposta del tipo `expected`.
    fn ask(&self, request: Request, expected: u32) -> Result<(Received, [u8; MAX_ANSWER]), Error> {
        let mut answer = [0; MAX_ANSWER];
        let received = self
            .send(request, TIMEOUT)
            .and_then(|()| self.0.receive(&mut answer, TIMEOUT))
            .map_err(|_| Error::Unavailable)?;
        check(&received, &answer, expected)?;
        Ok((received, answer))
    }

    fn send(&self, request: Request, timeout: Option<Duration>) -> Result<(), CallError> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        self.0.send(&mut message, timeout)
    }
}

/// Controlla che la risposta sia del tipo `expected`.
fn check(received: &Received, data: &[u8], expected: u32) -> Result<(), Error> {
    if received.protocol != PROTOCOL {
        return Err(Error::Unavailable);
    }
    if received.kind == expected {
        return Ok(());
    }
    let refusal = Refusal::decode(&data[..received.length]);
    let refusal = refusal.filter(|_| received.kind == reply::REFUSED);
    Err(refusal.map_or(Error::Unavailable, Error::Refused))
}

/// Attende una novità sulla porta.
fn wait_news(event: &Handle, channel: &Channel, end: Option<Duration>) -> Result<(), Error> {
    let left = end.map(|end| end.saturating_sub(nova_rt::now()));
    match wait(&[event, &channel.0], left) {
        Ok(0) => Ok(()),
        Err(CallError::TimedOut) => Err(Error::TimedOut),
        // Il servizio non invia messaggi su questo canale: può solo chiuderlo.
        _ => Err(Error::Closed),
    }
}

/// Porta per riprodurre. Lasciandola, il suono non ancora uscito va perso.
pub struct Playback {
    port: Sender,
    channel: Channel,
}

impl Playback {
    /// Aggiunge un periodo, attendendo se non c'è posto. Più periodi sono in attesa, più il suono è
    /// protetto dai ritardi del programma, ma più tardi esce.
    pub fn write(&mut self, period: &Period, timeout: Option<Duration>) -> Result<(), Error> {
        let end = timeout.map(|timeout| nova_rt::now() + timeout);
        while !self.port.send(period)? {
            wait_news(self.port.event(), &self.channel, end)?;
        }
        self.port.notify().map_err(|_| Error::Closed)
    }

    /// Oggetti da attendere, per chi intanto fa altro: uno cambia quando c'è di nuovo posto o quando la
    /// porta si chiude.
    #[must_use]
    pub fn handles(&self) -> [&Handle; 2] {
        [self.port.event(), &self.channel.0]
    }

    /// Periodi che il servizio non ha ancora preso.
    pub fn waiting(&self) -> Result<u32, Error> {
        Ok(self.port.waiting()?)
    }

    /// Attende che il servizio abbia preso tutto. Il suono finisce di uscire pochi millesimi di secondo
    /// dopo, anche se nel frattempo si lascia la porta.
    pub fn drain(&self, timeout: Option<Duration>) -> Result<(), Error> {
        let end = timeout.map(|timeout| nova_rt::now() + timeout);
        while self.waiting()? > 0 {
            wait_news(self.port.event(), &self.channel, end)?;
        }
        Ok(())
    }
}

/// Porta per registrare.
pub struct Recording {
    port: Receiver,
    channel: Channel,
}

impl Recording {
    /// Attende il prossimo periodo. Chi non legge in tempo perde periodi interi.
    pub fn read(&mut self, timeout: Option<Duration>) -> Result<Period, Error> {
        let end = timeout.map(|timeout| nova_rt::now() + timeout);
        loop {
            if let Some(period) = self.port.receive()? {
                self.port.notify().map_err(|_| Error::Closed)?;
                return Ok(period);
            }
            wait_news(self.port.event(), &self.channel, end)?;
        }
    }
}
