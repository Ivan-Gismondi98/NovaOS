//! Domande e risposte per tradurre i nomi, nel formato della RFC 1035.
//!
//! Le librerie C inviano da sé le domande a un traduttore. Qui il traduttore è il servizio di rete di NOVA OS, che
//! ha un protocollo proprio: queste funzioni leggono la domanda e scrivono la risposta.

use alloc::string::String;
use alloc::vec::Vec;
use core::net::IpAddr;

const HEADER: usize = 12;
/// Byte di un nome, e di ognuna delle sue parti.
const MAX_NAME: usize = 253;
const MAX_LABEL: usize = 63;

const INTERNET: u16 = 1;
const ADDRESS: u16 = 1;
const ADDRESS_V6: u16 = 28;

/// Domanda di un programma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub name: String,
    /// Il programma vuole indirizzi, IPv6 o IPv4. `None` per ogni altra informazione, che qui manca.
    pub is_ipv6: Option<bool>,
    /// Intestazione e domanda, da ripetere nella risposta.
    start: Vec<u8>,
}

/// Esito diverso da un elenco di indirizzi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Failure {
    /// Il traduttore non può rispondere ora.
    Unavailable = 2,
    /// Il nome non esiste.
    NotFound = 3,
}

impl Question {
    /// `None` se il messaggio non è una sola domanda ben formata.
    #[must_use]
    pub fn read(message: &[u8]) -> Option<Self> {
        let header = message.first_chunk::<HEADER>()?;
        /// Risposta, operazione diversa da una domanda.
        const NOT_A_QUESTION: u8 = 0xf8;
        if header[2] & NOT_A_QUESTION != 0 || header[4..6] != [0, 1] {
            return None;
        }
        let mut name = String::new();
        let mut position = HEADER;
        loop {
            let length = usize::from(*message.get(position)?);
            position += 1;
            if length == 0 {
                break;
            }
            // Un valore più alto rimanda a un nome precedente, che in una domanda non può esserci.
            if length > MAX_LABEL {
                return None;
            }
            let label = message.get(position..position + length)?;
            position += length;
            if !name.is_empty() {
                name.push('.');
            }
            name.push_str(str::from_utf8(label).ok()?);
            if name.len() > MAX_NAME {
                return None;
            }
        }
        let &[kind_high, kind_low, class_high, class_low] =
            message.get(position..)?.first_chunk()?;
        let class = u16::from_be_bytes([class_high, class_low]);
        let is_ipv6 = match u16::from_be_bytes([kind_high, kind_low]) {
            ADDRESS if class == INTERNET => Some(false),
            ADDRESS_V6 if class == INTERNET => Some(true),
            _ => None,
        };
        Some(Self {
            name,
            is_ipv6,
            start: message[..position + 4].to_vec(),
        })
    }

    /// Risposta con gli indirizzi del tipo richiesto, anche nessuno.
    #[must_use]
    pub fn answer(&self, addresses: Result<&[IpAddr], Failure>) -> Vec<u8> {
        /// Rimando al nome della domanda, subito dopo l'intestazione.
        const SAME_NAME: [u8; 2] = [0xc0, HEADER as u8];
        /// Validità in secondi: il servizio di rete ricorda da sé ciò che serve.
        const DURATION: u32 = 5;
        let mut answer = self.start.clone();
        // È una risposta, anche per chi chiede la ricerca completa.
        answer[2] |= 0x80;
        answer[3] = 0x80 | addresses.err().map_or(0, |failure| failure as u8);
        answer[6..HEADER].fill(0);
        let mut count = 0_u16;
        for address in addresses.unwrap_or_default() {
            let (octets, kind): (&[u8], _) = match address {
                IpAddr::V4(ip) if self.is_ipv6 == Some(false) => (&ip.octets(), ADDRESS),
                IpAddr::V6(ip) if self.is_ipv6 == Some(true) => (&ip.octets(), ADDRESS_V6),
                _ => continue,
            };
            answer.extend(SAME_NAME);
            answer.extend(kind.to_be_bytes());
            answer.extend(INTERNET.to_be_bytes());
            answer.extend(DURATION.to_be_bytes());
            answer.extend((octets.len() as u16).to_be_bytes());
            answer.extend_from_slice(octets);
            count += 1;
        }
        answer[6..8].copy_from_slice(&count.to_be_bytes());
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUESTION: &[u8] =
        b"\x12\x34\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\x07esempio\x02it\x00\x00\x01\x00\x01";

    #[test]
    fn questions_become_answers() {
        // Alcuni programmi aggiungono altro in fondo.
        let question = Question::read(&[QUESTION, b"resto"].concat()).unwrap();
        assert_eq!(question.name, "esempio.it");
        assert_eq!(question.is_ipv6, Some(false));
        let addresses = ["192.0.2.1", "2001:db8::1", "192.0.2.2"].map(|ip| ip.parse().unwrap());
        let answer = question.answer(Ok(&addresses));
        assert_eq!(answer[..8], [0x12, 0x34, 0x81, 0x80, 0, 1, 0, 2]);
        assert_eq!(answer[12..QUESTION.len()], QUESTION[12..]);
        assert_eq!(
            answer[QUESTION.len()..][..16],
            [0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 5, 0, 4, 192, 0, 2, 1]
        );
        assert_eq!(answer.len(), QUESTION.len() + 32);
        let answer = question.answer(Err(Failure::NotFound));
        assert_eq!((answer[3], answer.len()), (0x83, QUESTION.len()));
    }

    #[test]
    fn malformed_questions_are_refused() {
        for length in 0..QUESTION.len() {
            assert_eq!(Question::read(&QUESTION[..length]), None);
        }
        for (index, value) in [(2, 0x81), (5, 2), (12, 0xc0), (13, 0xff)] {
            let mut message = QUESTION.to_vec();
            message[index] = value;
            assert_eq!(Question::read(&message), None);
        }
        let mut other = QUESTION.to_vec();
        other[24] = 0;
        other[25] = 15;
        assert_eq!(Question::read(&other).unwrap().is_ipv6, None);

        let mut long = QUESTION[..12].to_vec();
        for _ in 0..5 {
            long.push(63);
            long.extend([b'a'; 63]);
        }
        long.extend([0, 0, 1, 0, 1]);
        assert_eq!(Question::read(&long), None);
    }
}
