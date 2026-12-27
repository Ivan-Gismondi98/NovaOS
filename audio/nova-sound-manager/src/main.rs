//! NOVA Sound Manager: riproduce i suoni degli eventi di sistema, secondo le regole di
//! `nova_system_sounds`.
//!
//! Legge i file dalla propria cartella solo quando servono e li invia al servizio audio. Senza audio, o
//! con un file danneggiato, l'evento non si sente e il servizio continua.

#![no_std]
#![no_main]

extern crate alloc;

macro_rules! log {
    ($($argument:tt)*) => {
        // Il registro serve a capire che cosa è successo: un errore non deve fermare il servizio.
        let _ = nova_rt::log_format(format_args!($($argument)*));
    };
}

mod files;
mod player;
mod sessions;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::arch::naked_asm;

use files::Files;
use nova_program::files::{Error, Folder};
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle};
use nova_rt::memory::SharedMemory;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use nova_system_sounds::protocol::{
    MAX_LENGTH, Outcome, PROTOCOL, Refusal, Reply as Answer, Request as Question,
};
use nova_system_sounds::{
    Attenuation, Catalog, Decision, MAX_FILE, Preferences, Sound, Voices, Wave, error,
};
use player::Player;
use sessions::Sessions;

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

/// Eventi che può segnalare il programma che gestisce i file, oltre a quelli generici.
const FILE_EVENTS: [&str; 2] = ["file.nel-cestino", "file.cestino-svuotato"];

/// Che cosa può fare chi possiede un canale.
enum Client {
    /// Avvia il sistema: apre e chiude le sessioni.
    System,
    /// Un altro servizio, che può solo segnalare eventi.
    Service,
    /// Sessione con questo numero.
    Session(u32),
    /// Impostazioni della sessione con questo numero.
    Settings(u32),
    /// Programma che gestisce i file.
    Files,
    Application,
}

struct SoundManager {
    folder: Folder,
    catalog: Catalog<'static>,
    sessions: Sessions,
    voices: Voices,
    player: Player,
}

type Answers = Result<(Answer<'static>, Option<Client>), Refusal>;

impl Service for SoundManager {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    type Client = Client;
    type Error = Problem;

    fn start(_: &mut Manager, [folder, users, ..]: Resources) -> Result<Self, Problem> {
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
            sessions: Sessions::new(Files::open(users.ok_or(Problem::Folder)?)?)?,
            voices: Voices::default(),
            player: Player::default(),
        })
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        Some(if name.is_empty() {
            Client::System
        } else {
            Client::Service
        })
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        client: &mut Client,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Client>, Problem> {
        let question = Question::decode(request.kind, &buffer[..request.length]);
        let [memory, ..] = request.handles;
        let result = match (&*client, question) {
            (_, None) => Err(Refusal::Request),
            (Client::Application, Some(Question::Play(id))) => match self.find(id) {
                Ok((_, sound)) if !sound.is_generic() => Err(Refusal::Denied),
                Ok(found) => Ok(self.play(manager, found, true)),
                Err(refusal) => Err(refusal),
            },
            (
                Client::Settings(_),
                Some(
                    Question::Play(_)
                    | Question::ShareApplication
                    | Question::ShareService
                    | Question::ShareSettings
                    | Question::ShareFiles,
                ),
            ) => Err(Refusal::Denied),
            (Client::Files, Some(Question::Play(id))) => match self.find(id) {
                Ok((_, sound)) if !sound.is_generic() && !FILE_EVENTS.contains(&id) => {
                    Err(Refusal::Denied)
                }
                Ok(found) => Ok(self.play(manager, found, false)),
                Err(refusal) => Err(refusal),
            },
            (_, Some(Question::Play(id))) => match self.find(id) {
                Ok(found) => Ok(self.play(manager, found, false)),
                Err(refusal) => Err(refusal),
            },
            (Client::System, Some(question)) => self.answer_system(question)?,
            (Client::Session(id) | Client::Settings(id), Some(question)) => {
                self.answer_session(manager, *id, question, memory)?
            }
            (Client::Service | Client::Files | Client::Application, Some(_)) => {
                Err(Refusal::Denied)
            }
        };
        self.player.set_volume(self.sessions.current().volume);
        let (answer, share) = result.unwrap_or_else(|refusal| (Answer::Refused(refusal), None));
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = answer.encode(&mut data);
        buffer[..length].copy_from_slice(&data[..length]);
        Ok(Reply {
            length,
            share,
            ..Reply::new(kind)
        })
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        self.player.handles()
    }

    fn update(&mut self, _: &mut Manager) -> Result<(), Problem> {
        self.player.advance(&mut self.voices);
        Ok(())
    }
}

impl SoundManager {
    /// Posizione nel catalogo e suono di un evento.
    fn find(&self, id: &str) -> Result<(usize, Sound<'static>), Refusal> {
        let mut sounds = self.catalog.sounds().iter().copied().enumerate();
        sounds
            .find(|(_, sound)| sound.id == id)
            .ok_or(Refusal::NotFound)
    }

    fn answer_system(&mut self, question: Question<'_>) -> Result<Answers, Problem> {
        Ok(match question {
            Question::OpenSession(user) => {
                let id = self.sessions.open(user)?;
                Ok((Answer::Session(id), Some(Client::Session(id))))
            }
            Question::CloseSession(id) if self.sessions.close(id) => Ok((Answer::Done, None)),
            Question::CloseSession(_) => Err(Refusal::NotFound),
            Question::IsPlaying => {
                self.player.advance(&mut self.voices);
                Ok((Answer::Playing(self.player.is_playing()), None))
            }
            _ => Err(Refusal::Denied),
        })
    }

    fn answer_session(
        &mut self,
        manager: &mut Manager,
        id: u32,
        question: Question<'_>,
        memory: Option<Handle>,
    ) -> Result<Answers, Problem> {
        let done = |result: Result<(), Refusal>| result.map(|()| (Answer::Done, None));
        // Il canale può restare aperto dopo la fine della sessione.
        let Some(preferences) = self.sessions.preferences(id) else {
            return Ok(Err(Refusal::NotFound));
        };
        Ok(match question {
            Question::ShareApplication => Ok((Answer::Shared, Some(Client::Application))),
            Question::ShareService => Ok((Answer::Shared, Some(Client::Service))),
            Question::ShareSettings => Ok((Answer::Shared, Some(Client::Settings(id)))),
            Question::ShareFiles => Ok((Answer::Shared, Some(Client::Files))),
            Question::Status => {
                let status = Answer::Status {
                    profile: preferences.profile(),
                    volume: preferences.volume,
                };
                Ok((status, None))
            }
            Question::GetSound(index) => {
                let sound = self.catalog.sounds().get(index as usize);
                let answer = sound.map(|sound| Answer::Sound {
                    id: sound.id,
                    is_enabled: preferences.is_enabled(sound),
                    is_replaced: preferences.is_replaced(sound),
                });
                answer.map(|answer| (answer, None)).ok_or(Refusal::NotFound)
            }
            Question::SetProfile(profile) => done(self.sessions.change(id, |preferences| {
                preferences.select(profile);
                Ok(())
            })?),
            Question::SetVolume(volume) => done(self.sessions.change(id, |preferences| {
                preferences.volume = volume;
                Ok(())
            })?),
            Question::Reset => done(self.sessions.restore(id, |preferences| {
                *preferences = Preferences::default();
                Ok(())
            })?),
            Question::SetEnabled {
                id: name,
                is_enabled,
            } => match self.find(name) {
                Ok((_, sound)) => done(self.sessions.change(id, |preferences| {
                    let changed = preferences.set_enabled(&sound, is_enabled);
                    changed.map_err(|_| Refusal::Storage)
                })?),
                Err(refusal) => Err(refusal),
            },
            Question::Restore(name) => match self.find(name) {
                Ok((_, sound)) => done(self.sessions.restore(id, |preferences| {
                    let changed = preferences.set_replaced(&sound, false);
                    changed.map_err(|_| Refusal::Storage)
                })?),
                Err(refusal) => Err(refusal),
            },
            Question::Replace { id: name, length } => {
                match (self.find(name), receive(memory, length)) {
                    (Ok((_, sound)), Ok(file)) => done(self.sessions.replace(id, &sound, &file)?),
                    (Err(refusal), _) | (_, Err(refusal)) => Err(refusal),
                }
            }
            Question::Preview(name) => match self.find(name) {
                Ok((index, sound)) => {
                    let outcome = if preferences.is_silent() || self.player.is_mute(manager) {
                        Outcome::Disabled
                    } else {
                        self.player.advance(&mut self.voices);
                        let slot = self.voices.preview(index, sound.tier);
                        self.start_sound(manager, slot, &sound)
                    };
                    Ok((Answer::Outcome(outcome), None))
                }
                Err(refusal) => Err(refusal),
            },
            Question::Play(_)
            | Question::OpenSession(_)
            | Question::CloseSession(_)
            | Question::IsPlaying => Err(Refusal::Denied),
        })
    }

    fn play(
        &mut self,
        manager: &mut Manager,
        (index, sound): (usize, Sound<'static>),
        is_application: bool,
    ) -> (Answer<'static>, Option<Client>) {
        // I suoni già finiti lasciano il posto.
        self.player.advance(&mut self.voices);
        let now = nova_rt::now();
        // Un suono che non si sentirebbe non parte: chi spegne il computer ne attende la fine.
        let outcome = if self.sessions.current().is_audible(&sound) && !self.player.is_mute(manager)
        {
            let decision = if is_application {
                self.voices.request_application(now, index)
            } else {
                self.voices.request(now, index, sound.tier)
            };
            match decision {
                Decision::Play(slot) => self.start_sound(manager, slot, &sound),
                refused => {
                    // Un'applicazione potrebbe riempire il registro.
                    if !is_application {
                        log!("Suono {} non riprodotto: {refused:?}", sound.id);
                    }
                    Outcome::Limited
                }
            }
        } else {
            Outcome::Disabled
        };
        (Answer::Outcome(outcome), None)
    }

    /// Riproduce il file scelto dall'utente o, se non si può, quello originale.
    fn start_sound(&mut self, manager: &mut Manager, slot: usize, sound: &Sound<'_>) -> Outcome {
        let mut result = Err(player::Problem::NoFile);
        if let Some(file) = self.sessions.replacement(sound) {
            // Il volume di un file dell'utente lo decide lui.
            result = self.player.start(manager, slot, (file, Attenuation::NONE));
        }
        if matches!(
            result,
            Err(player::Problem::NoFile | player::Problem::Wave(_))
        ) {
            result = match files::read_sound(&mut self.folder, sound.file) {
                Ok(Some(file)) => self.player.start(manager, slot, (file, sound.attenuation)),
                Ok(None) => Err(player::Problem::NoFile),
                Err(error) => Err(player::Problem::File(error)),
            };
        }
        let Err(problem) = result else {
            return Outcome::Played;
        };
        // Un computer senza audio non è un guasto da segnalare a ogni evento.
        if !problem.is_expected() {
            log!("Suono {} non riprodotto: {problem:?}", sound.id);
        }
        self.player.stop(slot);
        self.voices.finish(slot);
        Outcome::Unavailable
    }
}

/// Copia un file dalla memoria di un client, che potrebbe ancora modificarla, e solo dopo lo controlla.
fn receive(memory: Option<Handle>, length: u32) -> Result<Vec<u8>, Refusal> {
    let length = length as usize;
    if length > MAX_FILE {
        return Err(Refusal::Wave);
    }
    let memory = SharedMemory(memory.ok_or(Refusal::Request)?);
    let mapping = memory.map(false).map_err(|_| Refusal::Request)?;
    if mapping.length() < length {
        return Err(Refusal::Request);
    }
    let mut file = vec![0; length];
    mapping.read(0, &mut file);
    match Wave::parse(&file) {
        Ok(_) => Ok(file),
        Err(_) => Err(Refusal::Wave),
    }
}
