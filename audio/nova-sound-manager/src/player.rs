//! Suoni in corso.

use alloc::vec::Vec;
use core::time::Duration;

use nova_audio_client::{Access, Audio, Error as AudioError, Playback, Refusal, Role, WHOLE};
use nova_program::files;
use nova_rt::ipc::Handle;
use nova_service::Manager;
use nova_system_sounds::{Attenuation, VOICES, Voices, Volume, Wave, error};

const NOW: Option<Duration> = Some(Duration::ZERO);

/// Motivo per cui un suono non si sente.
#[derive(Debug)]
#[expect(dead_code, reason = "compare nel registro")]
pub(crate) enum Problem {
    NoFile,
    File(files::Error),
    Wave(error::Wave),
    NoAudio,
    Audio(AudioError),
}

impl Problem {
    /// Manca il servizio audio, oppure la scheda.
    pub(crate) fn is_expected(&self) -> bool {
        let no_device = AudioError::Refused(Refusal::NoDevice);
        matches!(self, Self::NoAudio) || matches!(self, Self::Audio(error) if *error == no_device)
    }
}

struct Voice {
    file: Vec<u8>,
    attenuation: Attenuation,
    /// Prossimo periodo da inviare.
    next: usize,
    playback: Playback,
}

impl Voice {
    /// Invia ciò per cui c'è posto. Vero se il suono è uscito per intero.
    fn advance(&mut self) -> Result<bool, AudioError> {
        // Controllato all'inizio, e da allora non è cambiato.
        let wave = Wave::parse(&self.file).map_err(|_| AudioError::Closed)?;
        while let Some(mut period) = wave.period(self.next) {
            self.attenuation.apply(&mut period);
            match self.playback.write(&period, NOW) {
                Ok(()) => self.next += 1,
                Err(AudioError::TimedOut) => return Ok(false),
                Err(error) => return Err(error),
            }
        }
        Ok(self.playback.waiting()? == 0)
    }
}

/// Collegamento al servizio audio. I suoni usano un programma a parte, per poterne regolare il volume.
struct Output {
    control: Audio,
    audio: Audio,
    number: u32,
}

impl Output {
    fn open(control: Audio, volume: Volume) -> Result<Self, AudioError> {
        let access = Access {
            can_play: true,
            ..Access::default()
        };
        let (audio, number) = control.share(access)?;
        control.set_volume(number, volume)?;
        // Mentre parla il lettore dello schermo questi suoni si abbassano.
        control.set_role(Role::Yielding)?;
        Ok(Self {
            control,
            audio,
            number,
        })
    }
}

pub(crate) struct Player {
    output: Option<Output>,
    volume: Volume,
    voices: [Option<Voice>; VOICES],
}

impl Default for Player {
    fn default() -> Self {
        Self {
            output: None,
            volume: Volume::FULL,
            voices: Default::default(),
        }
    }
}

impl Player {
    /// Vale anche per i suoni in corso.
    pub(crate) fn set_volume(&mut self, volume: Volume) {
        if volume == self.volume {
            return;
        }
        self.volume = volume;
        // Se il servizio audio è ripartito il volume si imposta con il nuovo collegamento.
        self.output
            .take_if(|output| output.control.set_volume(output.number, volume).is_err());
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        let voices = self.voices.iter().flatten();
        voices.flat_map(|voice| voice.playback.handles())
    }

    /// Fa partire il suono di un file, al posto di quello che occupava lo stesso posto.
    pub(crate) fn start(
        &mut self,
        manager: &mut Manager,
        slot: usize,
        (file, attenuation): (Vec<u8>, Attenuation),
    ) -> Result<(), Problem> {
        self.voices[slot] = None;
        Wave::parse(&file).map_err(Problem::Wave)?;
        let mut voice = Voice {
            file,
            attenuation,
            next: 0,
            playback: self.open(manager)?,
        };
        voice.advance().map_err(Problem::Audio)?;
        self.voices[slot] = Some(voice);
        Ok(())
    }

    fn open(&mut self, manager: &mut Manager) -> Result<Playback, Problem> {
        // Se il servizio audio è ripartito serve un canale nuovo.
        let mut problem = Problem::NoAudio;
        for _ in 0..2 {
            let output = match self.connect(manager) {
                Ok(output) => output,
                Err(Problem::NoAudio) => return Err(Problem::NoAudio),
                Err(error) => {
                    problem = error;
                    continue;
                }
            };
            match output.audio.play() {
                Ok(playback) => return Ok(playback),
                Err(error @ AudioError::Refused(_)) => return Err(Problem::Audio(error)),
                Err(error) => {
                    self.output = None;
                    problem = Problem::Audio(error);
                }
            }
        }
        Err(problem)
    }

    fn connect(&mut self, manager: &mut Manager) -> Result<&Output, Problem> {
        let output = match self.output.take() {
            Some(output) => output,
            None => {
                let channel = manager.connect(nova_audio_client::SERVICE);
                let channel = channel.ok().flatten().ok_or(Problem::NoAudio)?;
                Output::open(Audio(channel), self.volume).map_err(Problem::Audio)?
            }
        };
        Ok(self.output.insert(output))
    }

    /// Vero se il volume di tutto il computer non lascia sentire nulla. Nel dubbio il suono parte.
    pub(crate) fn is_mute(&mut self, manager: &mut Manager) -> bool {
        let Ok(output) = self.connect(manager) else {
            return false;
        };
        match output.control.status(WHOLE) {
            Ok(status) => status.volume.is_muted || status.volume.level() == 0,
            Err(_) => {
                self.output = None;
                false
            }
        }
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.voices.iter().any(Option::is_some)
    }

    pub(crate) fn stop(&mut self, slot: usize) {
        self.voices[slot] = None;
    }

    /// Prosegue i suoni in corso e libera i posti di quelli finiti o interrotti.
    pub(crate) fn advance(&mut self, voices: &mut Voices) {
        for (slot, voice) in self.voices.iter_mut().enumerate() {
            if voice
                .take_if(|voice| voice.advance() != Ok(false))
                .is_some()
            {
                voices.finish(slot);
            }
        }
    }
}
