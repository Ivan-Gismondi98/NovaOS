//! Frase in corso, inviata al servizio audio.

use std::time::Duration;

use nova_audio_client::{Audio, CHANNELS, Error, PERIOD, Playback, SERVICE, SILENCE};
use nova_rt::ipc::Handle;
use nova_service::Manager;

use nova_voice::sound::Converter;

const NOW: Option<Duration> = Some(Duration::ZERO);

struct Phrase {
    samples: Vec<i16>,
    /// Prossimo campione da inviare, dopo la conversione.
    next: usize,
    playback: Playback,
}

pub(crate) struct Player {
    converter: Converter,
    audio: Option<Audio>,
    phrase: Option<Phrase>,
}

impl Player {
    pub(crate) fn new() -> Self {
        Self {
            converter: Converter::default(),
            audio: None,
            phrase: None,
        }
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        self.phrase
            .iter()
            .flat_map(|phrase| phrase.playback.handles())
    }

    /// Falso se non si può sentire.
    pub(crate) fn start(&mut self, manager: &mut Manager, samples: Vec<i16>) -> bool {
        self.stop();
        let Some(playback) = self.open(manager) else {
            return false;
        };
        self.phrase = Some(Phrase {
            samples,
            next: 0,
            playback,
        });
        self.advance();
        self.phrase.is_some()
    }

    /// Il suono non ancora uscito va perso.
    pub(crate) fn stop(&mut self) {
        self.phrase = None;
    }

    /// Invia ciò per cui c'è posto.
    pub(crate) fn advance(&mut self) {
        let converter = &self.converter;
        self.phrase
            .take_if(|phrase| phrase.advance(converter) != Ok(false));
    }

    fn open(&mut self, manager: &mut Manager) -> Option<Playback> {
        // Se il servizio audio è ripartito serve un canale nuovo.
        for _ in 0..2 {
            let audio = match self.audio.take() {
                Some(audio) => audio,
                None => Audio(manager.connect(SERVICE).ok()??),
            };
            match audio.play() {
                Ok(playback) => {
                    self.audio = Some(audio);
                    return Some(playback);
                }
                Err(Error::Refused(_)) => {
                    self.audio = Some(audio);
                    return None;
                }
                Err(_) => {}
            }
        }
        None
    }
}

impl Phrase {
    /// Vero se la frase è uscita per intero.
    fn advance(&mut self, converter: &Converter) -> Result<bool, Error> {
        let length = Converter::length(self.samples.len());
        while self.next < length {
            let mut period = SILENCE;
            let count = PERIOD.min(length - self.next);
            for (index, frame) in period.iter_mut().take(count).enumerate() {
                *frame = [converter.sample(&self.samples, self.next + index); CHANNELS];
            }
            match self.playback.write(&period, NOW) {
                Ok(()) => self.next += count,
                Err(Error::TimedOut) => return Ok(false),
                Err(error) => return Err(error),
            }
        }
        Ok(self.playback.waiting()? == 0)
    }
}
