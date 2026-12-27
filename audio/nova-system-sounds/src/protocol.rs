//! Messaggi tra i programmi e il servizio dei suoni di sistema. **Protocollo provvisorio.**
//!
//! Un canale dà un solo ruolo: sistema, sessione o applicazione. Tutti segnalano eventi; solo la
//! sessione legge e cambia le preferenze, che sono quelle del suo utente.

use nova_audio_protocol::Volume;

use crate::catalog::{MAX_ID, is_id};
use crate::preferences::{Preset, Profile};

/// Nome del servizio.
pub const SERVICE: &str = "suoni";
/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5353_0001;
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 4 + MAX_ID;

const NUMBER: usize = size_of::<u32>();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    /// Segnala l'evento con questo identificatore. Il servizio decide se si sente. Un'applicazione può
    /// chiedere solo i suoni generici, vedere [`crate::Sound::is_generic`].
    Play(&'a str),

    // Chi avvia il sistema.
    /// Usa le preferenze di un utente, o quelle iniziali per un ospite, che non può salvarle.
    OpenSession(Option<u32>),
    CloseSession(u32),
    /// Chiede se un suono è in corso, per attenderne la fine prima dello spegnimento.
    IsPlaying,

    // Sessione.
    /// Chiede un canale per un'applicazione.
    ShareApplication,
    /// Chiede un canale per un componente del sistema che lavora nella sessione: può segnalare ogni evento e
    /// nient'altro.
    ShareService,
    /// Chiede un canale per le impostazioni: può leggere e cambiare le preferenze e provare un suono, ma non
    /// segnalare eventi né chiedere altri canali.
    ShareSettings,
    /// Chiede un canale per il programma che gestisce i file: può segnalare solo gli eventi del Cestino.
    ShareFiles,
    Status,
    SetProfile(Profile),
    SetVolume(Volume),
    SetEnabled {
        id: &'a str,
        is_enabled: bool,
    },
    /// Suono alla posizione indicata, nell'ordine del catalogo.
    GetSound(u32),
    /// Fa sentire un suono anche se è spento, ma non durante il silenzio generale.
    Preview(&'a str),
    /// Usa un file WAV dell'utente al posto di quello originale. Handle: la memoria che lo contiene, di
    /// cui valgono i primi `length` byte.
    Replace {
        id: &'a str,
        length: u32,
    },
    /// Torna al suono originale.
    Restore(&'a str),
    /// Torna alle preferenze iniziali, senza suoni sostituiti.
    Reset,
}

/// Che cosa è successo a un evento segnalato. Nessun caso è un errore per chi lo segnala.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Outcome {
    /// Il suono è iniziato.
    Played,
    /// L'utente non vuole sentirlo.
    Disabled,
    /// Troppi suoni, o lo stesso, in poco tempo.
    Limited,
    /// Manca l'audio, oppure il file non si può leggere.
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    /// Richiesta errata.
    Request,
    /// Il canale non dà questo diritto, oppure un ospite chiede di salvare un file.
    Denied,
    /// L'evento, la posizione o la sessione non esiste.
    NotFound,
    /// Il file non è un suono adatto: vedere [`crate::Wave`].
    Wave,
    /// Non si è potuto salvare: vale ancora la scelta precedente.
    Storage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply<'a> {
    Outcome(Outcome),
    Done,
    /// Handle: il canale, assente se il servizio non ha più posto.
    Shared,
    /// Numero della sessione. Handle: come [`Self::Shared`].
    Session(u32),
    Playing(bool),
    Status {
        profile: Profile,
        volume: Volume,
    },
    Sound {
        id: &'a str,
        is_enabled: bool,
        is_replaced: bool,
    },
    Refused(Refusal),
}

const PROFILES: [Profile; 5] = [
    Profile::Preset(Preset::Silent),
    Profile::Preset(Preset::Minimal),
    Profile::Preset(Preset::Standard),
    Profile::Preset(Preset::Complete),
    Profile::Custom,
];
const OUTCOMES: [Outcome; 4] = [
    Outcome::Played,
    Outcome::Disabled,
    Outcome::Limited,
    Outcome::Unavailable,
];
const REFUSALS: [Refusal; 5] = [
    Refusal::Request,
    Refusal::Denied,
    Refusal::NotFound,
    Refusal::Wave,
    Refusal::Storage,
];

fn profile_code(profile: Profile) -> u8 {
    match profile {
        Profile::Preset(Preset::Silent) => 0,
        Profile::Preset(Preset::Minimal) => 1,
        Profile::Preset(Preset::Standard) => 2,
        Profile::Preset(Preset::Complete) => 3,
        Profile::Custom => 4,
    }
}

fn get<T: Copy>(all: &[T], code: u8) -> Option<T> {
    all.get(usize::from(code)).copied()
}

fn flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn number(data: &[u8]) -> Option<u32> {
    data.try_into().ok().map(u32::from_le_bytes)
}

fn volume(level: u8, muted: u8) -> Option<Volume> {
    Volume::new(level, flag(muted)?)
}

fn id(data: &[u8]) -> Option<&str> {
    str::from_utf8(data).ok().filter(|id| is_id(id))
}

/// Unisce le parti di un messaggio e ne restituisce la lunghezza. Se non c'è posto il messaggio resta
/// vuoto, e chi lo riceve lo rifiuta.
fn join(buffer: &mut [u8; MAX_LENGTH], parts: [&[u8]; 2]) -> usize {
    let [first, second] = parts;
    let length = first.len() + second.len();
    let Some(target) = buffer.get_mut(..length) else {
        return 0;
    };
    let (start, end) = target.split_at_mut(first.len());
    start.copy_from_slice(first);
    end.copy_from_slice(second);
    length
}

impl<'a> Request<'a> {
    /// Tipo e lunghezza del messaggio.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let mut put = |kind, first: &[u8], second: &str| {
            let length = join(buffer, [first, second.as_bytes()]);
            (kind, length)
        };
        match *self {
            Self::Play(id) => put(1, &[], id),
            Self::OpenSession(None) => put(2, &[], ""),
            Self::OpenSession(Some(user)) => put(2, &user.to_le_bytes(), ""),
            Self::CloseSession(session) => put(3, &session.to_le_bytes(), ""),
            Self::ShareApplication => put(4, &[], ""),
            Self::Status => put(5, &[], ""),
            Self::SetProfile(profile) => put(6, &[profile_code(profile)], ""),
            Self::SetVolume(volume) => put(7, &[volume.level(), volume.is_muted.into()], ""),
            Self::SetEnabled { id, is_enabled } => put(8, &[is_enabled.into()], id),
            Self::GetSound(index) => put(9, &index.to_le_bytes(), ""),
            Self::Preview(id) => put(10, &[], id),
            Self::Replace { id, length } => put(11, &length.to_le_bytes(), id),
            Self::Restore(id) => put(12, &[], id),
            Self::Reset => put(13, &[], ""),
            Self::IsPlaying => put(14, &[], ""),
            Self::ShareService => put(15, &[], ""),
            Self::ShareSettings => put(16, &[], ""),
            Self::ShareFiles => put(17, &[], ""),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        Some(match (kind, data) {
            (1, data) => Self::Play(id(data)?),
            (2, []) => Self::OpenSession(None),
            (2, data) => Self::OpenSession(Some(number(data)?)),
            (3, data) => Self::CloseSession(number(data)?),
            (4, []) => Self::ShareApplication,
            (5, []) => Self::Status,
            (6, &[code]) => Self::SetProfile(get(&PROFILES, code)?),
            (7, &[level, muted]) => Self::SetVolume(volume(level, muted)?),
            (8, [is_enabled, name @ ..]) => Self::SetEnabled {
                id: id(name)?,
                is_enabled: flag(*is_enabled)?,
            },
            (9, data) => Self::GetSound(number(data)?),
            (10, data) => Self::Preview(id(data)?),
            (11, data) => {
                let (length, name) = data.split_at_checked(NUMBER)?;
                Self::Replace {
                    id: id(name)?,
                    length: number(length)?,
                }
            }
            (12, data) => Self::Restore(id(data)?),
            (13, []) => Self::Reset,
            (14, []) => Self::IsPlaying,
            (15, []) => Self::ShareService,
            (16, []) => Self::ShareSettings,
            (17, []) => Self::ShareFiles,
            _ => return None,
        })
    }
}

impl<'a> Reply<'a> {
    /// Tipo e lunghezza del messaggio.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let mut put = |kind, first: &[u8], second: &str| {
            let length = join(buffer, [first, second.as_bytes()]);
            (kind, length)
        };
        match *self {
            Self::Outcome(outcome) => put(1, &[outcome as u8], ""),
            Self::Done => put(2, &[], ""),
            Self::Shared => put(3, &[], ""),
            Self::Session(session) => put(4, &session.to_le_bytes(), ""),
            Self::Status { profile, volume } => {
                let volume = [volume.level(), volume.is_muted.into()];
                put(5, &[profile_code(profile), volume[0], volume[1]], "")
            }
            Self::Sound {
                id,
                is_enabled,
                is_replaced,
            } => put(6, &[is_enabled.into(), is_replaced.into()], id),
            Self::Refused(refusal) => put(7, &[refusal as u8], ""),
            Self::Playing(is_playing) => put(8, &[is_playing.into()], ""),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        Some(match (kind, data) {
            (1, &[code]) => Self::Outcome(get(&OUTCOMES, code)?),
            (2, []) => Self::Done,
            (3, []) => Self::Shared,
            (4, data) => Self::Session(number(data)?),
            (5, &[profile, level, muted]) => Self::Status {
                profile: get(&PROFILES, profile)?,
                volume: volume(level, muted)?,
            },
            (6, [is_enabled, is_replaced, name @ ..]) => Self::Sound {
                id: id(name)?,
                is_enabled: flag(*is_enabled)?,
                is_replaced: flag(*is_replaced)?,
            },
            (7, &[code]) => Self::Refused(get(&REFUSALS, code)?),
            (8, &[is_playing]) => Self::Playing(flag(is_playing)?),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::*;

    const ID: &str = "rete.persa";

    fn requests(id: &str) -> Vec<Request<'_>> {
        let volume = Volume::new(35, true).unwrap();
        let mut requests: Vec<_> = PROFILES.map(Request::SetProfile).into();
        requests.extend([
            Request::Play(id),
            Request::OpenSession(None),
            Request::OpenSession(Some(1000)),
            Request::CloseSession(7),
            Request::ShareApplication,
            Request::ShareService,
            Request::ShareSettings,
            Request::ShareFiles,
            Request::Status,
            Request::SetVolume(volume),
            Request::SetEnabled {
                id,
                is_enabled: true,
            },
            Request::GetSound(u32::MAX),
            Request::Preview(id),
            Request::Replace {
                id,
                length: 1 << 20,
            },
            Request::Restore(id),
            Request::Reset,
            Request::IsPlaying,
        ]);
        requests
    }

    fn replies(id: &str) -> Vec<Reply<'_>> {
        let mut replies: Vec<_> = OUTCOMES.map(Reply::Outcome).into();
        replies.extend(REFUSALS.map(Reply::Refused));
        replies.extend(PROFILES.map(|profile| Reply::Status {
            profile,
            volume: Volume::FULL,
        }));
        replies.extend([
            Reply::Done,
            Reply::Shared,
            Reply::Session(3),
            Reply::Playing(true),
            Reply::Sound {
                id,
                is_enabled: false,
                is_replaced: true,
            },
        ]);
        replies
    }

    /// L'identificatore più lungo che si può scrivere.
    fn longest() -> String {
        "a".repeat(MAX_ID - 2) + ".b"
    }

    #[test]
    fn messages_survive_the_round_trip() {
        let longest = longest();
        let mut buffer = [0; MAX_LENGTH];
        for id in [ID, &longest] {
            for request in requests(id) {
                let (kind, length) = request.encode(&mut buffer);
                assert_eq!(Request::decode(kind, &buffer[..length]), Some(request));
            }
            for reply in replies(id) {
                let (kind, length) = reply.encode(&mut buffer);
                assert_eq!(Reply::decode(kind, &buffer[..length]), Some(reply));
            }
        }
    }

    #[test]
    fn wrong_requests_are_refused() {
        let mut buffer = [0; MAX_LENGTH];
        for wrong in ["", "../segreto", "rete", &(longest() + "bbbbb")] {
            for request in [
                Request::Play(wrong),
                Request::Preview(wrong),
                Request::Restore(wrong),
                Request::SetEnabled {
                    id: wrong,
                    is_enabled: true,
                },
                Request::Replace {
                    id: wrong,
                    length: 1,
                },
            ] {
                let (kind, length) = request.encode(&mut buffer);
                assert_eq!(Request::decode(kind, &buffer[..length]), None);
            }
        }
        for (kind, data) in [
            (0, &b""[..]),
            (1, b"rete.\xff"),
            (2, b"123"),
            (4, b"a"),
            (6, &[5]),
            (7, &[101, 0]),
            (7, &[50, 2]),
            (8, b"\x02rete.persa"),
            (9, b"12345"),
            (11, b"123"),
            (14, b"a"),
            (15, b"a"),
            (16, b"a"),
            (17, b"a"),
            (18, b""),
        ] {
            assert_eq!(Request::decode(kind, data), None, "{kind}");
        }
        for (kind, data) in [
            (1, &[4][..]),
            (1, &[]),
            (2, &[0]),
            (4, &[0]),
            (5, &[5, 0, 0]),
            (6, &[0]),
            (7, &[5]),
            (8, &[2]),
            (9, &[]),
        ] {
            assert_eq!(Reply::decode(kind, data), None, "{kind}");
        }
    }
}
