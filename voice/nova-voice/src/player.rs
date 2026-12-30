//! Frase in corso, inviata al servizio audio.

use std::rc::Rc;
use std::time::Duration;

use nova_audio_client::{Audio, CHANNELS, Error, PERIOD, Playback, Role, SERVICE, SILENCE};
use nova_rt::ipc::Handle;
use nova_service::Manager;

use nova_voice::sound::Converter;

const NOW: Option<Duration> = Some(Duration::ZERO);

struct Phrase {
    converter: Rc<Converter>,
    samples: Vec<i16>,
    /// Falso se arriveranno altri campioni.
    is_complete: bool,
    /// Prossimo campione da inviare, dopo la conversione.
    next: usize,
    playback: Playback,
}

#[derive(Default)]
pub(crate) struct Player {
    audio: Option<Audio>,
    phrase: Option<Phrase>,
}

impl Player {
    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        self.phrase
            .iter()
            .flat_map(|phrase| phrase.playback.handles())
    }

    /// Prepara una frase i cui campioni arriveranno con [`Self::change`]. Falso se non si può sentire.
    pub(crate) fn start(&mut self, manager: &mut Manager, converter: &Rc<Converter>) -> bool {
        self.stop();
        self.phrase = self.open(manager).map(|playback| Phrase {
            converter: Rc::clone(converter),
            samples: Vec::new(),
            is_complete: false,
            next: 0,
            playback,
        });
        self.phrase.is_some()
    }

    /// Vero se una frase non è ancora uscita per intero.
    pub(crate) fn is_speaking(&self) -> bool {
        self.phrase.is_some()
    }

    /// `change` aggiunge campioni alla frase in corso e dice se ora è completa.
    pub(crate) fn change(&mut self, change: impl FnOnce(&mut Vec<i16>) -> bool) {
        if let Some(phrase) = &mut self.phrase {
            phrase.is_complete = change(&mut phrase.samples);
        }
        self.advance();
    }

    /// Dice la frase in corso, di cui non è uscito ancora nulla, con un'altra voce.
    pub(crate) fn replace(&mut self, converter: &Rc<Converter>, samples: Vec<i16>) {
        if let Some(phrase) = &mut self.phrase {
            phrase.converter = Rc::clone(converter);
            phrase.samples = samples;
            phrase.is_complete = true;
        }
        self.advance();
    }

    /// Il suono non ancora uscito va perso.
    pub(crate) fn stop(&mut self) {
        self.phrase = None;
    }

    /// Invia ciò per cui c'è posto.
    pub(crate) fn advance(&mut self) {
        self.phrase.take_if(|phrase| phrase.advance() != Ok(false));
    }

    fn open(&mut self, manager: &mut Manager) -> Option<Playback> {
        // Se il servizio audio è ripartito serve un canale nuovo.
        for _ in 0..2 {
            let audio = match self.audio.take() {
                Some(audio) => audio,
                None => {
                    let audio = Audio(manager.connect(SERVICE).ok()??);
                    // Abbassa i suoni di sistema. Se non riesce, la voce parla lo stesso.
                    let _ = audio.set_role(Role::Voice);
                    audio
                }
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
    fn advance(&mut self) -> Result<bool, Error> {
        let length = if self.is_complete {
            self.converter.length(self.samples.len())
        } else {
            // Solo periodi interi: gli altri si completano con i campioni che arriveranno.
            let ready = self.converter.ready(self.samples.len());
            self.next + ready.saturating_sub(self.next) / PERIOD * PERIOD
        };
        while self.next < length {
            let mut period = SILENCE;
            let count = PERIOD.min(length - self.next);
            for (index, frame) in period.iter_mut().take(count).enumerate() {
                let sample = self.converter.sample(&self.samples, self.next + index);
                *frame = [sample; CHANNELS];
            }
            match self.playback.write(&period, NOW) {
                Ok(()) => self.next += count,
                Err(Error::TimedOut) => return Ok(false),
                Err(error) => return Err(error),
            }
        }
        Ok(self.is_complete && self.playback.waiting()? == 0)
    }
}
