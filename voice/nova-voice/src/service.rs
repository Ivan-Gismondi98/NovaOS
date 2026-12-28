//! La voce come servizio.

use std::marker::PhantomData;
use std::os::nova::{attach_folder, take_service};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nova_rt::ipc::Handle;
use nova_screen_reader::{ScreenReader, Voice};
use nova_service::{Manager, Resources};

use nova_voice::natural::Progress;
use nova_voice::sound::{Converter, SOURCE_RATE};
use nova_voice::speech::{Speech, is_character};

use crate::launch::{Launched, launch};
use crate::player::Player;

/// Nome con cui la libreria standard consegna il canale del gestore dei servizi, `nova_program::startup::MANAGER`.
const MANAGER: &str = "gestore";
/// Dove il programma vede la propria cartella.
const DATA: &str = "/voce";

pub(crate) fn run<S: Source>() -> ! {
    nova_service::run::<ScreenReader<Italian<S>>>(take_service(MANAGER).unwrap_or_default())
}

/// Da dove arrivano regole e suoni della lingua.
pub(crate) trait Source {
    /// Vero se è una cartella consegnata dal gestore dei servizi.
    const HAS_RESOURCES: bool;

    /// Canale verso la cartella.
    fn open(resources: Resources) -> Result<Handle, Problem>;
}

/// Dal volume del sistema.
#[allow(dead_code, reason = "il programma del supporto non la usa")]
pub(crate) struct Volume;

impl Source for Volume {
    const HAS_RESOURCES: bool = true;

    fn open([folder, ..]: Resources) -> Result<Handle, Problem> {
        folder.ok_or(Problem::NoFolder)
    }
}

#[derive(Debug)]
#[expect(dead_code, reason = "compare nel registro")]
pub(crate) enum Problem {
    /// La cartella non è arrivata.
    NoFolder,
    /// Il canale verso i dati del programma non si può creare.
    Call(nova_rt::CallError),
    Folder(std::io::Error),
    Data(espeak_ng::Error),
}

struct Italian<S> {
    speech: Speech,
    speech_converter: Rc<Converter>,
    natural: Option<Launched>,
    natural_converter: Rc<Converter>,
    player: Player,
    task: Task,
    /// La voce naturale ha già comunicato la propria velocità.
    is_measured: bool,
    /// Ha già detto una frase.
    has_spoken: bool,
    source: PhantomData<S>,
}

/// Che cosa si attende dalla voce naturale.
enum Task {
    Nothing,
    /// L'inizio di una frase, chiesta in quell'istante. Intanto si conservano i primi campioni.
    Beginning {
        text: String,
        start: Instant,
        samples: Vec<i16>,
    },
    /// Il resto della frase che si sente già.
    Rest,
}

impl<S> Italian<S> {
    /// Voce naturale, se è abbastanza veloce e sa dire quel testo.
    fn natural_for(&self, text: &str) -> Option<&Launched> {
        let natural = self.natural.as_ref()?;
        // Un carattere solo è troppo breve: lo pronuncia male.
        let is_fit = !is_character(text) && natural.natural.speed()? >= natural.limits.speed;
        is_fit.then_some(natural)
    }

    /// Campioni di eSpeak NG. `None` se non riesce.
    fn synthetic(&self, text: &str) -> Option<Vec<i16>> {
        let note = |error: &espeak_ng::Error| {
            // Il testo non si scrive: può essere riservato.
            let _ = nova_rt::log_format(format_args!("Frase non detta: {error}"));
        };
        self.speech.say(text).inspect_err(note).ok()
    }

    /// Fa avanzare la frase della voce naturale.
    fn listen(&mut self) {
        let Some(launched) = &self.natural else {
            return;
        };
        if !self.is_measured
            && let Some(speed) = launched.natural.speed()
        {
            self.is_measured = true;
            let _ = nova_rt::log_format(format_args!(
                "Voce naturale pronta: {speed} centesimi di secondo al secondo"
            ));
        }
        match &mut self.task {
            Task::Nothing => {}
            Task::Beginning {
                text,
                start,
                samples,
            } => {
                let elapsed = start.elapsed();
                let progress = launched.natural.take(samples);
                let lead = nova_voice_protocol::RATE as u128 * launched.limits.lead.as_millis();
                let is_ready = samples.len() as u128 * 1000 >= lead;
                let is_finished = progress == Progress::Finished && !samples.is_empty();
                let is_begun = progress == Progress::Speaking && is_ready;
                if (is_finished || is_begun) && !self.has_spoken {
                    // Una volta sola: dice quanto è pronta la voce su questo computer.
                    self.has_spoken = true;
                    let _ = nova_rt::log_format(format_args!(
                        "Voce naturale: prima frase dopo {} ms",
                        elapsed.as_millis()
                    ));
                }
                if is_finished {
                    let samples = std::mem::take(samples);
                    self.player.replace(&self.natural_converter, samples);
                    self.task = Task::Nothing;
                } else if is_begun {
                    let first = std::mem::take(samples);
                    self.player.change(|samples| {
                        *samples = first;
                        false
                    });
                    self.task = Task::Rest;
                } else if progress != Progress::Speaking || elapsed >= launched.limits.patience {
                    launched.natural.stop();
                    let text = std::mem::take(text);
                    self.task = Task::Nothing;
                    let samples = self.synthetic(&text).unwrap_or_default();
                    self.player.replace(&self.speech_converter, samples);
                }
            }
            Task::Rest => {
                let mut progress = Progress::Speaking;
                self.player.change(|samples| {
                    progress = launched.natural.take(samples);
                    progress != Progress::Speaking
                });
                if progress != Progress::Speaking {
                    self.task = Task::Nothing;
                } else if !self.player.is_speaking() {
                    // Il servizio audio si è interrotto.
                    self.stop_natural();
                }
            }
        }
    }

    fn stop_natural(&mut self) {
        if let (Some(launched), Task::Beginning { .. } | Task::Rest) = (&self.natural, &self.task) {
            launched.natural.stop();
        }
        self.task = Task::Nothing;
    }
}

impl<S: Source> Voice for Italian<S> {
    const HAS_RESOURCES: bool = S::HAS_RESOURCES;
    type Error = Problem;

    fn new(resources: Resources) -> Result<Self, Problem> {
        let folder = std::mem::ManuallyDrop::new(S::open(resources)?);
        attach_folder(DATA, folder.raw()).map_err(Problem::Folder)?;
        Ok(Self {
            speech: Speech::open(Path::new(DATA)).map_err(Problem::Data)?,
            speech_converter: Rc::new(Converter::new(SOURCE_RATE)),
            natural: launch(Path::new(DATA)),
            natural_converter: Rc::new(Converter::new(nova_voice_protocol::RATE)),
            player: Player::default(),
            task: Task::Nothing,
            is_measured: false,
            has_spoken: false,
            source: PhantomData,
        })
    }

    fn say(&mut self, manager: &mut Manager, text: &str) -> bool {
        self.stop();
        if let Some(launched) = self.natural_for(text)
            && launched.natural.say(text)
        {
            self.task = Task::Beginning {
                text: text.into(),
                start: Instant::now(),
                samples: Vec::new(),
            };
            let is_heard = self.player.start(manager, &self.natural_converter);
            if !is_heard {
                self.stop_natural();
            }
            return is_heard;
        }
        let Some(samples) = self.synthetic(text) else {
            return false;
        };
        let is_heard = self.player.start(manager, &self.speech_converter);
        self.player.replace(&self.speech_converter, samples);
        is_heard
    }

    fn stop(&mut self) {
        self.stop_natural();
        self.player.stop();
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        let natural = self.natural.iter().map(Launched::handle);
        natural.chain(self.player.handles())
    }

    fn timeout(&self) -> Option<Duration> {
        match (&self.natural, &self.task) {
            (Some(launched), Task::Beginning { start, .. }) => {
                Some(launched.limits.patience.saturating_sub(start.elapsed()))
            }
            _ => None,
        }
    }

    fn advance(&mut self) {
        self.listen();
        self.player.advance();
    }
}
