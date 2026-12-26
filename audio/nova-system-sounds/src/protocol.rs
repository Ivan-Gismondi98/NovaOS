//! Messaggi tra i programmi e il servizio dei suoni di sistema.

use crate::catalog::is_id;

/// Nome del servizio.
pub const SERVICE: &str = "suoni";
/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5353_0001;

const PLAY: u32 = 1;
const SHARE: u32 = 2;

const OUTCOME: u32 = 1;
const SHARED: u32 = 2;
const REFUSED: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    /// Segnala l'evento con questo identificatore. Il servizio decide se si sente.
    Play(&'a str),
    /// Chiede un canale per un altro programma, che potrà segnalare gli stessi eventi.
    Share,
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
    /// L'evento non è nel catalogo.
    NotFound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Outcome(Outcome),
    /// Handle: il canale, assente se il servizio non ha più posto.
    Shared,
    Refused(Refusal),
}

impl<'a> Request<'a> {
    /// Tipo e dati del messaggio.
    #[must_use]
    pub fn encode(&self) -> (u32, &'a [u8]) {
        match self {
            Self::Play(id) => (PLAY, id.as_bytes()),
            Self::Share => (SHARE, &[]),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        match (kind, data) {
            (PLAY, id) => {
                let id = str::from_utf8(id).ok()?;
                is_id(id).then_some(Self::Play(id))
            }
            (SHARE, []) => Some(Self::Share),
            _ => None,
        }
    }
}

impl Reply {
    /// Tipo del messaggio e, se c'è, il suo unico byte.
    #[must_use]
    pub fn encode(self) -> (u32, Option<u8>) {
        match self {
            Self::Outcome(outcome) => (OUTCOME, Some(outcome as u8)),
            Self::Shared => (SHARED, None),
            Self::Refused(refusal) => (REFUSED, Some(refusal as u8)),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        Some(match (kind, data) {
            (OUTCOME, [0]) => Self::Outcome(Outcome::Played),
            (OUTCOME, [1]) => Self::Outcome(Outcome::Disabled),
            (OUTCOME, [2]) => Self::Outcome(Outcome::Limited),
            (OUTCOME, [3]) => Self::Outcome(Outcome::Unavailable),
            (SHARED, []) => Self::Shared,
            (REFUSED, [0]) => Self::Refused(Refusal::Request),
            (REFUSED, [1]) => Self::Refused(Refusal::NotFound),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_round_trip() {
        for request in [Request::Play("rete.persa"), Request::Share] {
            let (kind, data) = request.encode();
            assert_eq!(Request::decode(kind, data), Some(request));
        }
        for reply in [
            Reply::Outcome(Outcome::Played),
            Reply::Outcome(Outcome::Disabled),
            Reply::Outcome(Outcome::Limited),
            Reply::Outcome(Outcome::Unavailable),
            Reply::Shared,
            Reply::Refused(Refusal::Request),
            Reply::Refused(Refusal::NotFound),
        ] {
            let (kind, data) = reply.encode();
            assert_eq!(Reply::decode(kind, data.as_slice()), Some(reply));
        }
    }

    #[test]
    fn wrong_messages_are_refused() {
        for (kind, data) in [
            (0, &b""[..]),
            (PLAY, b""),
            (PLAY, b"../segreto"),
            (PLAY, b"rete.\xff"),
            (SHARE, b"a"),
            (3, b""),
        ] {
            assert_eq!(Request::decode(kind, data), None);
        }
        for (kind, data) in [
            (OUTCOME, &[4][..]),
            (OUTCOME, &[]),
            (OUTCOME, &[0, 0]),
            (SHARED, &[0]),
            (REFUSED, &[2]),
            (4, &[]),
        ] {
            assert_eq!(Reply::decode(kind, data), None);
        }
    }
}
