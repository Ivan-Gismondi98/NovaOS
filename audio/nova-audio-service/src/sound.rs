use alloc::vec::Vec;
use core::time::Duration;

use nova_audio_core::{Fade, Gain, Mix, Programs};
use nova_audio_protocol::{
    Access, MAX_LENGTH, Refusal, Request as Question, Status, Volume, WHOLE, reply,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle};
use nova_service::{MAX_MESSAGE, Reply, Request, Resources};
use nova_sound::{Broken, Description, Direction};
use nova_sound_port::{Card, CardError, Handles, Receiver, Sender};

/// Porte aperte, in tutto e per ogni programma. Il servizio attende anche sui loro canali.
const MAX_STREAMS: usize = 12;
const MAX_PER_PROGRAM: usize = 4;
/// Periodi preparati in anticipo per la scheda: 20 millisecondi. Meno riducono il ritardo ma, se il
/// servizio non viene eseguito in tempo, il suono si interrompe.
const AHEAD: u32 = 4;
/// Silenzio dopo il quale la scheda si ferma.
const IDLE: Duration = Duration::from_secs(1);
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Errori dopo i quali il servizio deve ripartire.
#[derive(Debug)]
pub(crate) enum Problem {
    /// Il driver non c'è, si è fermato o non segue il protocollo.
    Card,
    /// Il kernel ha rifiutato una richiesta.
    Call(#[expect(dead_code, reason = "compare nel registro")] CallError),
}

impl From<CallError> for Problem {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

impl From<CardError> for Problem {
    fn from(_: CardError) -> Self {
        Self::Card
    }
}

impl From<Broken> for Problem {
    fn from(_: Broken) -> Self {
        Self::Card
    }
}

/// Porta di un programma.
struct Stream {
    program: u32,
    port: Port,
    /// Il programma lo chiude quando lascia la porta, il servizio quando gliela toglie.
    channel: Channel,
}

enum Port {
    /// Con il volume alla fine dell'ultimo periodo.
    Playback(Receiver, Gain),
    Recording(Sender),
}

impl Stream {
    fn direction(&self) -> Direction {
        match self.port {
            Port::Playback(..) => Direction::Playback,
            Port::Recording(_) => Direction::Capture,
        }
    }

    fn is_allowed(&self, access: Access) -> bool {
        match self.port {
            Port::Playback(..) => access.can_play,
            Port::Recording(_) => access.can_record,
        }
    }
}

/// Uscita della scheda, in uso.
struct Output {
    port: Sender,
    /// Volume alla fine dell'ultimo periodo.
    gain: Gain,
    /// Da quando non c'è nulla da suonare.
    idle_since: Option<Duration>,
}

pub(crate) struct Sound {
    card: Card,
    offers: Description,
    output: Option<Output>,
    input: Option<Receiver>,
    pub(crate) programs: Programs,
    streams: Vec<Stream>,
    /// Volume di tutto il computer.
    volume: Volume,
    /// Segnalato da tutti i programmi: sapere quale non serve, perché le porte sono poche.
    wake: Event,
}

/// Il driver può non aver ancora notato la fine del servizio precedente.
fn retry<T>(mut open: impl FnMut() -> Result<T, CardError>) -> Result<T, Problem> {
    let end = nova_rt::now() + Duration::from_secs(1);
    loop {
        match open() {
            Err(CardError::Busy) if nova_rt::now() < end => {
                nova_rt::sleep(Duration::from_millis(5))?;
            }
            port => return Ok(port?),
        }
    }
}

impl Sound {
    pub(crate) fn open(card: Handle) -> Result<Self, Problem> {
        let card = Card::new(Channel(card));
        Ok(Self {
            offers: card.describe()?,
            card,
            output: None,
            input: None,
            programs: Programs::default(),
            streams: Vec::new(),
            volume: Volume::FULL,
            wake: Event::new()?,
        })
    }

    pub(crate) fn objects(&self) -> impl Iterator<Item = &Handle> {
        let output = self.output.as_ref().map(|output| output.port.event());
        let input = self.input.as_ref().map(Receiver::event);
        [&self.card.channel().0, &self.wake.0]
            .into_iter()
            .chain(output)
            .chain(input)
            .chain(self.streams.iter().map(|stream| &stream.channel.0))
    }

    pub(crate) fn next_work(&self) -> Option<Duration> {
        let idle_since = self.output.as_ref()?.idle_since?;
        Some((idle_since + IDLE).saturating_sub(nova_rt::now()))
    }

    /// Trasferisce ciò che è pronto tra i programmi e la scheda.
    pub(crate) fn work(&mut self) -> Result<(), Problem> {
        // Il driver non invia messaggi di sua iniziativa: quando si ferma il canale si chiude.
        let driver = self.card.channel();
        if driver.receive(&mut [], NOW).err() != Some(CallError::TimedOut) {
            return Err(Problem::Card);
        }
        self.forget_closed();
        self.play()?;
        self.record()
    }

    /// Toglie le porte che i programmi hanno lasciato.
    fn forget_closed(&mut self) {
        self.streams.retain(|stream| {
            stream.channel.receive(&mut [], NOW).err() == Some(CallError::TimedOut)
        });
    }

    fn play(&mut self) -> Result<(), Problem> {
        if self.output.is_none() {
            let has_sound = self.streams.iter().any(|stream| match &stream.port {
                Port::Playback(port, _) => port.waiting() != Ok(0),
                Port::Recording(_) => false,
            });
            if !has_sound {
                return Ok(());
            }
            self.output = Some(Output {
                port: retry(|| self.card.play())?,
                gain: self.volume.into(),
                idle_since: None,
            });
        }
        let Some(output) = &mut self.output else {
            return Ok(());
        };
        for _ in output.port.waiting()?..AHEAD {
            let mut mix = Mix::default();
            let mut is_silent = true;
            let programs = &self.programs;
            self.streams.retain_mut(|stream| {
                let Port::Playback(port, last) = &mut stream.port else {
                    return true;
                };
                let gain = programs.gain(stream.program);
                match port.receive() {
                    Ok(Some(period)) => {
                        mix.add(&period, Fade::new(*last, gain));
                        is_silent = false;
                    }
                    Ok(None) => {}
                    // Chi non rispetta il protocollo perde la porta.
                    Err(Broken) => return false,
                }
                *last = gain;
                // Se il programma non c'è più, il suo canale è chiuso.
                let _ = port.notify();
                true
            });
            let gain = self.volume.into();
            let fade = Fade::new(output.gain, gain);
            output.gain = gain;
            if is_silent {
                break;
            }
            output.port.send(&mix.finish(fade))?;
            output.idle_since = None;
        }
        output.port.notify()?;
        if output.port.waiting()? == 0 {
            let now = nova_rt::now();
            if now - *output.idle_since.get_or_insert(now) >= IDLE {
                self.output = None;
                self.card.close(Direction::Playback)?;
            }
        }
        Ok(())
    }

    fn record(&mut self) -> Result<(), Problem> {
        let mut streams = self.streams.iter();
        let is_wanted = streams.any(|stream| stream.direction() == Direction::Capture);
        if !is_wanted {
            // Il microfono non resta acceso senza un programma che lo usa.
            if self.input.take().is_some() {
                self.card.close(Direction::Capture)?;
            }
            return Ok(());
        }
        let input = match &mut self.input {
            Some(input) => input,
            None => self.input.insert(retry(|| self.card.record())?),
        };
        // Solo quelli già pronti: con una scheda molto veloce ne arriverebbero sempre altri, e i programmi
        // non verrebbero mai avvisati. Chi li aggiunge dopo questo punto segnala di nuovo l'evento.
        for _ in 0..input.waiting()? {
            let Some(period) = input.receive()? else {
                break;
            };
            self.streams.retain_mut(|stream| match &mut stream.port {
                // Senza posto il periodo va perso.
                Port::Recording(port) => port.send(&period).is_ok(),
                Port::Playback(..) => true,
            });
        }
        input.notify()?;
        for stream in &mut self.streams {
            if let Port::Recording(port) = &mut stream.port {
                let _ = port.notify();
            }
        }
        Ok(())
    }

    pub(crate) fn remove(&mut self, program: u32) {
        self.streams.retain(|stream| stream.program != program);
        self.programs.remove(program);
        self.wake_up();
    }

    /// Chiede un nuovo giro di lavoro: le attese del ciclo principale non segnalano le modifiche fatte da
    /// una richiesta.
    fn wake_up(&self) {
        let _ = self.wake.signal();
    }

    pub(crate) fn answer(
        &mut self,
        client: u32,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<u32>, Problem> {
        let data = &buffer[..request.length.min(MAX_LENGTH + 1)];
        let question = Question::decode(request.kind, data);
        let outcome = match question {
            Some(Question::Play) => self.open_stream(client, Direction::Playback),
            Some(Question::Record) => self.open_stream(client, Direction::Capture),
            Some(Question::Share(access)) => {
                let number = self.programs.add(Some(client), access);
                buffer[..4].copy_from_slice(&number.to_le_bytes());
                Ok(Reply {
                    length: 4,
                    share: Some(number),
                    ..Reply::new(reply::SHARED)
                })
            }
            Some(Question::SetVolume(target, volume)) => self.set_volume(client, target, volume),
            Some(Question::SetAccess(target, access)) => self.set_access(client, target, access),
            Some(Question::Status(target)) => self.status(client, target).map(|status| {
                buffer[..Status::LENGTH].copy_from_slice(&status.encode());
                Reply {
                    length: Status::LENGTH,
                    ..Reply::new(reply::STATUS)
                }
            }),
            None => Err(Refusal::Request),
        };
        Ok(outcome.unwrap_or_else(|refusal| {
            buffer[0] = refusal as u8;
            Reply {
                length: 1,
                ..Reply::new(reply::REFUSED)
            }
        }))
    }

    fn open_stream(&mut self, program: u32, direction: Direction) -> Result<Reply<u32>, Refusal> {
        let access = self.programs.access(program);
        let is_allowed = match direction {
            Direction::Playback => access.can_play,
            Direction::Capture => access.can_record,
        };
        if !is_allowed {
            return Err(Refusal::Denied);
        }
        if !self.offers.has(direction) {
            return Err(Refusal::NoDevice);
        }
        self.forget_closed();
        let own = self.streams.iter();
        let own = own.filter(|stream| stream.program == program).count();
        if self.streams.len() >= MAX_STREAMS || own >= MAX_PER_PROGRAM {
            return Err(Refusal::Full);
        }
        let (port, handles, channel) = self
            .create_port(program, direction)
            .map_err(|_| Refusal::Full)?;
        self.streams.push(Stream {
            program,
            port,
            channel,
        });
        self.wake_up();
        Ok(Reply {
            handles,
            ..Reply::new(reply::OPENED)
        })
    }

    fn create_port(
        &self,
        program: u32,
        direction: Direction,
    ) -> Result<(Port, Resources, Channel), CallError> {
        let (port, handles): (_, Handles) = match direction {
            Direction::Playback => {
                let (port, handles) = Receiver::create_with(&self.wake)?;
                (Port::Playback(port, self.programs.gain(program)), handles)
            }
            Direction::Capture => {
                let (port, handles) = Sender::create_with(&self.wake)?;
                (Port::Recording(port), handles)
            }
        };
        let [channel, far] = Channel::pair()?;
        let [memory, wake, event, _] = handles;
        Ok((port, [memory, wake, event, Some(far.0)], channel))
    }

    fn set_volume(
        &mut self,
        client: u32,
        target: u32,
        volume: Volume,
    ) -> Result<Reply<u32>, Refusal> {
        if target == WHOLE {
            if !self.programs.access(client).can_control {
                return Err(Refusal::Denied);
            }
            self.volume = volume;
        } else {
            self.check_control(client, target)?;
            self.programs.set_volume(target, volume);
        }
        Ok(Reply::new(reply::DONE))
    }

    fn set_access(
        &mut self,
        client: u32,
        target: u32,
        access: Access,
    ) -> Result<Reply<u32>, Refusal> {
        self.check_control(client, target)?;
        self.programs.set_access(target, access);
        // Vale anche per i programmi creati da quello indicato.
        let programs = &self.programs;
        self.streams
            .retain(|stream| stream.is_allowed(programs.access(stream.program)));
        self.wake_up();
        Ok(Reply::new(reply::DONE))
    }

    fn check_control(&self, client: u32, target: u32) -> Result<(), Refusal> {
        if self.programs.controls(client, target) {
            Ok(())
        } else {
            Err(Refusal::NotFound)
        }
    }

    fn status(&mut self, client: u32, target: u32) -> Result<Status, Refusal> {
        let (access, volume) = if target == WHOLE {
            // Che cosa fanno gli altri lo sa solo chi controlla l'audio del computer.
            if !self.programs.access(client).can_control {
                return Err(Refusal::Denied);
            }
            let access = Access {
                can_play: self.offers.playback,
                can_record: self.offers.capture,
                can_control: true,
            };
            (access, self.volume)
        } else {
            self.check_control(client, target)?;
            let volume = self.programs.volume(target).ok_or(Refusal::NotFound)?;
            (self.programs.access(target), volume)
        };
        self.forget_closed();
        let has = |direction| {
            self.streams.iter().any(|stream| {
                stream.direction() == direction
                    && (target == WHOLE || self.programs.belongs_to(stream.program, target))
            })
        };
        Ok(Status {
            access,
            volume,
            is_playing: has(Direction::Playback),
            is_recording: has(Direction::Capture),
        })
    }
}
