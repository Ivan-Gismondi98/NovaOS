//! Messaggi del servizio delle preferenze. **Protocollo provvisorio.**
//!
//! Un canale dà un solo ruolo: sistema, identità o sessione. Una sessione vede e cambia solo le preferenze del
//! suo utente. Le applicazioni non ricevono un canale: l'aspetto arriva loro con gli eventi delle finestre.

use nova_permissions::Owner;

use crate::MAX_TEXT;

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5046_0001;
/// Nome del servizio.
pub const SERVICE: &str = "preferenze";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    // Chi avvia il sistema.
    /// Un utente ha iniziato a usare il computer. L'ospite trova sempre i valori iniziali.
    Begin(Owner),
    /// Chiede un canale per la sessione di un utente.
    Share(Owner),
    /// Chiede un avviso che viene segnalato a ogni cambiamento.
    Watch,
    /// Preferenze di un utente.
    ReadOf(Owner),

    /// Come [`Self::ReadGestures`], per un utente.
    ReadGesturesOf(Owner),

    // Servizio di identità.
    /// L'utente è stato eliminato.
    Delete(u32),

    // Sessione, e chi risponde all'ingresso che le è stato consegnato.
    Read,
    /// Una o più scelte, nel formato di [`crate::Preferences::changed`].
    Change(&'a str),
    /// Applicazioni preferite e recenti. Risposta: [`Reply::Text`], per [`crate::Applications::parse`].
    ReadApplications,
    /// Le sostituisce tutte, con un testo della stessa forma.
    SaveApplications(&'a str),
    /// Come ricevere le notifiche. Risposta: [`Reply::Text`], per [`crate::Notifications::parse`].
    ReadNotifications,
    /// Lo sostituisce, con un testo della stessa forma.
    SaveNotifications(&'a str),
    /// Cartelle del dock. Risposta: [`Reply::Text`], per [`crate::Folders::parse`].
    ReadFolders,
    /// Le sostituisce tutte, con un testo della stessa forma.
    SaveFolders(&'a str),
    /// Come usare mouse, tasti e gesti. Risposta: [`Reply::Text`], per [`crate::Gestures::parse`].
    ReadGestures,
    /// Una o più scelte, nel formato di [`crate::Gestures::changed`].
    ChangeGestures(&'a str),
    /// Richiesta a un ingresso: un canale nuovo, perché il servizio è ripartito.
    Renew,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply<'a> {
    Done,
    /// Con un canale o un avviso.
    Shared,
    /// Nel formato di [`crate::Preferences::parse`], o in quello indicato dalla richiesta.
    Text(&'a str),
    Refused(Refusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    /// Richiesta non valida.
    Request,
    /// Il canale non dà questo diritto.
    Denied,
    /// Preferenze sconosciute, o che non si possono applicare.
    Invalid,
    /// Il disco è pieno: valgono ancora le preferenze di prima.
    Full,
    /// Il servizio non esiste o è stato abbandonato.
    Unavailable,
}

const REFUSALS: [Refusal; 5] = [
    Refusal::Request,
    Refusal::Denied,
    Refusal::Invalid,
    Refusal::Full,
    Refusal::Unavailable,
];

fn write<'b>(buffer: &'b mut [u8; MAX_TEXT], data: &[u8]) -> Option<&'b [u8]> {
    let target = buffer.get_mut(..data.len())?;
    target.copy_from_slice(data);
    Some(target)
}

fn write_owner<'b>(buffer: &'b mut [u8; MAX_TEXT], owner: &Owner) -> Option<&'b [u8]> {
    match owner {
        Owner::User(user) => write(buffer, &user.to_le_bytes()),
        Owner::Guest => write(buffer, &[]),
    }
}

fn number(data: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(data.try_into().ok()?))
}

fn owner(data: &[u8]) -> Option<Owner> {
    if data.is_empty() {
        Some(Owner::Guest)
    } else {
        number(data).map(Owner::User)
    }
}

impl<'a> Request<'a> {
    /// Tipo e dati, scritti in `buffer`. `None` se il testo è troppo lungo.
    pub fn encode<'b>(&self, buffer: &'b mut [u8; MAX_TEXT]) -> Option<(u32, &'b [u8])> {
        let (kind, data) = match self {
            Self::Begin(owner) => (1, write_owner(buffer, owner)),
            Self::Share(owner) => (2, write_owner(buffer, owner)),
            Self::Watch => (3, write(buffer, &[])),
            Self::ReadOf(owner) => (4, write_owner(buffer, owner)),
            Self::ReadGesturesOf(owner) => (5, write_owner(buffer, owner)),
            Self::Delete(user) => (10, write(buffer, &user.to_le_bytes())),
            Self::Read => (20, write(buffer, &[])),
            Self::Change(text) => (21, write(buffer, text.as_bytes())),
            Self::Renew => (22, write(buffer, &[])),
            Self::ReadApplications => (23, write(buffer, &[])),
            Self::SaveApplications(text) => (24, write(buffer, text.as_bytes())),
            Self::ReadNotifications => (25, write(buffer, &[])),
            Self::SaveNotifications(text) => (26, write(buffer, text.as_bytes())),
            Self::ReadGestures => (27, write(buffer, &[])),
            Self::ChangeGestures(text) => (28, write(buffer, text.as_bytes())),
            Self::ReadFolders => (29, write(buffer, &[])),
            Self::SaveFolders(text) => (30, write(buffer, text.as_bytes())),
        };
        Some((kind, data?))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        Some(match kind {
            1 => Self::Begin(owner(data)?),
            2 => Self::Share(owner(data)?),
            3 if data.is_empty() => Self::Watch,
            4 => Self::ReadOf(owner(data)?),
            5 => Self::ReadGesturesOf(owner(data)?),
            10 => Self::Delete(number(data)?),
            20 if data.is_empty() => Self::Read,
            21 => Self::Change(str::from_utf8(data).ok()?),
            22 if data.is_empty() => Self::Renew,
            23 if data.is_empty() => Self::ReadApplications,
            24 => Self::SaveApplications(str::from_utf8(data).ok()?),
            25 if data.is_empty() => Self::ReadNotifications,
            26 => Self::SaveNotifications(str::from_utf8(data).ok()?),
            27 if data.is_empty() => Self::ReadGestures,
            28 => Self::ChangeGestures(str::from_utf8(data).ok()?),
            29 if data.is_empty() => Self::ReadFolders,
            30 => Self::SaveFolders(str::from_utf8(data).ok()?),
            _ => return None,
        })
    }
}

impl<'a> Reply<'a> {
    /// Tipo e dati, scritti in `buffer`. `None` se il testo è troppo lungo.
    pub fn encode<'b>(&self, buffer: &'b mut [u8; MAX_TEXT]) -> Option<(u32, &'b [u8])> {
        let (kind, data) = match self {
            Self::Done => (100, write(buffer, &[])),
            Self::Shared => (101, write(buffer, &[])),
            Self::Text(text) => (102, write(buffer, text.as_bytes())),
            Self::Refused(refusal) => (103, write(buffer, &[*refusal as u8])),
        };
        Some((kind, data?))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        Some(match (kind, data) {
            (100, []) => Self::Done,
            (101, []) => Self::Shared,
            (102, _) => Self::Text(str::from_utf8(data).ok()?),
            (103, [refusal]) => Self::Refused(*REFUSALS.get(usize::from(*refusal))?),
            _ => return None,
        })
    }
}
