//! La voce come servizio.

use std::marker::PhantomData;
use std::os::nova::{attach_folder, take_service};
use std::path::Path;

use nova_rt::ipc::Handle;
use nova_screen_reader::{ScreenReader, Voice};
use nova_service::{Manager, Resources};

use nova_voice::speech::Speech;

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
    player: Player,
    source: PhantomData<S>,
}

impl<S: Source> Voice for Italian<S> {
    const HAS_RESOURCES: bool = S::HAS_RESOURCES;
    type Error = Problem;

    fn new(resources: Resources) -> Result<Self, Problem> {
        let folder = std::mem::ManuallyDrop::new(S::open(resources)?);
        attach_folder(DATA, folder.raw()).map_err(Problem::Folder)?;
        Ok(Self {
            speech: Speech::open(Path::new(DATA)).map_err(Problem::Data)?,
            player: Player::new(),
            source: PhantomData,
        })
    }

    fn say(&mut self, manager: &mut Manager, text: &str) -> bool {
        self.player.stop();
        match self.speech.say(text) {
            Ok(samples) => self.player.start(manager, samples),
            Err(error) => {
                // Il testo non si scrive: può essere riservato.
                let _ = nova_rt::log_format(format_args!("Frase non detta: {error}"));
                false
            }
        }
    }

    fn stop(&mut self) {
        self.player.stop();
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        self.player.handles()
    }

    fn advance(&mut self) {
        self.player.advance();
    }
}
