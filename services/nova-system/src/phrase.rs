//! Frase dei dati cifrati, chiesta prima di avviare i servizi: quasi tutti hanno le loro cartelle in quei dati.
//!
//! Provarla occupa molta memoria per un secondo. Lo fa un processo a parte, che poi termina e la restituisce.

use core::time::Duration;

use nova_file_protocol::owner::{self, Locked};
use nova_partition::Guid;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::process::{self, Launch, Process};
use nova_supervision::system;
use zeroize::Zeroizing;

use crate::login::{Guard, Wish};
use crate::volumes::{Key, VAULT_PAGES};
use crate::{Problem, System};

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Memoria per il calcolo, al massimo: quella che `cryptsetup` può scegliere da solo.
const MAX_PAGES: u64 = (1 << 30) / crate::PAGE;
const STACK_PAGES: u32 = 64;
const KIB_PER_PAGE: u64 = crate::PAGE / 1024;

pub(crate) enum Answer {
    Open(Key),
    Restart,
    ShutDown,
}

/// Una frase che si sta provando, o cambiando.
struct Attempt {
    process: Process,
    channel: Channel,
}

impl Attempt {
    /// `kind` è [`owner::DERIVE`] o [`owner::CHANGE`], `phrase` ciò che segue la memoria.
    fn start(
        system: &System<'_>,
        data: Guid,
        (kind, phrase): (u32, &[u8]),
        pages: u64,
    ) -> Result<Self, Problem> {
        let disk = &system.base.disk;
        // Chi prova soltanto una frase non può scrivere.
        let disk = if kind == owner::CHANGE {
            disk.share_to_write(data)?
        } else {
            disk.share_to_read(data)?
        };
        let [channel, far] = Channel::pair()?;
        let pages = pages.min(MAX_PAGES);
        let launch = Launch {
            pages: pages + VAULT_PAGES,
            stack_pages: STACK_PAGES,
            ..Launch::ORDINARY
        };
        let process = system.resources.program("file")?;
        let process = process.start_with(&launch, Some(far.0))?;
        let mut content = Zeroizing::new([0; 4 + system::MAX_PHRASE]);
        content[..4].copy_from_slice(&((pages * KIB_PER_PAGE) as u32).to_le_bytes());
        content[4..4 + phrase.len()].copy_from_slice(phrase);
        let mut message = Message {
            protocol: owner::PROTOCOL,
            kind,
            data: &content[..4 + phrase.len()],
            handles: [Some(disk.0), None, None, None],
        };
        channel.send(&mut message, NOW)?;
        Ok(Self { process, channel })
    }

    /// `None` finché il calcolo continua.
    fn result(&self) -> Option<Result<Key, Locked>> {
        let mut key = Key::new([0; 64]);
        match self.channel.receive(&mut key[..], NOW) {
            Err(CallError::TimedOut) => None,
            Ok(received) if received.kind == owner::READY && received.length == key.len() => {
                Some(Ok(key))
            }
            Ok(received) if received.kind == owner::FAILED => {
                Some(Err(Locked::from_byte(key[0]).unwrap_or(Locked::Device)))
            }
            _ => Some(Err(Locked::Device)),
        }
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        let _ = self.process.stop();
    }
}

/// Mostra la schermata finché la frase è giusta, o l'utente rinuncia.
pub(crate) fn ask(system: &mut System<'_>, data: Guid) -> Result<Answer, Problem> {
    if !system.services.has_display {
        return Err(Problem::Missing("schermo per la frase dei dati"));
    }
    let guard_pages = system.guard_pages();
    let mut guard = Guard::start_for_phrase(system, guard_pages)?
        .ok_or(Problem::Missing(crate::session::LOGIN))?;
    log!("Dati cifrati: in attesa della frase");
    let mut attempt = None::<Attempt>;
    loop {
        system.check()?;
        guard.update(system)?;
        if let Some(result) = attempt.as_ref().and_then(Attempt::result) {
            attempt = None;
            match result {
                Ok(key) => {
                    log!("Dati cifrati aperti");
                    guard.answer_phrase(0)?;
                    return Ok(Answer::Open(key));
                }
                Err(reason) => guard.answer_phrase(reason as u8)?,
            }
        }
        if attempt.is_none() {
            let mut phrase = Zeroizing::new([0; system::MAX_PHRASE]);
            let wish = guard.wish(&mut phrase)?;
            match wish {
                Wish::Phrase(length) | Wish::Change(length) => {
                    let kind = match wish {
                        Wish::Change(_) => owner::CHANGE,
                        _ => owner::DERIVE,
                    };
                    let pages = system.pages.saturating_sub(guard_pages + VAULT_PAGES);
                    attempt = match Attempt::start(system, data, (kind, &phrase[..length]), pages) {
                        Ok(attempt) => Some(attempt),
                        Err(Problem::Call(CallError::Memory)) => {
                            guard.answer_phrase(Locked::Memory as u8)?;
                            None
                        }
                        Err(problem) => return Err(problem),
                    };
                    continue;
                }
                Wish::Restart => return Ok(Answer::Restart),
                Wish::Nothing => {}
            }
        }
        if let Some((outcome, _)) = guard.outcome()? {
            return match outcome {
                process::Outcome::Exited(0) => Ok(Answer::ShutDown),
                outcome => Err(Problem::Ended("accesso", outcome)),
            };
        }
        let channel: &Handle = match &attempt {
            Some(attempt) => &attempt.channel.0,
            None => guard.channel(),
        };
        system.wait(guard.handles().chain([channel]), None)?;
    }
}
