//! Accesso ai servizi, su NOVA OS.

use std::os::nova::take_service;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use nova_audio_client::{Audio, Error as AudioError, Playback, Refusal as AudioRefusal};
use nova_display_client::{
    Capture, Display, Door, EVENTS_LENGTH, Error as DisplayError, EventKind, Size,
};
use nova_display_protocol::{Denial, Operation, Request as DisplayRequest};
use nova_file_choice::{Pending, Wanted};
use nova_intelligence_protocol::{
    Ending, Failure, MAX_LENGTH, PROTOCOL, Phase, Reply, Request as ModelRequest, State,
};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_secrets_client::{Error as SecretsError, Refusal, Request, Secrets};
use nova_ui::Options;

use crate::intelligence::{Answer, Progress};
use crate::screen::{CHANNELS, Screenshot};
use crate::sound::{Frame, PERIOD};
use crate::{Application, Error, Window};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Per tutti gli schermi insieme.
const SCREEN_TIMEOUT: Duration = Duration::from_secs(5);

// Ogni servizio si consegna una volta sola.
static DOOR: OnceLock<Option<Mutex<Door>>> = OnceLock::new();
static AUDIO: OnceLock<Option<Mutex<Audio>>> = OnceLock::new();
static MODEL: OnceLock<Option<Mutex<Channel>>> = OnceLock::new();
static SECRETS: OnceLock<Option<Mutex<Secrets>>> = OnceLock::new();

/// Usa un servizio. Le richieste di più thread aspettano il proprio turno: ogni risposta va a chi ha chiesto.
fn with<S, T>(
    service: &'static OnceLock<Option<Mutex<S>>>,
    name: &str,
    new: fn(Channel) -> S,
    perform: impl FnOnce(&S) -> Result<T, Error>,
) -> Result<T, Error> {
    let service = service.get_or_init(|| {
        let handle = take_service(name).and_then(Handle::from_raw)?;
        Some(Mutex::new(new(Channel(handle))))
    });
    let service = service.as_ref().ok_or(Error::Unavailable)?;
    perform(&service.lock().unwrap_or_else(PoisonError::into_inner))
}

fn with_door<T>(perform: impl FnOnce(&Door) -> Result<T, DisplayError>) -> Result<T, Error> {
    with(&DOOR, nova_display_client::SERVICE, Door, |door| {
        perform(door).map_err(|error| match error {
            DisplayError::Full => Error::Busy,
            _ => Error::Unavailable,
        })
    })
}

pub(crate) fn run(window: &Window<'_>, application: &mut dyn Application) -> Result<(), Error> {
    let size = |(width, height)| Size::new(width, height).ok_or(Error::Invalid);
    let options = Options {
        title: window.title,
        size: size(window.size)?,
        minimum: size(window.minimum)?,
        portable: false,
    };
    // Prima della finestra, per dire se manca il servizio.
    with_door(|_| Ok(()))?;
    let mut connect = || with_door(Door::open).map_err(|_| DisplayError::Unavailable);
    nova_ui::run(&mut connect, &options, application, &mut |_| {})
        .map_err(|error| Error::Window(error.to_string()))
}

/// Attende l'evento scelto da `choose`, senza superare `end`.
fn wait_display<T>(
    display: &Display,
    end: Instant,
    mut choose: impl FnMut(EventKind) -> Option<T>,
) -> Result<T, Error> {
    let mut buffer = [0; EVENTS_LENGTH];
    loop {
        let rest = end.saturating_duration_since(Instant::now());
        let events = display.receive(&mut buffer, Some(rest));
        for event in events.map_err(|_| Error::Unavailable)? {
            if let Some(found) = choose(event.kind) {
                return Ok(found);
            }
        }
        if rest.is_zero() {
            return Err(Error::Unavailable);
        }
    }
}

pub(crate) fn capture() -> Result<Vec<Screenshot>, Error> {
    // Un canale proprio: gli eventi della finestra restano a lei.
    let display = Display(with_door(Door::open)?);
    let end = Instant::now() + SCREEN_TIMEOUT;
    let send = |request| display.send(request, None).map_err(|_| Error::Unavailable);
    send(&DisplayRequest::DescribeScreens)?;
    let mut screens = Vec::new();
    wait_display(&display, end, |event| match event {
        EventKind::ScreenDescribed(screen) => {
            screens.push(screen);
            None
        }
        // Arriva dopo l'ultimo schermo.
        EventKind::TransparencyMeasured(_) => Some(()),
        _ => None,
    })?;
    let mut pictures = Vec::new();
    for screen in screens {
        let request = Capture::request(&display, screen.index.into(), screen.size);
        let image = request.map_err(|_| Error::Unavailable)?;
        let captured = wait_display(&display, end, |event| match event {
            EventKind::Captured(size) => Some(Ok(size)),
            EventKind::Denied(Operation::Capture, denial) => Some(Err(denial)),
            _ => None,
        })?;
        match captured {
            Ok(size) if size == screen.size => {}
            Err(Denial::Permission) => return Err(Error::Denied),
            // Lo schermo è cambiato proprio adesso, o si è bloccato.
            Ok(_) | Err(_) => return Err(Error::Unavailable),
        }
        let (width, height) = (screen.size.width(), screen.size.height());
        let mut pixels = vec![0; width as usize * height as usize * CHANNELS];
        image.read(0, &mut pixels);
        for pixel in pixels.chunks_exact_mut(CHANNELS) {
            pixel[CHANNELS - 1] = u8::MAX;
        }
        pictures.push(Screenshot {
            width,
            height,
            pixels,
        });
    }
    if pictures.is_empty() {
        return Err(Error::Unavailable);
    }
    Ok(pictures)
}

pub(crate) fn open_file(endings: &[&str], max_length: u32) -> Result<Pending, Error> {
    let wanted = Wanted::new(endings, max_length).ok_or(Error::Invalid)?;
    let channel = with_door(Door::choose_file)?;
    Pending::new(channel, &wanted).map_err(|_| Error::Unavailable)
}

pub(crate) fn save_file(name: &str, content: &[u8]) -> Result<Pending, Error> {
    if content.len() > nova_file_choice::MAX_FILE as usize {
        return Err(Error::Invalid);
    }
    let channel = with_door(Door::save_file)?;
    Pending::save(channel, name, content).map_err(|_| Error::Unavailable)
}

fn with_secrets<T>(perform: impl FnOnce(&Secrets) -> Result<T, SecretsError>) -> Result<T, Error> {
    with(&SECRETS, nova_secrets_client::SERVICE, Secrets, |secrets| {
        perform(secrets).map_err(|error| match error {
            SecretsError::Refused(Refusal::Request | Refusal::Name | Refusal::Limit)
            | SecretsError::Protocol => Error::Invalid,
            _ => Error::Unavailable,
        })
    })
}

pub(crate) fn get_secret(name: &str) -> Result<Option<Vec<u8>>, Error> {
    with_secrets(|secrets| match secrets.get(name, TIMEOUT) {
        Ok(value) => Ok(Some(value.to_vec())),
        Err(SecretsError::Refused(Refusal::NotFound)) => Ok(None),
        Err(error) => Err(error),
    })
}

pub(crate) fn put_secret(name: &str, value: &[u8]) -> Result<(), Error> {
    with_secrets(|secrets| secrets.perform(&Request::Put { name, value }, TIMEOUT))
}

pub(crate) fn remove_secret(name: &str) -> Result<(), Error> {
    with_secrets(
        |secrets| match secrets.perform(&Request::Remove(name), TIMEOUT) {
            Err(SecretsError::Refused(Refusal::NotFound)) => Ok(()),
            result => result,
        },
    )
}

fn with_audio<T>(perform: impl FnOnce(&Audio) -> Result<T, AudioError>) -> Result<T, Error> {
    with(&AUDIO, nova_audio_client::SERVICE, Audio, |audio| {
        perform(audio).map_err(from_audio)
    })
}

fn from_audio(error: AudioError) -> Error {
    match error {
        AudioError::Refused(AudioRefusal::Denied) => Error::Denied,
        AudioError::Refused(AudioRefusal::Full) => Error::Busy,
        _ => Error::Unavailable,
    }
}

pub(crate) struct Speaker(Playback);

impl Speaker {
    pub(crate) fn open() -> Result<Self, Error> {
        with_audio(Audio::play).map(Self)
    }

    pub(crate) fn write(&mut self, period: &[Frame; PERIOD]) -> Result<(), Error> {
        self.0.write(period, TIMEOUT).map_err(from_audio)
    }

    pub(crate) fn drain(&self) -> Result<(), Error> {
        self.0.drain(TIMEOUT).map_err(from_audio)
    }
}

pub(crate) struct Microphone(nova_audio_client::Recording);

impl Microphone {
    pub(crate) fn open() -> Result<Self, Error> {
        with_audio(Audio::record).map(Self)
    }

    pub(crate) fn read(&mut self, timeout: Duration) -> Result<Option<Vec<Frame>>, Error> {
        match self.0.read(Some(timeout)) {
            Ok(period) => Ok(Some(period.to_vec())),
            Err(AudioError::TimedOut) => Ok(None),
            // La porta si chiude anche quando l'utente toglie il permesso.
            Err(error) => Err(from_audio(error)),
        }
    }
}

pub(crate) fn connect_service(package: &str) -> Result<nova_app_service::Service, Error> {
    let name = nova_app_service::service_name(package);
    let handle = take_service(&name).and_then(Handle::from_raw);
    let handle = handle.ok_or(Error::Denied)?;
    Ok(nova_app_service::Service::new(Channel(handle)))
}

pub(crate) fn serve(answer: impl FnMut(&str, &[u8]) -> Vec<u8>) -> Result<(), Error> {
    let door = take_service(nova_app_service::SERVICE).and_then(Handle::from_raw);
    let door = Channel(door.ok_or(Error::Unavailable)?);
    nova_app_service::serve(door, answer).map_err(|_| Error::Unavailable)
}

fn with_model(request: &ModelRequest) -> Result<Reply, Error> {
    let ask = |channel: &Channel| {
        let (kind, data) = request.encode();
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data,
            ..Message::default()
        };
        channel.send(&mut message, TIMEOUT).ok()?;
        let mut answer = [0; MAX_LENGTH];
        let received = channel.receive(&mut answer, TIMEOUT).ok()?;
        let is_known = received.protocol == PROTOCOL;
        let reply = Reply::decode(received.kind, &answer[..received.length]);
        reply.filter(|_| is_known)
    };
    let name = nova_intelligence_protocol::SERVICE;
    // Il gestore delle applicazioni consegna questo servizio solo con il permesso.
    let perform = |channel: &Channel| Ok(ask(channel));
    let reply = with(&MODEL, name, |channel| channel, perform).map_err(|_| Error::Denied)?;
    match reply.ok_or(Error::Unavailable)? {
        Reply::Failed(failure) => Err(match failure {
            Failure::Request | Failure::Forbidden => Error::Invalid,
            Failure::Disabled | Failure::Missing => Error::Disabled,
            Failure::Busy => Error::Busy,
            _ => Error::Unavailable,
        }),
        reply => Ok(reply),
    }
}

pub(crate) fn ask_model(question: &str) -> Result<(), Error> {
    with_model(&ModelRequest::Ask(question.into())).map(drop)
}

pub(crate) fn stop_model() -> Result<(), Error> {
    with_model(&ModelRequest::Stop).map(drop)
}

pub(crate) fn model_answer() -> Result<Answer, Error> {
    let Reply::State(state) = with_model(&ModelRequest::State)? else {
        return Err(Error::Unavailable);
    };
    let mut text = String::new();
    while text.len() < state.length as usize {
        match with_model(&ModelRequest::Answer(text.len() as u32))? {
            Reply::Text(more) if !more.is_empty() => text += &more,
            _ => break,
        }
    }
    Ok(Answer {
        text,
        progress: progress(state),
    })
}

fn progress(state: State) -> Progress {
    match (state.phase, state.ending) {
        (Phase::Loading, _) => Progress::Loading,
        (Phase::Answering, _) => Progress::Answering,
        (Phase::Idle, None) => Progress::Idle,
        (Phase::Idle, Some(Ending::Complete)) => Progress::Complete,
        (Phase::Idle, Some(Ending::Cut | Ending::Stopped)) => Progress::Cut,
        (Phase::Idle, Some(Ending::Failed(_))) => Progress::Failed,
    }
}
