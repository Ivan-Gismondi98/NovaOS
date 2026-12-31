//! Scelta di una password da parte dell'utente.
//!
//! Il browser non vede l'archivio di `RustyVault`: chiede al gestore delle applicazioni di aprire la finestra di
//! sistema, e riceve un canale verso di lei, [`Pending`]. Le dice l'origine della pagina, e se l'utente scrive la password
//! principale e sceglie una voce riceve **solo** il nome utente e la password di quella. Se l'utente rinuncia il canale si
//! chiude, senza dire perché. **Protocollo provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::{CallError, MAX_DATA};
use zeroize::Zeroizing;

/// Nome con cui la finestra riceve il canale verso chi ha chiesto la password.
pub const SERVICE: &str = "scelta-password";
/// Identifica il protocollo; i 16 bit bassi sono la versione.
const PROTOCOL: u32 = 0x5043_0001;
/// Il programma dice per quale sito. Dati: l'origine, come `https://esempio.it`.
const ASK: u32 = 1;
/// L'utente ha scelto. Dati: byte del nome utente su due byte, nome utente e password.
const GIVEN: u32 = 2;
/// Byte di un'origine, al massimo: un nome ne ha 253, più protocollo e porta.
const MAX_ORIGIN: usize = 270;
const NUMBER: usize = size_of::<u16>();
/// Byte del nome utente e della password, insieme.
pub const MAX_CREDENTIALS: usize = MAX_DATA - NUMBER;

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Il programma invia la richiesta appena riceve il canale.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Ciò che l'utente ha scelto per una pagina. La memoria che occupa si azzera.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub user: Zeroizing<String>,
    pub password: Zeroizing<String>,
}

/// Il contenuto non deve finire nei registri.
impl fmt::Debug for Credentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Credentials")
    }
}

/// `None` se non stanno in un messaggio.
fn encode(user: &str, password: &str) -> Option<Zeroizing<Vec<u8>>> {
    if user.len() + password.len() > MAX_CREDENTIALS {
        return None;
    }
    // Già lungo quanto serve: crescendo lascerebbe in memoria copie non azzerate.
    let mut data = Zeroizing::new(Vec::with_capacity(NUMBER + user.len() + password.len()));
    data.extend((user.len() as u16).to_le_bytes());
    data.extend(user.as_bytes());
    data.extend(password.as_bytes());
    Some(data)
}

fn decode(data: &[u8]) -> Option<Credentials> {
    let (length, texts) = data.split_first_chunk::<NUMBER>()?;
    let (user, password) = texts.split_at_checked(u16::from_le_bytes(*length).into())?;
    let text = |bytes| Some(Zeroizing::new(String::from(str::from_utf8(bytes).ok()?)));
    Some(Credentials {
        user: text(user)?,
        password: text(password)?,
    })
}

/// Un'origine senza caratteri che ne nascondano altri. Che sia valida lo controlla la finestra.
fn read_origin(data: &[u8]) -> Option<&str> {
    let is_clear = data.iter().all(u8::is_ascii_graphic);
    let is_right = !data.is_empty() && data.len() <= MAX_ORIGIN && is_clear;
    is_right.then(|| str::from_utf8(data).ok())?
}

/// Canale di chi ha chiesto una password, finché l'utente non decide.
#[derive(Debug)]
pub struct Pending(Channel);

impl Pending {
    /// Dice alla finestra per quale sito. Il canale è quello di `nova_display_client::Door::choose_password`.
    pub fn new(channel: Channel, origin: &str) -> Result<Self, CallError> {
        let origin = read_origin(origin.as_bytes()).ok_or(CallError::Argument)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind: ASK,
            data: origin.as_bytes(),
            ..Message::default()
        };
        channel.send(&mut message, NOW)?;
        Ok(Self(channel))
    }

    /// Da attendere insieme agli eventi della propria finestra.
    #[must_use]
    pub fn handle(&self) -> &Handle {
        &self.0.0
    }

    /// Che cosa ha deciso l'utente, se lo ha fatto: una voce, o niente se ha rinunciato.
    #[must_use]
    pub fn take(&self) -> Option<Option<Credentials>> {
        let mut data = Zeroizing::new([0; MAX_DATA]);
        match self.0.receive(&mut *data, NOW) {
            Err(CallError::TimedOut) => None,
            Ok(received) if (received.protocol, received.kind) == (PROTOCOL, GIVEN) => {
                Some(decode(&data[..received.length]))
            }
            _ => Some(None),
        }
    }
}

/// L'altra parte: la finestra con cui l'utente sceglie.
#[derive(Debug)]
pub struct Asker(Channel);

impl Asker {
    /// Attende di sapere per quale sito. `None` se il programma ha rinunciato o non segue il protocollo.
    #[must_use]
    pub fn new(channel: Channel) -> Option<(Self, String)> {
        let mut data = [0; MAX_ORIGIN];
        let received = channel.receive(&mut data, TIMEOUT).ok()?;
        if (received.protocol, received.kind) != (PROTOCOL, ASK) {
            return None;
        }
        let origin = read_origin(&data[..received.length])?.into();
        Some((Self(channel), origin))
    }

    /// Pronto quando il programma non aspetta più: è finito, o ha rinunciato.
    #[must_use]
    pub fn handle(&self) -> &Handle {
        &self.0.0
    }

    /// Vero se il programma non aspetta più.
    #[must_use]
    pub fn is_gone(&self) -> bool {
        // Dopo la richiesta un programma non dice altro.
        !matches!(self.0.receive(&mut [], NOW), Err(CallError::TimedOut))
    }

    /// Consegna la voce scelta. [`CallError::Argument`] se supera [`MAX_CREDENTIALS`].
    pub fn give(&self, user: &str, password: &str) -> Result<(), CallError> {
        let data = encode(user, password).ok_or(CallError::Argument)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind: GIVEN,
            data: &data,
            ..Message::default()
        };
        self.0.send(&mut message, NOW)
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
mod tests {
    use super::*;

    #[test]
    fn credentials_arrive_as_they_were() {
        for (user, password) in [
            ("", ""),
            ("mario@esempio.it", "perché no? 🔑"),
            ("", "solo"),
        ] {
            let read = decode(&encode(user, password).unwrap()).unwrap();
            assert_eq!((&**read.user, &**read.password), (user, password));
        }
        let long = "a".repeat(MAX_CREDENTIALS);
        assert_eq!(&**decode(&encode(&long, "").unwrap()).unwrap().user, &*long);
        assert!(encode(&long, "b").is_none());
    }

    #[test]
    fn anything_else_is_refused() {
        // Troppo corto, un nome più lungo del messaggio, un testo che non lo è, un carattere diviso in due.
        for data in [
            &[][..],
            &[1],
            &[2, 0, b'a'],
            &[1, 0, 0xFF],
            &[1, 0, 0xC3, 0xA8],
        ] {
            assert!(decode(data).is_none(), "{data:?}");
        }
    }

    #[test]
    fn an_origin_cannot_hide_anything() {
        assert!(read_origin(b"https://esempio.it").is_some());
        for text in ["", "https://a b", "https://a\nb", "https://bаnca.example"] {
            assert!(read_origin(text.as_bytes()).is_none(), "{text:?}");
        }
        assert!(read_origin(&[b'a'; MAX_ORIGIN + 1]).is_none());
    }

    #[test]
    fn credentials_never_reach_a_log() {
        let shown = alloc::format!("{:?}", decode(&encode("mario", "segreta").unwrap()));
        assert_eq!(shown, "Some(Credentials)");
    }
}
