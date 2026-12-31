//! La domanda sull'ora e la sua risposta: NTPv4, RFC 5905, con i campi della RFC 8915, cap. 5.

use std::time::Duration;

use aes_siv::aead::{Aead, KeyInit, Payload};
use aes_siv::{Aes128SivAead, Nonce};

use crate::Error;
use crate::agreement::{Agreement, Key};

/// Byte di una risposta, al massimo.
pub const MAX_PACKET: usize = 1472;
const HEADER: usize = 48;
/// Versione 4, domanda.
const QUESTION: u8 = 4 << 3 | 3;
const MODE_ANSWER: u8 = 4;
/// Il server non conosce l'ora.
const UNKNOWN: u8 = 3;
const MAX_STRATUM: u8 = 15;
const UNIQUE: u16 = 0x0104;
const COOKIE: u16 = 0x0204;
const AUTHENTICATOR: u16 = 0x0404;
/// Dove stanno, nell'intestazione, il ritorno della domanda, l'arrivo e la partenza della risposta.
const ORIGIN: usize = 24;
const RECEIVED: usize = 32;
const SENT: usize = 40;
const NONCE: usize = 16;
/// L'ora può essere sbagliata al massimo di metà del viaggio, più ciò che il server dice di sé.
const MAX_DELAY: i128 = 3 * SECOND;
const MAX_DISTANCE: u64 = 3 << 16;
/// Un secondo nell'unità dei calcoli: 2⁻³² secondi, come in un messaggio.
const SECOND: i128 = 1 << 32;
/// Secondi dal 1900 al 1970.
const EPOCH: i128 = 2_208_988_800;

/// Una domanda, che vale una volta sola.
pub struct Query {
    packet: Vec<u8>,
    unique: [u8; 32],
    origin: [u8; 8],
    incoming: Key,
}

/// Ciò che dice un server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Quanto manca all'ora del computer, in millisecondi. Negativo se è avanti.
    pub offset: i64,
    /// Quanto è durato il viaggio di andata e ritorno.
    pub delay: Duration,
}

fn field(kind: u16, body: &[u8]) -> Vec<u8> {
    let mut field = kind.to_be_bytes().to_vec();
    field.extend((4 + body.len().next_multiple_of(4) as u16).to_be_bytes());
    field.extend(body);
    field.resize(field.len().next_multiple_of(4), 0);
    field
}

/// Il nonce, il testo cifrato e le loro lunghezze.
fn seal(packet: &[u8], key: &Key, nonce: [u8; NONCE]) -> Result<Vec<u8>, Error> {
    let cipher = Aes128SivAead::new((&**key).into());
    let payload = Payload {
        msg: &[],
        aad: packet,
    };
    let sealed = cipher.encrypt(&Nonce::from(nonce), payload);
    let sealed = sealed.map_err(|_| Error::Server)?;
    let mut body = (NONCE as u16).to_be_bytes().to_vec();
    body.extend((sealed.len() as u16).to_be_bytes());
    body.extend(nonce);
    body.extend(sealed);
    Ok(field(AUTHENTICATOR, &body))
}

/// Vero se `packet` è stato scritto da chi ha la chiave. `body` è il campo che lo segue.
fn is_genuine(packet: &[u8], key: &Key, body: &[u8]) -> bool {
    let Some((&[a, b, c, d], rest)) = body.split_first_chunk() else {
        return false;
    };
    let nonce = usize::from(u16::from_be_bytes([a, b]));
    let sealed = usize::from(u16::from_be_bytes([c, d]));
    // Il nonce ha sempre questa lunghezza, con questo algoritmo.
    let Some((nonce, rest)) = rest.split_first_chunk().filter(|_| nonce == NONCE) else {
        return false;
    };
    let Some(msg) = rest.get(..sealed) else {
        return false;
    };
    let cipher = Aes128SivAead::new((&**key).into());
    let payload = Payload { msg, aad: packet };
    cipher.decrypt(&Nonce::from(*nonce), payload).is_ok()
}

fn number(packet: &[u8], start: usize) -> u64 {
    let bytes = packet[start..].first_chunk().copied();
    u64::from_be_bytes(bytes.unwrap_or_default())
}

/// Un'ora del server, dal 1970. Il messaggio dice solo il resto della divisione per 2³² secondi: quale sia lo dice l'ora
/// del computer, che può essere sbagliata al massimo di 68 anni.
fn instant(packet: &[u8], start: usize, near: i128) -> i128 {
    const ERA: i128 = SECOND << 32;
    let instant = i128::from(number(packet, start)) - EPOCH * SECOND;
    let eras = (near - instant + ERA / 2).div_euclid(ERA);
    instant + eras * ERA
}

fn units(time: Duration) -> i128 {
    time.as_nanos() as i128 * SECOND / 1_000_000_000
}

impl Query {
    /// `random` sono byte imprevedibili. Nulla del computer, nemmeno la sua ora, è nel messaggio.
    ///
    /// # Errors
    ///
    /// Non accade con gli algoritmi inclusi.
    pub fn new(agreement: Agreement, random: &[u8; 56]) -> Result<Self, Error> {
        let (mut unique, mut origin, mut nonce) = ([0; 32], [0; 8], [0; NONCE]);
        unique.copy_from_slice(&random[..32]);
        origin.copy_from_slice(&random[32..40]);
        nonce.copy_from_slice(&random[40..]);
        let mut packet = vec![0; HEADER];
        packet[0] = QUESTION;
        packet[SENT..].copy_from_slice(&origin);
        packet.extend(field(UNIQUE, &unique));
        packet.extend(field(COOKIE, &agreement.cookie));
        let seal = seal(&packet, &agreement.outgoing, nonce)?;
        packet.extend(seal);
        Ok(Self {
            packet,
            unique,
            origin,
            incoming: agreement.incoming,
        })
    }

    /// Il messaggio da inviare.
    #[must_use]
    pub fn packet(&self) -> &[u8] {
        &self.packet
    }

    /// Legge la risposta. `sent` è l'ora del computer, dal 1970, quando è partita la domanda; `elapsed` il tempo passato,
    /// che non deve dipendere da quell'ora.
    ///
    /// # Errors
    ///
    /// Con [`Error::Forged`] la risposta vera può ancora arrivare: conviene attenderla.
    pub fn read(&self, answer: &[u8], sent: Duration, elapsed: Duration) -> Result<Sample, Error> {
        self.check(answer)?;
        let [first, stratum, ..] = *answer else {
            return Err(Error::Server);
        };
        let distance = |start| {
            u64::from(u32::from_be_bytes([
                answer[start],
                answer[start + 1],
                answer[start + 2],
                answer[start + 3],
            ]))
        };
        if first >> 6 == UNKNOWN
            || first & 7 != MODE_ANSWER
            || !(1..=MAX_STRATUM).contains(&stratum)
            || distance(4) / 2 + distance(8) > MAX_DISTANCE
            || number(answer, SENT) == 0
        {
            return Err(Error::Server);
        }
        let asked = units(sent);
        let answered = asked + units(elapsed);
        let received = instant(answer, RECEIVED, asked);
        let left = instant(answer, SENT, asked);
        let delay = answered - asked - (left - received);
        if left < received || !(-SECOND / 1000..=MAX_DELAY).contains(&delay) {
            return Err(Error::Server);
        }
        let offset = (received - asked + left - answered) / 2;
        let nanoseconds = delay.max(0) * 1_000_000_000 / SECOND;
        Ok(Sample {
            offset: i64::try_from(offset * 1000 / SECOND).map_err(|_| Error::Server)?,
            delay: Duration::from_nanos(nanoseconds as u64),
        })
    }

    /// La risposta è a questa domanda, e l'ha scritta il server.
    fn check(&self, answer: &[u8]) -> Result<(), Error> {
        if answer.len() < HEADER || answer[ORIGIN..RECEIVED] != self.origin {
            return Err(Error::Forged);
        }
        let mut start = HEADER;
        let mut is_ours = false;
        while let Some(&[a, b, c, d]) = answer[start..].first_chunk() {
            let kind = u16::from_be_bytes([a, b]);
            let length = usize::from(u16::from_be_bytes([c, d]));
            let is_valid = length >= 4 && length.is_multiple_of(4);
            let body = answer.get(start + 4..start + length);
            let Some(body) = body.filter(|_| is_valid) else {
                return Err(Error::Forged);
            };
            match kind {
                UNIQUE => is_ours = body == self.unique,
                // Ciò che segue non è protetto, e non si legge.
                AUTHENTICATOR => {
                    let is_genuine = is_ours && is_genuine(&answer[..start], &self.incoming, body);
                    return is_genuine.then_some(()).ok_or(Error::Forged);
                }
                _ => {}
            }
            start += length;
        }
        Err(Error::Forged)
    }
}

#[cfg(test)]
mod tests {
    use zeroize::Zeroizing;

    use super::*;

    const NOW: Duration = Duration::from_secs(1_798_243_200);

    fn query() -> Query {
        let agreement = Agreement {
            outgoing: Zeroizing::new([1; 32]),
            incoming: Zeroizing::new([2; 32]),
            cookie: vec![3; 99],
            server: None,
            port: 123,
            certificate: None,
        };
        let mut random = [0; 56];
        for (index, byte) in random.iter_mut().enumerate() {
            *byte = index as u8;
        }
        Query::new(agreement, &random).unwrap()
    }

    fn stamp(time: Duration) -> [u8; 8] {
        ((units(time) + EPOCH * SECOND) as u64).to_be_bytes()
    }

    /// Una risposta corretta, che `change` può modificare prima che il server la firmi.
    fn answer(query: &Query, time: Duration, change: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut packet = vec![0; HEADER];
        packet[..2].copy_from_slice(&[4 << 3 | MODE_ANSWER, 1]);
        packet[ORIGIN..RECEIVED].copy_from_slice(&query.origin);
        packet[RECEIVED..SENT].copy_from_slice(&stamp(time));
        packet[SENT..].copy_from_slice(&stamp(time + Duration::from_millis(10)));
        packet.extend(field(UNIQUE, &query.unique));
        change(&mut packet);
        let seal = seal(&packet, &query.incoming, [9; NONCE]).unwrap();
        packet.extend(seal);
        packet
    }

    #[test]
    fn the_question_tells_nothing_about_the_computer() {
        let query = query();
        let packet = query.packet();
        assert_eq!(packet[0], 0x23);
        assert!(packet[1..SENT].iter().all(|byte| *byte == 0));
        assert_eq!(packet.len() % 4, 0);
        assert!(is_genuine(
            &packet[..packet.len() - 40],
            &Zeroizing::new([1; 32]),
            &packet[packet.len() - 36..]
        ));
    }

    #[test]
    fn a_genuine_answer_gives_the_offset() {
        let query = query();
        for seconds in [0, 1, 7200, 90_000_000] {
            let time = NOW + Duration::from_secs(seconds) + Duration::from_millis(45);
            let data = answer(&query, time, |_| {});
            let sample = query.read(&data, NOW, Duration::from_millis(100)).unwrap();
            assert!(
                (sample.offset - seconds as i64 * 1000).abs() <= 1,
                "{sample:?}"
            );
            assert!((89..=90).contains(&sample.delay.as_millis()));
        }
        // Un computer avanti, e uno a cavallo del 2036, quando i secondi ricominciano da zero.
        let behind = answer(&query, NOW - Duration::from_secs(60), |_| {});
        assert_eq!(query.read(&behind, NOW, Duration::ZERO), Err(Error::Server));
        let sample = query.read(&behind, NOW, Duration::from_millis(10)).unwrap();
        assert!((sample.offset + 60_000).abs() <= 1);
        let wrap = Duration::from_secs(2_085_978_496);
        let after = answer(&query, wrap + Duration::from_secs(5), |_| {});
        let before = wrap - Duration::from_secs(5);
        let sample = query
            .read(&after, before, Duration::from_millis(10))
            .unwrap();
        assert!((sample.offset - 10_000).abs() <= 1, "{sample:?}");
    }

    #[test]
    fn a_changed_answer_is_recognised() {
        let query = query();
        let good = answer(&query, NOW, |_| {});
        let elapsed = Duration::from_millis(20);
        for index in 0..good.len() {
            let mut wrong = good.clone();
            wrong[index] ^= 1;
            assert!(query.read(&wrong, NOW, elapsed).is_err(), "{index}");
            assert!(query.read(&good[..index], NOW, elapsed).is_err());
        }
        // Senza firma, o con quella di un'altra domanda.
        let other = answer(&query, NOW, |packet| packet[HEADER + 4] ^= 1);
        assert_eq!(query.read(&other, NOW, elapsed), Err(Error::Forged));
        assert!(query.read(&good, NOW, elapsed).is_ok());
    }

    #[test]
    fn a_server_that_does_not_know_the_time_is_refused() {
        let query = query();
        let elapsed = Duration::from_millis(20);
        let changes: [fn(&mut Vec<u8>); 6] = [
            |packet| packet[0] |= UNKNOWN << 6,
            |packet| packet[0] = 4 << 3 | 3,
            |packet| packet[1] = 0,
            |packet| packet[1] = 16,
            |packet| packet[9] = 4,
            |packet| packet[SENT..HEADER].fill(0),
        ];
        for change in changes {
            let data = answer(&query, NOW, change);
            assert_eq!(query.read(&data, NOW, elapsed), Err(Error::Server));
        }
        // Una risposta trattenuta troppo a lungo potrebbe spostare l'ora.
        let data = answer(&query, NOW, |_| {});
        let late = Duration::from_secs(4);
        assert_eq!(query.read(&data, NOW, late), Err(Error::Server));
    }
}
