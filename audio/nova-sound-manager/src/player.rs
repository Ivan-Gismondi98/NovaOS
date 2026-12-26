//! Suoni in corso.

use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_audio_client::{Audio, Error as AudioError, Playback};
use nova_program::files::{self, Folder};
use nova_rt::ipc::Handle;
use nova_service::Manager;
use nova_system_sounds::{MAX_FILE, Sound, VOICES, Voices, Wave, error};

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

struct Voice {
    file: Vec<u8>,
    /// Prossimo periodo da inviare.
    next: usize,
    playback: Playback,
}

impl Voice {
    /// Invia ciò per cui c'è posto. Vero se il suono è uscito per intero.
    fn advance(&mut self) -> Result<bool, AudioError> {
        // Controllato all'inizio, e da allora non è cambiato.
        let wave = Wave::parse(&self.file).map_err(|_| AudioError::Closed)?;
        while let Some(period) = wave.period(self.next) {
            match self.playback.write(&period, NOW) {
                Ok(()) => self.next += 1,
                Err(AudioError::TimedOut) => return Ok(false),
                Err(error) => return Err(error),
            }
        }
        Ok(self.playback.waiting()? == 0)
    }
}

#[derive(Default)]
pub(crate) struct Player {
    audio: Option<Audio>,
    voices: [Option<Voice>; VOICES],
}

impl Player {
    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        let voices = self.voices.iter().flatten();
        voices.flat_map(|voice| voice.playback.handles())
    }

    /// Fa partire un suono, al posto di quello che occupava lo stesso posto.
    pub(crate) fn start(
        &mut self,
        manager: &mut Manager,
        folder: &mut Folder,
        slot: usize,
        sound: &Sound<'_>,
    ) -> Result<(), Problem> {
        self.voices[slot] = None;
        let mut file = vec![0; MAX_FILE];
        let length = folder.read_whole(sound.file.as_bytes(), &mut file);
        file.truncate(length.map_err(Problem::File)?.ok_or(Problem::NoFile)?);
        Wave::parse(&file).map_err(Problem::Wave)?;
        let mut voice = Voice {
            file,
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
            if self.audio.is_none() {
                let channel = manager.connect(nova_audio_client::SERVICE);
                self.audio = channel.ok().flatten().map(Audio);
            }
            let Some(audio) = &self.audio else {
                return Err(Problem::NoAudio);
            };
            match audio.play() {
                Ok(playback) => return Ok(playback),
                Err(error @ AudioError::Refused(_)) => return Err(Problem::Audio(error)),
                Err(error) => {
                    self.audio = None;
                    problem = Problem::Audio(error);
                }
            }
        }
        Err(problem)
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
