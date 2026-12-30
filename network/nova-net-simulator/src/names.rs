//! Traduzione dei nomi, nel formato della RFC 1035. Ogni altro nome indica il router.

use std::net::{Ipv4Addr, Ipv6Addr};

use crate::ROUTER_V6;

/// Nome con più indirizzi, [`ADDRESSES`] e [`ADDRESSES_V6`].
pub const MANY: &str = "molti.prova";
/// Nome che ne indica un altro, quello del router.
pub const ALIAS: &str = "alias.prova";
/// Nome che non esiste.
pub const MISSING: &str = "nessuno.prova";
/// Nome a cui il router non risponde.
pub const SILENT: &str = "muto.prova";
/// Nome del router, con il solo indirizzo IPv6.
pub const ONLY_V6: &str = "sei.prova";
/// Nome del router. Alla domanda sull'indirizzo IPv6 non risponde nessuno.
pub const SILENT_V6: &str = "quattro.prova";
pub const ADDRESSES: [Ipv4Addr; 3] = [
    Ipv4Addr::new(192, 0, 2, 1),
    Ipv4Addr::new(192, 0, 2, 2),
    Ipv4Addr::new(192, 0, 2, 3),
];

pub const ADDRESSES_V6: [Ipv6Addr; 2] = [
    Ipv6Addr::new(0x2001, 0xdb8, 0, 2, 0, 0, 0, 1),
    Ipv6Addr::new(0x2001, 0xdb8, 0, 2, 0, 0, 0, 2),
];

const HEADER: usize = 12;
/// Riferimento al nome della domanda, che segue l'intestazione.
const QUESTION_NAME: [u8; 2] = [0xc0, HEADER as u8];
const A: u16 = 1;
const CNAME: u16 = 5;
const AAAA: u16 = 28;
/// Come collegarsi a un sito, con le chiavi per nasconderne il nome: RFC 9460.
const HTTPS: u16 = 65;
const KEYS: u16 = 5;

/// Porta TCP per chi chiede i nomi con una connessione cifrata: RFC 7858.
pub const ENCRYPTED: u16 = 853;
/// Nome di quel protocollo dentro TLS.
pub const PROTOCOL: &str = "dot";

/// Il nome chiesto, in minuscolo, e ciò che lo segue.
fn read_name(question: &[u8]) -> Option<(String, &[u8])> {
    let mut name = String::new();
    let mut rest = question.get(HEADER..)?;
    loop {
        let (length, next) = rest.split_first()?;
        let label = next.get(..usize::from(*length))?;
        rest = &next[label.len()..];
        if label.is_empty() {
            return Some((name.to_lowercase(), rest));
        }
        if !name.is_empty() {
            name.push('.');
        }
        name.push_str(std::str::from_utf8(label).ok()?);
    }
}

/// Il nome chiesto, per ricordarlo.
pub(crate) fn asked(question: &[u8]) -> String {
    read_name(question).map_or_else(|| "illeggibile".into(), |(name, _)| name)
}

/// Come la risposta in chiaro, preceduta dalla lunghezza. Vuota se il router tace.
///
/// Anche la lunghezza della domanda non deve dire nulla: si accettano solo multipli di 128 byte, come vuole la RFC 8467.
///
/// # Panics
///
/// La domanda non è una sola, intera e riempita. Una senza lunghezza resta senza risposta.
#[must_use]
pub fn answer_encrypted(message: &[u8], router: Ipv4Addr) -> Vec<u8> {
    answer_encrypted_with(message, router, |_| None)
}

/// Come [`answer_encrypted`], con lo stesso `find` di [`answer`].
pub(crate) fn answer_encrypted_with(
    message: &[u8],
    router: Ipv4Addr,
    find: impl FnOnce(&str) -> Option<Option<Ipv4Addr>>,
) -> Vec<u8> {
    let Some((length, question)) = message.split_first_chunk() else {
        return Vec::new();
    };
    assert_eq!(usize::from(u16::from_be_bytes(*length)), question.len());
    assert_eq!(question.len() % 128, 0, "la lunghezza rivela il nome");
    let answer = answer(question, router, find).unwrap_or_default();
    if answer.is_empty() {
        return answer;
    }
    [&(answer.len() as u16).to_be_bytes(), &*answer].concat()
}

/// Risposta a una domanda. `None` se non bisogna rispondere. `find` può dare a un nome un indirizzo IPv4 diverso,
/// o dire che non esiste.
pub(crate) fn answer(
    question: &[u8],
    router: Ipv4Addr,
    find: impl FnOnce(&str) -> Option<Option<Ipv4Addr>>,
) -> Option<Vec<u8>> {
    let (name, rest) = read_name(question)?;
    // Tipo e classe concludono la domanda.
    let end = question.len() - rest.len() + 4;
    let question = question.get(..end)?;
    let kind = u16::from_be_bytes([rest[0], rest[1]]);
    if name == SILENT || name == SILENT_V6 && kind == AAAA {
        return None;
    }

    let mut records = Vec::new();
    let mut count = 0_u16;
    let mut add = |name: &[u8], kind: u16, data: &[u8]| {
        count += 1;
        records.extend_from_slice(name);
        records.extend_from_slice(&kind.to_be_bytes());
        // Classe Internet, valida per 60 secondi.
        records.extend_from_slice(&[0, 1, 0, 0, 0, 60]);
        records.extend_from_slice(&(data.len() as u16).to_be_bytes());
        records.extend_from_slice(data);
    };
    let (many, own): (Vec<Vec<u8>>, Vec<u8>) = if kind == AAAA {
        let many = ADDRESSES_V6.map(|address| address.octets().to_vec());
        (many.into(), ROUTER_V6.octets().into())
    } else {
        let many = ADDRESSES.map(|address| address.octets().to_vec());
        (many.into(), router.octets().into())
    };
    let mut is_missing = name == MISSING;
    match &*name {
        MISSING => {}
        ONLY_V6 if kind == A => {}
        name if kind == HTTPS => {
            if let Some(keys) = crate::sites::keys(name) {
                // Precedenza 1, lo stesso nome, una sola voce.
                let length = (keys.len() as u16).to_be_bytes();
                let head = [0, 1, 0, 0, KEYS as u8, length[0], length[1]];
                add(&QUESTION_NAME, kind, &[&head[..], &keys].concat());
            }
        }
        name if let Some(address) = find(name) => {
            is_missing = address.is_none();
            if let Some(address) = address
                && kind == A
            {
                add(&QUESTION_NAME, kind, &address.octets());
            }
        }
        MANY => {
            for address in many {
                add(&QUESTION_NAME, kind, &address);
            }
        }
        ALIAS => {
            let other = b"\x06router\x05prova\0";
            add(&QUESTION_NAME, CNAME, other);
            add(other, kind, &own);
        }
        _ => add(&QUESTION_NAME, kind, &own),
    }
    let mut answer = question.to_vec();
    // Risposta, con ricerca completa; 3 indica un nome che non esiste.
    let result = if is_missing { 3 } else { 0 };
    answer[2..4].copy_from_slice(&[0x81, 0x80 | result]);
    answer[6..8].copy_from_slice(&count.to_be_bytes());
    answer[8..HEADER].fill(0);
    answer.append(&mut records);
    Some(answer)
}
