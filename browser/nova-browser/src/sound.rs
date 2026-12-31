//! I suoni delle pagine: arrivano dal motore, ed escono dal servizio audio.
//!
//! Il motore non può raggiungere il servizio audio. Manda solo campioni, che al peggio sono un rumore: volume e silenzio
//! dell'applicazione restano dell'utente.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::thread;
use std::time::Duration;

use nova_engine_client::{Replies, SOUND_FRAME, SOUND_RATE};

/// Istanti che si riproducono insieme.
pub const SOUND_PERIOD: usize = SOUND_RATE as usize / 200;
/// Istanti di un periodo, sinistra e destra.
pub type Period = [[i16; 2]; SOUND_PERIOD];

/// Suoni insieme. Gli altri non si sentono.
const MAX_SOUNDS: usize = 16;
/// Byte di un suono in attesa, 4 secondi. Il motore ne manda molti meno: chi esagera non si sente più.
const MAX_WAITING: usize = SOUND_RATE as usize * SOUND_FRAME * 4;
/// Periodi consegnati in anticipo al servizio. Di più, e una pausa si sentirebbe in ritardo.
const AHEAD: u32 = 8;
/// Quanto dura un periodo.
const TICK: Duration = Duration::from_millis(5);
/// Senza altro suono per tanto tempo, l'ultimo periodo incompleto esce comunque.
const LAST: u32 = 8;

/// Da dove esce un suono. Lasciandola, ciò che non è uscito va perso.
pub trait Horn {
    /// Aggiunge un periodo. C'è sempre posto per 8. Falso se non si può più.
    fn play(&mut self, period: &Period) -> bool;
    /// Periodi non ancora usciti.
    fn waiting(&mut self) -> Option<u32>;
}

/// Apre un'uscita. `None` se manca.
pub type Open = Arc<dyn Fn() -> Option<Box<dyn Horn>> + Send + Sync>;

struct Sound {
    parts: Sender<Vec<u8>>,
    /// Byte non ancora letti dal thread del suono.
    waiting: Arc<AtomicUsize>,
}

pub(crate) struct Sounds {
    replies: Replies,
    open: Open,
    sounds: HashMap<u32, Sound>,
    /// L'utente non vuole sentirli. Escono come silenzio, così i film proseguono.
    is_silent: Arc<AtomicBool>,
}

impl Sounds {
    pub(crate) fn new(replies: Replies, open: Open, is_silent: Arc<AtomicBool>) -> Self {
        Self {
            replies,
            open,
            sounds: HashMap::new(),
            is_silent,
        }
    }

    pub(crate) fn add(&mut self, number: u32, part: Vec<u8>) {
        if !self.sounds.contains_key(&number) {
            // Se tutti i posti sono occupati, il motore non riceve risposta e prosegue in silenzio.
            if self.sounds.len() >= MAX_SOUNDS || !self.begin(number) {
                return;
            }
        }
        let Some(sound) = self.sounds.get(&number) else {
            return;
        };
        let length = part.len();
        if sound.waiting.fetch_add(length, Ordering::Relaxed) + length > MAX_WAITING
            || sound.parts.send(part).is_err()
        {
            // Resta nell'elenco finché il motore non lo toglie: non deve ricominciare a ogni parte.
            sound.waiting.fetch_sub(length, Ordering::Relaxed);
        }
    }

    pub(crate) fn remove(&mut self, number: u32) {
        // Il suo thread se ne accorge, e lascia l'uscita.
        self.sounds.remove(&number);
    }

    fn begin(&mut self, number: u32) -> bool {
        let (parts, received) = channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let mut playing = Playing {
            number,
            replies: self.replies.clone(),
            received,
            waiting: Arc::clone(&waiting),
            data: Vec::new(),
            given: 0,
            silent: 0,
            told: 0,
            is_silent: Arc::clone(&self.is_silent),
        };
        let open = Arc::clone(&self.open);
        let result = thread::Builder::new().spawn(move || {
            if let Some(mut horn) = open() {
                playing.run(&mut *horn);
            }
        });
        self.sounds.insert(number, Sound { parts, waiting });
        result.is_ok()
    }
}

/// Un suono che esce.
struct Playing {
    number: u32,
    replies: Replies,
    received: Receiver<Vec<u8>>,
    waiting: Arc<AtomicUsize>,
    /// Arrivato e non ancora consegnato.
    data: Vec<u8>,
    /// Istanti consegnati, compreso il silenzio aggiunto da qui.
    given: u64,
    silent: u64,
    told: u64,
    is_silent: Arc<AtomicBool>,
}

impl Playing {
    fn run(&mut self, horn: &mut dyn Horn) {
        const LENGTH: usize = SOUND_PERIOD * SOUND_FRAME;
        // Giri senza niente di nuovo.
        let mut quiet = 0;
        loop {
            let part = match self.received.recv_timeout(TICK) {
                Ok(part) => Some(part),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            quiet = if part.is_some() { 0 } else { quiet + 1 };
            let mut parts = part.into_iter().collect::<Vec<_>>();
            parts.extend(self.received.try_iter());
            for part in parts {
                self.waiting.fetch_sub(part.len(), Ordering::Relaxed);
                self.data.extend(part);
            }
            let Some(mut inside) = horn.waiting() else {
                return;
            };
            if quiet >= LAST && !self.data.is_empty() && self.data.len() < LENGTH {
                self.silent += ((LENGTH - self.data.len()) / SOUND_FRAME) as u64;
                self.data.resize(LENGTH, 0);
            }
            let mut used = 0;
            while inside < AHEAD && self.data.len() - used >= LENGTH {
                let period = if self.is_silent.load(Ordering::Relaxed) {
                    [[0; 2]; SOUND_PERIOD]
                } else {
                    period(&self.data[used..used + LENGTH])
                };
                if !horn.play(&period) {
                    return;
                }
                used += LENGTH;
                self.given += SOUND_PERIOD as u64;
                inside += 1;
            }
            self.data.drain(..used);
            // Il silenzio aggiunto sta alla fine: finché non esce non conta.
            let out = self.given - u64::from(inside) * SOUND_PERIOD as u64;
            let heard = out.min(self.given - self.silent);
            if heard > self.told {
                self.told = heard;
                if !self.replies.heard(self.number, heard) {
                    return;
                }
            }
        }
    }
}

fn period(data: &[u8]) -> Period {
    let mut period = [[0; 2]; SOUND_PERIOD];
    for (frame, bytes) in period.iter_mut().zip(data.as_chunks::<SOUND_FRAME>().0) {
        let [a, b, c, d] = *bytes;
        *frame = [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])];
    }
    period
}

/// Le uscite del servizio audio. Ogni applicazione può riprodurre: l'utente ne regola il volume.
#[cfg(target_os = "nova")]
#[must_use]
pub fn speakers(audio: Option<nova_audio_client::Audio>) -> Open {
    use nova_audio_client::{Audio, PERIOD as OWN, Playback};

    const { assert!(SOUND_PERIOD == OWN) };

    struct Port(Playback);

    impl Horn for Port {
        fn play(&mut self, period: &Period) -> bool {
            self.0.write(period, Some(Duration::from_secs(1))).is_ok()
        }

        fn waiting(&mut self) -> Option<u32> {
            self.0.waiting().ok()
        }
    }

    // Le richieste al servizio passano da un solo canale, una alla volta.
    let audio = std::sync::Mutex::new(audio);
    Arc::new(move || {
        let audio = audio
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let port = audio.as_ref().map(Audio::play)?.ok()?;
        Some(Box::new(Port(port)))
    })
}

/// Nessuna uscita: per le prove, e per chi non ha l'audio.
#[must_use]
pub fn no_speakers() -> Open {
    Arc::new(|| None)
}

#[cfg(test)]
mod tests {
    use std::io::pipe;
    use std::sync::Mutex;
    use std::time::Instant;

    use nova_engine_client::{Command, Event, Link, Outside, Request};

    use super::*;

    /// Ciò che è uscito, e quanto ne esce ancora.
    #[derive(Default)]
    struct Tape {
        periods: Vec<Period>,
        out: usize,
        is_left: bool,
    }

    struct Fake(Arc<Mutex<Tape>>);

    impl Horn for Fake {
        fn play(&mut self, period: &Period) -> bool {
            self.0.lock().unwrap().periods.push(*period);
            true
        }

        fn waiting(&mut self) -> Option<u32> {
            let mut tape = self.0.lock().unwrap();
            tape.out = (tape.out + 1).min(tape.periods.len());
            Some((tape.periods.len() - tape.out) as u32)
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.0.lock().unwrap().is_left = true;
        }
    }

    struct Only(Sounds);

    impl Outside for Only {
        fn link(&mut self, _: u32, _: Request) {}

        fn sound(&mut self, sound: u32, part: Vec<u8>) {
            self.0.add(sound, part);
        }

        fn hush(&mut self, sound: u32) {
            self.0.remove(sound);
        }
    }

    #[test]
    fn a_sound_comes_out_whole_and_the_engine_knows() {
        let tape = Arc::new(Mutex::new(Tape::default()));
        let own = Arc::clone(&tape);
        let open: Open = Arc::new(move || Some(Box::new(Fake(Arc::clone(&own)))));
        let (source, mut output) = pipe().unwrap();
        let (mut input, target) = pipe().unwrap();
        let limit = Duration::from_secs(10);
        let connect = |replies| Ok(Only(Sounds::new(replies, open, Arc::default())));
        let _link = Link::new(source, target, limit, || {}, connect).unwrap();
        // 1000 istanti, a pezzi che non sono periodi.
        let data: Vec<u8> = (0..1000_i16)
            .flat_map(|value| [value, -value])
            .flat_map(i16::to_le_bytes)
            .collect();
        for part in data.chunks(700) {
            nova_engine_protocol::send(&Event::Sound(4, part.into()), &mut output).unwrap();
        }
        let mut last = 0;
        while last < 1000 {
            let Ok(Command::Heard(4, count)) = nova_engine_protocol::receive(&mut input) else {
                panic!("comando inatteso")
            };
            // Il silenzio che completa l'ultimo periodo non conta.
            assert!((last + 1..=1000).contains(&count), "{count}");
            last = count;
        }
        let frames = tape.lock().unwrap().periods.concat();
        assert_eq!(frames.len(), 1200);
        for (index, frame) in frames.iter().enumerate() {
            let value = if index < 1000 { index as i16 } else { 0 };
            assert_eq!(*frame, [value, -value]);
        }
        nova_engine_protocol::send(&Event::Hush(4), &mut output).unwrap();
        let start = Instant::now();
        while !tape.lock().unwrap().is_left {
            assert!(start.elapsed() < limit);
            thread::sleep(TICK);
        }
    }
}
