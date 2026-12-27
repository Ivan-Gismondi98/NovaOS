//! La voce come servizio.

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

pub(crate) fn run() -> ! {
    nova_service::run::<ScreenReader<Italian>>(take_service(MANAGER).unwrap_or_default())
}

#[derive(Debug)]
#[expect(dead_code, reason = "compare nel registro")]
pub(crate) enum Problem {
    /// La cartella non è arrivata.
    NoFolder,
    Folder(std::io::Error),
    Data(espeak_ng::Error),
}

struct Italian {
    speech: Speech,
    player: Player,
}

impl Voice for Italian {
    const HAS_RESOURCES: bool = true;
    type Error = Problem;

    fn new([folder, ..]: Resources) -> Result<Self, Problem> {
        let folder = std::mem::ManuallyDrop::new(folder.ok_or(Problem::NoFolder)?);
        attach_folder(DATA, folder.raw()).map_err(Problem::Folder)?;
        Ok(Self {
            speech: Speech::open(Path::new(DATA)).map_err(Problem::Data)?,
            player: Player::new(),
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
