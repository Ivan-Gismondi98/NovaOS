//! Ingresso con cui una sessione ritrova i servizi che si sono interrotti.
//!
//! All'inizio la sessione riceve un canale verso ogni servizio. Se un servizio si interrompe il canale si chiude: da qui
//! la sessione ne chiede un altro al programma iniziale, che decide se può averlo. Da qui passa anche la richiesta di
//! sospendere il computer, e si sa se il firmware impone Secure Boot.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message, Received};

/// Nome con cui la sessione riceve l'ingresso.
pub const SERVICE: &str = "servizi";
/// Lunghezza massima del nome di un servizio.
const MAX_NAME: usize = 32;
const PROTOCOL: u32 = u32::from_le_bytes(*b"SESS");
const OPEN: u32 = 1;
/// Dati: zero per sapere soltanto se si può, uno per farlo. Risposta: [`Suspension`], su un byte.
const SUSPEND: u32 = 2;
/// Senza dati. Risposta: un byte se si conosce lo stato, altrimenti nulla.
const SECURE_BOOT: u32 = 3;
/// Senza dati. Risposta: un byte.
const ENCRYPTED_DATA: u32 = 4;
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Il programma iniziale attende che il servizio riparta, o rinuncia prima.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));

/// L'ingresso non serve più.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lost;

/// Risposta a chi vuole sospendere il computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suspension {
    /// Questo computer, o questo utente, non può.
    Unavailable,
    /// È possibile. Se è stato chiesto, il computer si sospende subito dopo la risposta.
    Accepted,
    /// Un disco collegato dall'esterno perderebbe ciò che non è ancora scritto.
    ExternalDisk,
}

const SUSPENSIONS: [Suspension; 3] = [
    Suspension::Unavailable,
    Suspension::Accepted,
    Suspension::ExternalDisk,
];

/// Che cosa chiede la sessione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish<'a> {
    /// Vedere [`Door::open`]. Si risponde con [`Answer::Service`].
    Open(&'a str),
    /// Vedere [`Door::suspend`] e [`Door::can_suspend`]. Si risponde con [`Answer::Suspension`].
    Suspend { is_question: bool },
    /// Vedere [`Door::secure_boot`]. Si risponde con [`Answer::SecureBoot`].
    SecureBoot,
    /// Vedere [`Door::has_encrypted_data`]. Si risponde con [`Answer::EncryptedData`].
    EncryptedData,
}

#[derive(Debug)]
pub enum Answer {
    Service(Option<Channel>),
    Suspension(Suspension),
    SecureBoot(Option<bool>),
    EncryptedData(bool),
}

#[derive(Debug)]
pub struct Door(pub Channel);

impl Door {
    /// Chiede un altro canale verso un servizio, con gli stessi diritti del primo. Assente se il servizio non funziona, o
    /// se la sessione non può usarlo.
    ///
    /// Dopo un errore l'ingresso va lasciato: una risposta in ritardo potrebbe riguardare un altro servizio.
    pub fn open(&self, name: &str) -> Result<Option<Channel>, Lost> {
        let received = self.ask(OPEN, name.as_bytes(), &mut [])?;
        let [channel, ..] = received.handles;
        Ok(channel.map(Channel))
    }

    /// Vero se la sessione può sospendere il computer. Vale quanto detto per [`Self::open`].
    pub fn can_suspend(&self) -> Result<bool, Lost> {
        Ok(self.ask_suspension(0)? != Suspension::Unavailable)
    }

    /// Chiede di bloccare lo schermo e sospendere il computer. La risposta arriva prima. Vale quanto detto per
    /// [`Self::open`].
    pub fn suspend(&self) -> Result<Suspension, Lost> {
        self.ask_suspension(1)
    }

    /// Vero se il firmware impone Secure Boot, falso se non lo fa. Assente se non si sa. Vale quanto detto per
    /// [`Self::open`].
    pub fn secure_boot(&self) -> Result<Option<bool>, Lost> {
        let mut answer = [0];
        let received = self.ask(SECURE_BOOT, &[], &mut answer)?;
        match &answer[..received.length] {
            [] => Ok(None),
            [is_active @ (0 | 1)] => Ok(Some(*is_active == 1)),
            _ => Err(Lost),
        }
    }

    /// Vero se i dati di questo computer sono cifrati sul disco. Vale quanto detto per [`Self::open`].
    pub fn has_encrypted_data(&self) -> Result<bool, Lost> {
        let mut answer = [0];
        let received = self.ask(ENCRYPTED_DATA, &[], &mut answer)?;
        match &answer[..received.length] {
            [is_encrypted @ (0 | 1)] => Ok(*is_encrypted == 1),
            _ => Err(Lost),
        }
    }

    fn ask_suspension(&self, is_wanted: u8) -> Result<Suspension, Lost> {
        let mut answer = [0];
        let received = self.ask(SUSPEND, &[is_wanted], &mut answer)?;
        let answer = SUSPENSIONS.get(usize::from(answer[0])).copied();
        answer.filter(|_| received.length == 1).ok_or(Lost)
    }

    fn ask(&self, kind: u32, data: &[u8], answer: &mut [u8]) -> Result<Received, Lost> {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        self.0
            .send(&mut message, TIMEOUT)
            .and_then(|()| self.0.receive(answer, TIMEOUT))
            .ok()
            .filter(|received| (received.protocol, received.kind) == (PROTOCOL, kind))
            .ok_or(Lost)
    }
}

/// Risponde a una richiesta già arrivata, con ciò che restituisce `answer`. Falso se l'ingresso non serve
/// più: la sessione lo ha chiuso o non segue il protocollo.
pub fn answer_door(door: &Channel, answer: impl FnOnce(Wish<'_>) -> Answer) -> bool {
    let mut name = [0; MAX_NAME];
    let received = match door.receive(&mut name, NOW) {
        Err(CallError::TimedOut) => return true,
        Ok(received) if received.protocol == PROTOCOL => received,
        _ => return false,
    };
    let wish = match (received.kind, &name[..received.length]) {
        (OPEN, name) => str::from_utf8(name).ok().map(Wish::Open),
        (SUSPEND, [0]) => Some(Wish::Suspend { is_question: true }),
        (SUSPEND, [1]) => Some(Wish::Suspend { is_question: false }),
        (SECURE_BOOT, []) => Some(Wish::SecureBoot),
        (ENCRYPTED_DATA, []) => Some(Wish::EncryptedData),
        _ => None,
    };
    let Some(wish) = wish else {
        return false;
    };
    let (channel, data) = match answer(wish) {
        Answer::Service(channel) => (channel, None),
        Answer::Suspension(suspension) => (None, Some([suspension as u8])),
        Answer::SecureBoot(is_active) => (None, is_active.map(|is_active| [is_active.into()])),
        Answer::EncryptedData(is_encrypted) => (None, Some([is_encrypted.into()])),
    };
    let mut message = Message {
        protocol: PROTOCOL,
        kind: received.kind,
        data: data.as_ref().map_or(&[], |data| data),
        handles: [channel.map(|channel| channel.0), None, None, None],
    };
    door.send(&mut message, NOW).is_ok()
}
