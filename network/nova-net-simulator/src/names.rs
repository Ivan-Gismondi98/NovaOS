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

/// Risposta a una domanda. `None` se non bisogna rispondere. `find` può dare a un nome un indirizzo IPv4 diverso,
/// o dire che non esiste.
pub(crate) fn answer(
    question: &[u8],
    router: Ipv4Addr,
    find: impl FnOnce(&str) -> Option<Option<Ipv4Addr>>,
) -> Option<Vec<u8>> {
    let mut name = String::new();
    let mut rest = question.get(HEADER..)?;
    loop {
        let (length, next) = rest.split_first()?;
        let label = next.get(..usize::from(*length))?;
        rest = &next[label.len()..];
        if label.is_empty() {
            break;
        }
        if !name.is_empty() {
            name.push('.');
        }
        name.push_str(std::str::from_utf8(label).ok()?);
    }
    // Tipo e classe concludono la domanda.
    let end = question.len() - rest.len() + 4;
    let question = question.get(..end)?;
    let name = name.to_lowercase();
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
