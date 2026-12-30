//! Domande e risposte, RFC 1035. Le interpreta `smoltcp`, come quelle in chiaro del servizio di rete.

use std::net::IpAddr;

use smoltcp::wire::{
    DnsFlags, DnsPacket, DnsQueryType, DnsQuestion, DnsRcode, DnsRecord, DnsRecordData,
};

use crate::Error;

const HEADER: usize = 12;
const MAX_LABEL: usize = 63;
/// Byte di un nome come viaggia, con le lunghezze.
const MAX_NAME: usize = 255;
/// Ogni domanda cifrata è lunga così o un multiplo, perché la lunghezza non riveli il nome: RFC 8467, cap. 4.1.
const BLOCK: usize = 128;
/// Nome vuoto, tipo OPT, 4096 byte accettati, nessuna opzione estesa: RFC 6891. Segue la lunghezza dei dati.
const OPTIONS: [u8; 9] = [0, 0, 41, 0x10, 0, 0, 0, 0, 0];
/// L'opzione di riempimento della RFC 7830. Seguono la lunghezza e gli zeri.
const PADDING: [u8; 2] = [0, 12];

/// Tipo dei record HTTPS, RFC 9460, e nome della voce con le chiavi.
const HTTPS: u16 = 65;
const KEYS: u16 = 5;
/// Voci che chi pubblica può dichiarare indispensabili, e che si conoscono: elenco delle indispensabili, protocolli, nessun
/// protocollo di riserva, porta, chiavi e indirizzi. La porta conta solo se è quella dei siti.
const MANDATORY: u16 = 0;
const PORT: u16 = 3;
const LAST_KNOWN: u16 = 6;
const SITES: [u8; 2] = 443_u16.to_be_bytes();

/// Che cosa chiedere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    V4,
    V6,
    /// Ciò che un sito pubblica su come collegarsi, con le chiavi per nasconderne il nome.
    Site,
}

impl Kind {
    fn code(self) -> DnsQueryType {
        match self {
            Self::V4 => DnsQueryType::A,
            Self::V6 => DnsQueryType::Aaaa,
            Self::Site => DnsQueryType::Unknown(HTTPS),
        }
    }
}

/// Il nome come viaggia: ogni parte preceduta dalla sua lunghezza. `None` se non è valido.
fn encode(name: &str) -> Option<Vec<u8>> {
    let mut encoded = Vec::new();
    for label in name.strip_suffix('.').unwrap_or(name).split('.') {
        if label.is_empty() || label.len() > MAX_LABEL {
            return None;
        }
        encoded.push(label.len() as u8);
        encoded.extend_from_slice(label.as_bytes());
    }
    encoded.push(0);
    (encoded.len() <= MAX_NAME).then_some(encoded)
}

/// Il messaggio di una domanda, senza la lunghezza che lo precede. `None` se il nome non è valido.
#[must_use]
pub fn question(id: u16, name: &str, kind: Kind) -> Option<Vec<u8>> {
    let name = encode(name)?;
    let question = DnsQuestion {
        name: &name,
        type_: kind.code(),
    };
    let mut message = vec![0; HEADER + question.buffer_len()];
    question.emit(&mut message[HEADER..]);
    let mut packet = DnsPacket::new_unchecked(&mut message);
    packet.set_transaction_id(id);
    packet.set_flags(DnsFlags::RECURSION_DESIRED);
    packet.set_question_count(1);
    packet.set_additional_record_count(1);
    let fixed = message.len() + OPTIONS.len() + 2 + PADDING.len() + 2;
    let padding = fixed.next_multiple_of(BLOCK) - fixed;
    message.extend(OPTIONS);
    message.extend((PADDING.len() as u16 + 2 + padding as u16).to_be_bytes());
    message.extend(PADDING);
    message.extend((padding as u16).to_be_bytes());
    message.resize(message.len() + padding, 0);
    Some(message)
}

/// Indirizzi in una risposta. `None` se riguarda un'altra domanda.
pub(crate) fn read(
    answer: &[u8],
    question: &[u8],
    kind: Kind,
) -> Result<Option<Vec<IpAddr>>, Error> {
    let records = records(answer, question)?;
    Ok(records.map(|records| {
        // Il server ha già seguito i nomi che ne indicano altri, e ci si fida di lui: contano solo gli indirizzi.
        let addresses = records.into_iter().filter_map(|record| match record.data {
            DnsRecordData::A(address) if kind == Kind::V4 => Some(IpAddr::V4(address)),
            DnsRecordData::Aaaa(address) if kind == Kind::V6 => Some(IpAddr::V6(address)),
            _ => None,
        });
        // Chi gestisce un nome non deve poter indirizzare i programmi verso questo stesso computer.
        let addresses = addresses.filter(|address| {
            let address = address.to_canonical();
            !address.is_loopback() && !address.is_unspecified()
        });
        addresses.collect()
    }))
}

/// Le chiavi in una risposta alla domanda [`Kind::Site`], vuote se il sito non ne pubblica. `None` se riguarda un'altra
/// domanda.
pub(crate) fn read_keys(answer: &[u8], question: &[u8]) -> Result<Option<Vec<u8>>, Error> {
    let Some(records) = records(answer, question)? else {
        return Ok(None);
    };
    let mut best: Option<(u16, &[u8])> = None;
    for record in records {
        let DnsRecordData::Other(DnsQueryType::Unknown(HTTPS), data) = record.data else {
            continue;
        };
        let (priority, keys) = read_site(data).ok_or(Error::Server)?;
        if let Some(keys) = keys
            && best.is_none_or(|(other, _)| priority < other)
        {
            best = Some((priority, keys));
        }
    }
    Ok(Some(best.map_or_else(Vec::new, |(_, keys)| keys.into())))
}

fn split_number(data: &[u8]) -> Option<(u16, &[u8])> {
    let (number, rest) = data.split_first_chunk()?;
    Some((u16::from_be_bytes(*number), rest))
}

/// Precedenza di un record HTTPS e chiavi che contiene. Senza chiavi se rimanda a un altro nome, o se chiede ciò che non si
/// sa fare. `None` se è scritto male.
fn read_site(data: &[u8]) -> Option<(u16, Option<&[u8]>)> {
    let (priority, mut rest) = split_number(data)?;
    // Il nome a cui rimanda: vuoto se è lo stesso.
    let is_same = rest.first()? == &0;
    loop {
        let (length, next) = rest.split_first()?;
        rest = next.get(usize::from(*length)..)?;
        if *length == 0 {
            break;
        }
    }
    let mut keys = None;
    let mut is_usable = is_same && priority > 0;
    let mut last = None;
    while !rest.is_empty() {
        let (name, next) = split_number(rest)?;
        let (length, next) = split_number(next)?;
        let (value, next) = next.split_at_checked(length.into())?;
        rest = next;
        // In ordine, senza ripetizioni: RFC 9460, cap. 2.2.
        if last.is_some_and(|last| name <= last) {
            return None;
        }
        last = Some(name);
        match name {
            MANDATORY => {
                let (needed, []) = value.as_chunks::<2>() else {
                    return None;
                };
                let mut needed = needed.iter().map(|name| u16::from_be_bytes(*name));
                is_usable &= needed.all(|name| name <= LAST_KNOWN);
            }
            PORT => is_usable &= value == SITES,
            KEYS => keys = Some(value),
            _ => {}
        }
    }
    Some((priority, keys.filter(|_| is_usable)))
}

/// Ciò che contiene una risposta. `None` se riguarda un'altra domanda.
fn records<'a>(answer: &'a [u8], question: &[u8]) -> Result<Option<Vec<DnsRecord<'a>>>, Error> {
    let broken = |_| Error::Server;
    let packet = DnsPacket::new_checked(answer).map_err(broken)?;
    let asked = DnsPacket::new_checked(question).map_err(broken)?;
    if !packet.flags().contains(DnsFlags::RESPONSE) || packet.question_count() != 1 {
        return Err(Error::Server);
    }
    let (mut rest, repeated) =
        DnsQuestion::parse(answer.get(HEADER..).ok_or(Error::Server)?).map_err(broken)?;
    let (_, original) = DnsQuestion::parse(asked.payload()).map_err(broken)?;
    if packet.transaction_id() != asked.transaction_id()
        || repeated.type_ != original.type_
        || !repeated.name.eq_ignore_ascii_case(original.name)
    {
        return Ok(None);
    }
    match packet.rcode() {
        DnsRcode::NoError => {}
        DnsRcode::NXDomain => return Ok(Some(Vec::new())),
        _ => return Err(Error::Server),
    }
    let mut found = Vec::new();
    for _ in 0..packet.answer_record_count() {
        let (next, record) = DnsRecord::parse(rest).map_err(broken)?;
        found.push(record);
        rest = next;
    }
    Ok(Some(found))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La domanda dell'esempio nella RFC 1035, cap. 4.1.2, con il riempimento.
    #[test]
    fn a_question_does_not_reveal_the_length_of_the_name() {
        let message = question(0x1234, "f.isi.arpa", Kind::V4).unwrap();
        assert_eq!(message.len(), BLOCK);
        assert_eq!(
            message[..HEADER],
            [0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 1]
        );
        assert_eq!(
            &message[HEADER..][..16],
            b"\x01f\x03isi\x04arpa\0\0\x01\0\x01"
        );
        for name in ["a.it", "un-nome-molto-piu-lungo.sottodominio.esempio.it"] {
            assert_eq!(question(1, name, Kind::V6).unwrap().len(), BLOCK, "{name}");
        }
        let long = "a".repeat(MAX_LABEL);
        let longest = [&*long, &*long, &*long, &long[..61]].join(".");
        assert_eq!(question(1, &longest, Kind::V4).unwrap().len() % BLOCK, 0);
        for wrong in [
            "",
            ".",
            "a..it",
            &format!("{longest}a"),
            &format!("{long}a.it"),
        ] {
            assert_eq!(question(1, wrong, Kind::V4), None, "{wrong}");
        }
    }

    /// Un record HTTPS: precedenza, nome a cui rimanda e voci.
    fn site(priority: u16, target: &[u8], values: &[(u16, &[u8])]) -> Vec<u8> {
        let mut record = priority.to_be_bytes().to_vec();
        record.extend_from_slice(target);
        for (name, value) in values {
            record.extend(name.to_be_bytes());
            record.extend((value.len() as u16).to_be_bytes());
            record.extend_from_slice(value);
        }
        record
    }

    #[test]
    fn keys_are_read_only_if_the_site_can_be_used() {
        const SELF: &[u8] = &[0];
        let asked = question(9, "sito.prova", Kind::Site).unwrap();
        let read = |records: &[Vec<u8>]| {
            let records: Vec<_> = records
                .iter()
                .map(|data| (&[0xc0, 12][..], HTTPS as u8, &**data))
                .collect();
            read_keys(&answer(&asked, 0, &records), &asked)
        };
        let keys = |keys: &[u8]| Ok(Some(keys.to_vec()));
        assert_eq!(read(&[]), keys(&[]));
        let good = site(2, SELF, &[(1, b"\x02h2"), (KEYS, b"chiavi")]);
        assert_eq!(read(std::slice::from_ref(&good)), keys(b"chiavi"));
        // Conta la precedenza più bassa tra i record con le chiavi.
        let first = site(1, SELF, &[(KEYS, b"prime")]);
        let without = site(1, SELF, &[(1, b"\x02h2")]);
        assert_eq!(read(&[good.clone(), first]), keys(b"prime"));
        assert_eq!(read(&[without, good.clone()]), keys(b"chiavi"));
        for unusable in [
            // Rimanda ad altri nomi.
            site(0, b"\x04sito\0", &[]),
            site(1, b"\x04sito\0", &[(KEYS, b"chiavi")]),
            // Richiede ciò che non si conosce, o un'altra porta.
            site(1, SELF, &[(0, &[0, 9]), (KEYS, b"chiavi"), (9, b"")]),
            site(1, SELF, &[(PORT, &[0x20, 0xfb]), (KEYS, b"chiavi")]),
        ] {
            assert_eq!(read(&[unusable]), keys(&[]));
        }
        let usable = site(1, SELF, &[(0, &[0, 5]), (PORT, &SITES), (KEYS, b"chiavi")]);
        assert_eq!(read(&[usable]), keys(b"chiavi"));
        for wrong in [
            site(1, SELF, &[(KEYS, b"a"), (KEYS, b"b")]),
            site(1, SELF, &[(KEYS, b"a"), (1, b"")]),
            site(1, SELF, &[(0, &[0])]),
            site(1, b"\x09sito", &[]),
        ] {
            assert_eq!(read(&[wrong]), Err(Error::Server));
        }
        for length in 0..good.len() {
            // Tagliata tra due voci è un altro record, valido e senza chiavi.
            let is_shorter = length == 3 || length == 10;
            let expected = if is_shorter {
                keys(&[])
            } else {
                Err(Error::Server)
            };
            assert_eq!(read(&[good[..length].to_vec()]), expected, "{length}");
        }
        let refused = answer(&asked, 2, &[]);
        assert_eq!(read_keys(&refused, &asked), Err(Error::Server));
        assert_eq!(read_keys(&answer(&asked, 3, &[]), &asked), keys(&[]));
    }

    fn answer(question: &[u8], result: u8, records: &[(&[u8], u8, &[u8])]) -> Vec<u8> {
        let end = HEADER
            + question[HEADER..]
                .iter()
                .position(|byte| *byte == 0)
                .unwrap()
            + 5;
        let mut answer = question[..end].to_vec();
        answer[2..4].copy_from_slice(&[0x81, 0x80 | result]);
        answer[6..12].copy_from_slice(&[0, records.len() as u8, 0, 0, 0, 0]);
        for (name, kind, data) in records {
            answer.extend_from_slice(name);
            answer.extend([0, *kind, 0, 1, 0, 0, 0, 60, 0, data.len() as u8]);
            answer.extend_from_slice(data);
        }
        answer
    }

    #[test]
    fn answers_are_read_and_checked() {
        const NAME: &[u8] = &[0xc0, 12];
        let asked = question(7, "Sito.prova", Kind::V4).unwrap();
        let address = IpAddr::from([192, 0, 2, 1]);
        let good = answer(
            &asked,
            0,
            &[
                (NAME, 5, b"\x04altro\0"),
                (NAME, 1, &[192, 0, 2, 1]),
                (NAME, 1, &[127, 0, 0, 1]),
            ],
        );
        assert_eq!(read(&good, &asked, Kind::V4), Ok(Some(vec![address])));
        // Una risposta tagliata non dà mai indirizzi inventati, e non ferma il programma.
        for length in 0..good.len() {
            assert_eq!(
                read(&good[..length], &asked, Kind::V4),
                Err(Error::Server),
                "{length}"
            );
        }
        assert_eq!(
            read(&answer(&asked, 3, &[]), &asked, Kind::V4),
            Ok(Some(Vec::new()))
        );
        assert_eq!(
            read(&answer(&asked, 2, &[]), &asked, Kind::V4),
            Err(Error::Server)
        );
        assert_eq!(read(&asked, &asked, Kind::V4), Err(Error::Server));
        for other in [
            question(8, "sito.prova", Kind::V4),
            question(7, "sito.provb", Kind::V4),
            question(7, "sito.prova", Kind::V6),
        ] {
            assert_eq!(read(&good, &other.unwrap(), Kind::V4), Ok(None));
        }
    }
}
