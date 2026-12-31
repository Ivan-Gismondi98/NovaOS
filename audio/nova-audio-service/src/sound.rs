use alloc::vec::Vec;
use core::time::Duration;

use nova_audio_core::{Fade, Gain, Lowering, Master, Mix, Placement, Programs};
use nova_audio_protocol::{
    Access, MAX_ANSWER, MAX_LENGTH, Refusal, Request as Question, Role, Status, Tone, Volume,
    WHOLE, reply,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle};
use nova_service::{MAX_MESSAGE, Reply, Request, Resources};
use nova_sound::{Broken, Direction, PERIOD, Period, RATE};
use nova_sound_port::{Handles, Receiver, Sender};

use crate::cards::{self, Cards};

/// Porte aperte, in tutto e per ogni programma. Il servizio attende anche sui loro canali.
const MAX_STREAMS: usize = 12;
const MAX_PER_PROGRAM: usize = 4;
/// Periodi preparati in anticipo per la scheda: 20 millisecondi. Meno riducono il ritardo ma, se il
/// servizio non viene eseguito in tempo, il suono si interrompe.
const AHEAD: u32 = 4;
/// Silenzio dopo il quale la scheda si ferma.
const IDLE: Duration = Duration::from_secs(1);
/// Durata di un periodo.
const DURATION: Duration = Duration::from_micros(PERIOD as u64 * 1_000_000 / RATE as u64);
/// Pausa oltre la quale il silenzio è voluto. Una più breve è un'interruzione del suono.
const PAUSE: Duration = Duration::from_millis(100);
/// Quanto un suono attende la scheda che si è fermata, prima di andare perso.
const RETURN: Duration = Duration::from_secs(1);
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Errori dopo i quali il servizio deve ripartire.
#[derive(Debug)]
pub enum Problem {
    /// Il kernel ha rifiutato una richiesta.
    Call(CallError),
}

impl From<CallError> for Problem {
    fn from(error: CallError) -> Self {
        Self::Call(error)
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
    Playback(Receiver, Gain, Placement),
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

/// Il servizio, con i programmi collegati e le schede.
pub struct Sound {
    pub(crate) cards: Cards,
    output: Option<cards::Port<Sender>>,
    input: Option<cards::Port<Receiver>>,
    /// Volume generale alla fine dell'ultimo periodo.
    gain: Gain,
    master: Master,
    lowering: Lowering,
    /// Da quando l'uscita è aperta senza nulla da suonare.
    idle_since: Option<Duration>,
    /// Vedere [`Status::interruptions`].
    interruptions: u32,
    /// Quando perdere il prossimo periodo, se non c'è una scheda.
    discarded: Option<Duration>,
    pub(crate) programs: Programs,
    streams: Vec<Stream>,
    /// Volume di tutto il computer.
    volume: Volume,
    tone: Tone,
    /// Segnalato da tutti i programmi: sapere quale non serve, perché le porte sono poche.
    wake: Event,
}

impl Sound {
    pub(crate) fn open(resources: Resources) -> Result<Self, Problem> {
        Ok(Self {
            cards: Cards::new(resources),
            output: None,
            input: None,
            gain: Gain::FULL,
            master: Master::default(),
            lowering: Lowering::default(),
            idle_since: None,
            interruptions: 0,
            discarded: None,
            programs: Programs::default(),
            streams: Vec::new(),
            volume: Volume::FULL,
            tone: Tone::FLAT,
            wake: Event::new()?,
        })
    }

    pub(crate) fn objects(&self) -> impl Iterator<Item = &Handle> {
        let output = self.output.as_ref().map(|output| output.port.event());
        let input = self.input.as_ref().map(|input| input.port.event());
        self.cards
            .events()
            .chain([&self.wake.0])
            .chain(self.cards.channels())
            .chain(output)
            .chain(input)
            .chain(self.streams.iter().map(|stream| &stream.channel.0))
    }

    pub(crate) fn next_work(&self) -> Option<Duration> {
        let now = nova_rt::now();
        let idle = self.idle_since.map(|since| since + IDLE);
        let deadlines = [idle, self.discarded].into_iter().flatten();
        deadlines
            .map(|deadline| deadline.saturating_sub(now))
            .chain(self.cards.next_request())
            .min()
    }

    /// Trasferisce ciò che è pronto tra i programmi e la scheda.
    pub(crate) fn work(&mut self) {
        self.cards.check();
        self.cards.keep_best(&mut self.output, Direction::Playback);
        self.cards.keep_best(&mut self.input, Direction::Capture);
        self.forget_closed();
        self.play();
        self.record();
    }

    /// Toglie le porte che i programmi hanno lasciato.
    fn forget_closed(&mut self) {
        self.streams.retain(|stream| {
            stream.channel.receive(&mut [], NOW).err() == Some(CallError::TimedOut)
        });
    }

    /// Prende un periodo da ogni programma che suona e li unisce. `None` se tacciono tutti.
    fn mix(&mut self) -> Option<Period> {
        let mut mix = Mix::default();
        let mut is_silent = true;
        let programs = &self.programs;
        let now = nova_rt::now();
        let lowered = self.lowering.next(now);
        let lowering = &mut self.lowering;
        self.streams.retain_mut(|stream| {
            let Port::Playback(port, last, placement) = &mut stream.port else {
                return true;
            };
            let role = programs.role(stream.program);
            let mut gain = programs.gain(stream.program);
            if role == Role::Yielding {
                gain = gain.and(lowered);
            }
            match port.receive() {
                Ok(Some(period)) => {
                    let period = placement.apply(&period, programs.position(stream.program));
                    mix.add(&period, Fade::new(*last, gain));
                    is_silent = false;
                    if role == Role::Voice {
                        lowering.hear(now);
                    }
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
        let fade = Fade::new(self.gain, gain);
        self.gain = gain;
        (!is_silent).then(|| mix.finish(fade, self.tone, &mut self.master))
    }

    fn play(&mut self) {
        let now = nova_rt::now();
        let mut is_late = self.idle_since.is_none_or(|since| now - since < PAUSE);
        if self.output.is_none() {
            let has_sound = self.streams.iter().any(|stream| match &stream.port {
                Port::Playback(port, ..) => port.waiting() != Ok(0),
                Port::Recording(_) => false,
            });
            self.idle_since = None;
            if has_sound {
                self.output = self.cards.play();
            }
            if !has_sound || self.output.is_none() {
                self.discard(has_sound);
                return;
            }
            self.discarded = None;
            // La prima volta la scheda è vuota senza che nessuno sia in ritardo.
            is_late = false;
        }
        let mut waiting = 0;
        let mut output = self.output.take();
        let mut periods = 0..AHEAD;
        if let Some(output) = &output {
            // Una scheda che non rispetta il protocollo si scopre qui sotto.
            periods.start = output.port.waiting().unwrap_or(0);
        }
        is_late &= periods.start == 0;
        for _ in periods {
            let Some(period) = self.mix() else {
                break;
            };
            if core::mem::take(&mut is_late) {
                self.interruptions = self.interruptions.wrapping_add(1);
            }
            self.cards.with(&mut output, |port| {
                port.send(&period)?;
                Ok(())
            });
        }
        self.cards.with(&mut output, |port| {
            port.notify()?;
            waiting = port.waiting()?;
            Ok(())
        });
        self.output = output;
        if waiting > 0 {
            self.idle_since = None;
            return;
        }
        if now - *self.idle_since.get_or_insert(now) >= IDLE
            && let Some(output) = self.output.take()
        {
            self.idle_since = None;
            self.cards.close(output, Direction::Playback);
        }
    }

    /// Senza una scheda i suoni vanno persi, se non torna subito, ma nel tempo che avrebbero richiesto: i programmi continuano
    /// come se si sentissero.
    fn discard(&mut self, has_sound: bool) {
        if !has_sound {
            self.discarded = None;
            return;
        }
        let now = nova_rt::now();
        let mut next = self.discarded.unwrap_or_else(|| {
            if self.cards.can_return() {
                self.cards.hurry();
                now + RETURN
            } else {
                now
            }
        });
        // Dopo un'attesa lunga non si recupera tutto insieme.
        for _ in 0..AHEAD {
            if next > now {
                break;
            }
            self.mix();
            next += DURATION;
        }
        self.discarded = Some(next.max(now));
    }

    fn record(&mut self) {
        let mut streams = self.streams.iter();
        let is_wanted = streams.any(|stream| stream.direction() == Direction::Capture);
        if !is_wanted {
            // Il microfono non resta acceso senza un programma che lo usa.
            if let Some(input) = self.input.take() {
                self.cards.close(input, Direction::Capture);
            }
            return;
        }
        if self.input.is_none() {
            self.input = self.cards.record();
        }
        let streams = &mut self.streams;
        self.cards.with(&mut self.input, |input| {
            // Solo quelli già pronti: con una scheda molto veloce ne arriverebbero sempre altri, e i
            // programmi non verrebbero mai avvisati. Chi li aggiunge dopo segnala di nuovo l'evento.
            for _ in 0..input.waiting()? {
                let Some(period) = input.receive()? else {
                    break;
                };
                streams.retain_mut(|stream| match &mut stream.port {
                    // Senza posto il periodo va perso.
                    Port::Recording(port) => port.send(&period).is_ok(),
                    Port::Playback(..) => true,
                });
            }
            Ok(input.notify()?)
        });
        for stream in &mut self.streams {
            if let Port::Recording(port) = &mut stream.port {
                let _ = port.notify();
            }
        }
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
            Some(Question::SetTone(tone)) => self.check_whole(client).map(|()| {
                self.tone = tone;
                Reply::new(reply::DONE)
            }),
            Some(Question::SetPosition(target, position)) => {
                self.check_control(client, target).map(|()| {
                    self.programs.set_position(target, position);
                    Reply::new(reply::DONE)
                })
            }
            Some(Question::Status(target)) => self.status(client, target).map(|status| {
                buffer[..Status::LENGTH].copy_from_slice(&status.encode());
                Reply {
                    length: Status::LENGTH,
                    ..Reply::new(reply::STATUS)
                }
            }),
            Some(Question::Device(position)) => self
                .check_whole(client)
                .and_then(|()| {
                    let device = self.cards.describe(position.into());
                    device.ok_or(Refusal::NotFound)
                })
                .map(|device| {
                    let mut data = [0; MAX_ANSWER];
                    let length = device.encode(&mut data);
                    buffer[..length].copy_from_slice(&data[..length]);
                    Reply {
                        length,
                        ..Reply::new(reply::DEVICE)
                    }
                }),
            Some(Question::Choose(direction, device)) => self.check_whole(client).and_then(|()| {
                if !self.cards.choose(direction, device) {
                    return Err(Refusal::NotFound);
                }
                self.wake_up();
                Ok(Reply::new(reply::DONE))
            }),
            Some(Question::SetRole(role)) => self.set_role(client, role),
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
        if !self.cards.can(direction) {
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
                let gain = self.programs.gain(program);
                (Port::Playback(port, gain, Placement::default()), handles)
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
            self.check_whole(client)?;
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

    /// Un'applicazione può abbassarsi, ma non fingersi la voce per abbassare gli altri.
    fn set_role(&mut self, client: u32, role: Role) -> Result<Reply<u32>, Refusal> {
        if role == Role::Voice {
            self.check_whole(client)?;
        }
        self.programs.set_role(client, role);
        Ok(Reply::new(reply::DONE))
    }

    /// Chi chiama deve poter controllare l'audio di tutto il computer.
    fn check_whole(&self, client: u32) -> Result<(), Refusal> {
        let access = self.programs.access(client);
        access.can_control.then_some(()).ok_or(Refusal::Denied)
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
            self.check_whole(client)?;
            let access = Access {
                can_play: self.cards.can(Direction::Playback),
                can_record: self.cards.can(Direction::Capture),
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
            interruptions: if target == WHOLE {
                self.interruptions
            } else {
                0
            },
        })
    }
}
