//! NOVA Sound Manager: riproduce i suoni degli eventi di sistema, secondo le regole di
//! `nova_system_sounds`.
//!
//! Legge i file dalla propria cartella solo quando servono e li invia al servizio audio. Senza audio, o
//! con un file danneggiato, l'evento non si sente e il servizio continua.

#![no_std]
#![no_main]

extern crate alloc;

mod player;

use alloc::string::String;
use alloc::vec;
use core::arch::naked_asm;

use nova_program::files::{Error, Folder};
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle};
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use nova_system_sounds::protocol::{Outcome, PROTOCOL, Refusal, Reply as Answer, Request as Event};
use nova_system_sounds::{Catalog, Decision, Preferences, Voices, error};
use player::Player;

macro_rules! log {
    ($($argument:tt)*) => {
        // Il registro serve a capire che cosa è successo: un errore non deve fermare il servizio.
        let _ = nova_rt::log_format(format_args!($($argument)*));
    };
}

#[global_allocator]
static HEAP: Heap = Heap::new();

const CATALOG: &[u8] = b"catalogo.txt";
/// Byte del catalogo.
const MAX_CATALOG: usize = 64 << 10;
const TRANSFER: usize = 1 << 18;

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<SoundManager>(manager)
}

/// Errore dopo il quale il servizio deve ripartire.
#[derive(Debug)]
enum Problem {
    /// La cartella non è arrivata.
    Folder,
    File(#[expect(dead_code, reason = "compare nel registro")] Error),
    /// Il catalogo manca o non è un testo.
    NoCatalog,
    Catalog(#[expect(dead_code, reason = "compare nel registro")] error::Catalog),
}

impl From<Error> for Problem {
    fn from(error: Error) -> Self {
        Self::File(error)
    }
}

struct SoundManager {
    folder: Folder,
    catalog: Catalog<'static>,
    preferences: Preferences,
    voices: Voices,
    player: Player,
}

impl Service for SoundManager {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    type Client = ();
    type Error = Problem;

    fn start(_: &mut Manager, [folder, ..]: Resources) -> Result<Self, Problem> {
        let folder = folder.ok_or(Problem::Folder)?;
        let mut folder = Folder::new(Channel(folder), TRANSFER)?;
        let mut text = vec![0; MAX_CATALOG];
        let length = folder.read_whole(CATALOG, &mut text)?;
        text.truncate(length.ok_or(Problem::NoCatalog)?);
        let text = String::from_utf8(text).map_err(|_| Problem::NoCatalog)?;
        // Serve fino alla fine del programma.
        let catalog = Catalog::parse(text.leak()).map_err(Problem::Catalog)?;
        Ok(Self {
            folder,
            catalog,
            preferences: Preferences::default(),
            voices: Voices::default(),
            player: Player::default(),
        })
    }

    /// Le applicazioni non ricevono un canale: non possono imitare gli avvisi del sistema.
    fn connect(&mut self, _: &str) -> Option<()> {
        Some(())
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        (): &mut (),
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<()>, Problem> {
        let answer = match Event::decode(request.kind, &buffer[..request.length]) {
            None => Answer::Refused(Refusal::Request),
            Some(Event::Share) => Answer::Shared,
            Some(Event::Play(id)) => match self.play(manager, id) {
                Some(outcome) => Answer::Outcome(outcome),
                None => Answer::Refused(Refusal::NotFound),
            },
        };
        let (kind, data) = answer.encode();
        let data = data.as_slice();
        buffer[..data.len()].copy_from_slice(data);
        Ok(Reply {
            length: data.len(),
            share: (answer == Answer::Shared).then_some(()),
            ..Reply::new(kind)
        })
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        self.player.handles()
    }

    fn update(&mut self) -> Result<(), Problem> {
        self.player.advance(&mut self.voices);
        Ok(())
    }
}

impl SoundManager {
    /// `None` se l'evento non esiste.
    fn play(&mut self, manager: &mut Manager, id: &str) -> Option<Outcome> {
        let sounds = self.catalog.sounds();
        let index = sounds.iter().position(|sound| sound.id == id)?;
        let sound = &sounds[index];
        if !self.preferences.is_audible(sound) {
            return Some(Outcome::Disabled);
        }
        // I suoni già finiti lasciano il posto.
        self.player.advance(&mut self.voices);
        let Decision::Play(slot) = self.voices.request(nova_rt::now(), index, sound.tier) else {
            return Some(Outcome::Limited);
        };
        Some(
            match self.player.start(manager, &mut self.folder, slot, sound) {
                Ok(()) => Outcome::Played,
                Err(problem) => {
                    // Un computer senza audio non è un guasto da segnalare a ogni evento.
                    if !matches!(problem, player::Problem::NoAudio) {
                        log!("Suono {id} non riprodotto: {problem:?}");
                    }
                    self.voices.finish(slot);
                    Outcome::Unavailable
                }
            },
        )
    }
}
