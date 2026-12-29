//! Messaggi tra il servizio di rete e quello che traduce i nomi con un server cifrato.
//!
//! Passano da un canale proprio, chiesto con [`crate::Request::Names`]. Il servizio di rete vi scrive gli [`Order`], l'altro
//! risponde con gli [`Answer`].

use core::net::IpAddr;

use crate::{Addresses, MAX_LENGTH, MAX_NAME, decode_ip, encode_ip};

/// L'unico servizio che può tradurre i nomi al posto di quello di rete.
pub const TRANSLATOR: &str = "nomi-cifrati";
/// Indirizzi in una risposta: uno in meno di [`Addresses::MAX`], perché c'è anche il numero della domanda.
pub const MAX_ADDRESSES: usize = Addresses::MAX - 1;

const USE: u32 = 1;
const ASK: u32 = 2;
const ADDRESSES: u32 = 3;
const STATE: u32 = 4;

/// Come va la traduzione dei nomi.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    /// La fa il server indicato dalla rete, in chiaro.
    #[default]
    Plain = 0,
    /// Cifrata: il server non ha ancora risposto.
    Waiting = 1,
    /// Cifrata: il server ha dimostrato di essere quello scelto.
    Ready = 2,
    /// Non risponde.
    Unreachable = 3,
    /// Non dimostra di essere quello scelto.
    Certificate = 4,
    /// Il certificato non vale alla data del computer.
    Date = 5,
    /// Non segue il protocollo.
    Server = 6,
}

impl State {
    #[must_use]
    pub fn decode(byte: u8) -> Option<Self> {
        let all = [
            Self::Plain,
            Self::Waiting,
            Self::Ready,
            Self::Unreachable,
            Self::Certificate,
            Self::Date,
            Self::Server,
        ];
        all.into_iter().find(|state| *state as u8 == byte)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order<'a> {
    /// Il server scelto e il nome del suo certificato. `None` se nessuno: non se ne contatta uno.
    Use(Option<(IpAddr, &'a str)>),
    /// Numero di una domanda, e nome da tradurre.
    Ask(u16, &'a str),
}

impl<'a> Order<'a> {
    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        match kind {
            USE if data.is_empty() => Some(Self::Use(None)),
            USE => {
                let (address, name) = data.split_first_chunk::<16>()?;
                let name = str::from_utf8(name).ok()?;
                (!name.is_empty()).then_some(Self::Use(Some((decode_ip(*address), name))))
            }
            ASK => {
                let (id, name) = data.split_first_chunk::<2>()?;
                let name = str::from_utf8(name).ok()?;
                (!name.is_empty()).then_some(Self::Ask(u16::from_le_bytes(*id), name))
            }
            _ => None,
        }
    }

    /// Tipo e lunghezza del messaggio. `None` se un nome non ci sta.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> Option<(u32, usize)> {
        let mut write = |head: &[u8], name: &str| {
            let end = head.len() + name.len();
            buffer.get_mut(..head.len())?.copy_from_slice(head);
            buffer
                .get_mut(head.len()..end)?
                .copy_from_slice(name.as_bytes());
            Some(end)
        };
        Some(match self {
            Self::Use(None) => (USE, 0),
            Self::Use(Some((address, name))) => (USE, write(&encode_ip(*address), name)?),
            Self::Ask(id, name) => (ASK, write(&id.to_le_bytes(), name)?),
        })
    }
}

const _: () = assert!(2 + MAX_NAME <= MAX_LENGTH && 2 + 16 * MAX_ADDRESSES <= MAX_LENGTH);

#[expect(
    clippy::large_enum_variant,
    reason = "vive solo il tempo di essere scritta o letta"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Numero della domanda e indirizzi del nome. `None` se non ne ha, o se il server non ha risposto.
    Addresses(u16, Option<Addresses>),
    State(State),
}

impl Answer {
    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (ADDRESSES, &[low, high, ref addresses @ ..]) => {
                let id = u16::from_le_bytes([low, high]);
                let addresses = if addresses.is_empty() {
                    None
                } else {
                    Some(Addresses::decode(addresses)?)
                };
                Some(Self::Addresses(id, addresses))
            }
            (STATE, &[state]) => State::decode(state).map(Self::State),
            _ => None,
        }
    }

    /// Tipo e lunghezza del messaggio. Contano i primi [`MAX_ADDRESSES`] indirizzi.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        match self {
            Self::Addresses(id, addresses) => {
                buffer[..2].copy_from_slice(&id.to_le_bytes());
                let slots = buffer[2..].as_chunks_mut::<16>().0;
                let addresses = addresses.as_ref().map_or(&[][..], Addresses::as_slice);
                let count = addresses.len().min(MAX_ADDRESSES);
                for (slot, address) in slots.iter_mut().zip(addresses) {
                    *slot = encode_ip(*address);
                }
                (ADDRESSES, 2 + count * 16)
            }
            Self::State(state) => {
                buffer[0] = *state as u8;
                (STATE, 1)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use core::net::Ipv4Addr;

    use super::*;

    #[test]
    fn messages_survive_the_round_trip() {
        let address = IpAddr::from([9, 9, 9, 9]);
        let long = [b'a'; MAX_NAME];
        let long = str::from_utf8(&long).unwrap();
        for order in [
            Order::Use(None),
            Order::Use(Some((address, "nomi.esempio.it"))),
            Order::Ask(0xfffe, long),
        ] {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = order.encode(&mut buffer).unwrap();
            assert_eq!(Order::decode(kind, &buffer[..length]), Some(order));
        }
        assert_eq!(
            Order::Use(Some((address, long))).encode(&mut [0; MAX_LENGTH]),
            None
        );
        for answer in [
            Answer::Addresses(1, None),
            Answer::Addresses(
                2,
                Addresses::new([address, [0xfd00, 0, 0, 0, 0, 0, 0, 1].into()]),
            ),
            Answer::State(State::Certificate),
        ] {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = answer.encode(&mut buffer);
            assert_eq!(Answer::decode(kind, &buffer[..length]), Some(answer));
        }
        // Gli indirizzi di troppo si perdono, gli altri no.
        let many = Addresses::new((0..16).map(|last| Ipv4Addr::new(192, 0, 2, last).into()));
        let mut buffer = [0; MAX_LENGTH];
        let (kind, length) = Answer::Addresses(3, many).encode(&mut buffer);
        let Some(Answer::Addresses(3, Some(read))) = Answer::decode(kind, &buffer[..length]) else {
            panic!("risposta illeggibile");
        };
        assert_eq!(read.as_slice(), &many.unwrap().as_slice()[..MAX_ADDRESSES]);
    }

    #[test]
    fn wrong_messages_are_refused() {
        for (kind, data) in [
            (0, &[][..]),
            (USE, &[0; 16]),
            (USE, &[0; 3]),
            (ASK, &[1]),
            (ASK, &[1, 0]),
            (ASK, &[1, 0, 0xff]),
        ] {
            assert_eq!(Order::decode(kind, data), None, "{kind} {data:?}");
        }
        for (kind, data) in [
            (ADDRESSES, &[1][..]),
            (ADDRESSES, &[1, 0, 0]),
            (STATE, &[7]),
            (STATE, &[]),
            (USE, &[]),
        ] {
            assert_eq!(Answer::decode(kind, data), None, "{kind} {data:?}");
        }
    }
}
