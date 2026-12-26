//! Messaggi UDP nella memoria condivisa di [`crate::stream`]. Nella fila ognuno ha lunghezza, indirizzo
//! dell'altro computer e contenuto. Si aggiunge tutto insieme, quindi non se ne vede mai una parte.
//!
//! Al posto dello stato di una connessione il servizio scrive i tipi di indirizzi raggiungibili,
//! [`Reach`].

use core::net::{IpAddr, SocketAddr};

use nova_ethernet::MAX_PAYLOAD;

use crate::stream::{Broken, Direction, Memory, Receiver, Sender};
use crate::{ADDRESS_LENGTH, decode_address, encode_address};

/// Byte di un messaggio, al massimo.
pub const MAX_MESSAGE: usize = MAX_PAYLOAD - 20 - 8;
const HEADER: usize = 2 + ADDRESS_LENGTH;
const MAX_BLOCK: usize = HEADER + MAX_MESSAGE;
const REACH: usize = 260;

/// Byte di un messaggio per quell'indirizzo: ciò che entra in un pacchetto senza dividerlo.
#[must_use]
pub fn max_message(remote: IpAddr) -> usize {
    match remote {
        IpAddr::V4(_) => MAX_MESSAGE,
        IpAddr::V6(_) => MAX_MESSAGE - 20,
    }
}

/// Tipi di indirizzi con cui il computer può comunicare.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    pub v4: bool,
    pub v6: bool,
}

impl Reach {
    pub fn write(self, memory: &impl Memory) {
        memory.store(REACH, u32::from(self.v4) | u32::from(self.v6) << 1);
    }

    pub fn read(memory: &impl Memory) -> Self {
        let value = memory.load(REACH);
        Self {
            v4: value & 1 != 0,
            v6: value & 2 != 0,
        }
    }

    #[must_use]
    pub fn contains(self, remote: IpAddr) -> bool {
        match remote {
            _ if remote.is_loopback() => true,
            IpAddr::V4(_) => self.v4,
            IpAddr::V6(_) => self.v6,
        }
    }
}

#[derive(Debug)]
pub struct MessageSender(Sender);

impl MessageSender {
    #[must_use]
    pub fn new(direction: Direction) -> Self {
        Self(Sender::new(direction))
    }

    /// Vero se c'è posto per un messaggio qualsiasi.
    pub fn has_room(&self, memory: &impl Memory) -> Result<bool, Broken> {
        Ok(self.0.room(memory)? >= MAX_BLOCK)
    }

    /// Aggiunge un messaggio di al massimo [`MAX_MESSAGE`] byte. Falso se non c'è posto.
    ///
    /// # Panics
    ///
    /// Se il messaggio è troppo lungo.
    pub fn push(
        &mut self,
        memory: &impl Memory,
        data: &[u8],
        address: SocketAddr,
    ) -> Result<bool, Broken> {
        // Chi legge avvisa quando si libera il posto per un messaggio qualsiasi, non per questo.
        if !self.has_room(memory)? {
            return Ok(false);
        }
        let mut block = [0; MAX_BLOCK];
        block[..2].copy_from_slice(&(data.len() as u16).to_le_bytes());
        block[2..HEADER].copy_from_slice(&encode_address(address));
        let length = HEADER + data.len();
        block[HEADER..length].copy_from_slice(data);
        self.0.push(memory, &block[..length])?;
        Ok(true)
    }

    /// Come [`Sender::take_signal`].
    pub fn take_signal(&mut self) -> bool {
        self.0.take_signal()
    }
}

#[derive(Debug)]
pub struct MessageReceiver(Receiver);

impl MessageReceiver {
    #[must_use]
    pub fn new(direction: Direction) -> Self {
        Self(Receiver::with_blocks(direction, MAX_BLOCK as u32))
    }

    /// Copia il prossimo messaggio, che resta nella fila fino a [`Self::advance`]. Ne restituisce
    /// lunghezza e indirizzo.
    pub fn peek(
        &self,
        memory: &impl Memory,
        target: &mut [u8; MAX_MESSAGE],
    ) -> Result<Option<(usize, SocketAddr)>, Broken> {
        let mut block = [0; MAX_BLOCK];
        let count = self.0.peek(memory, &mut block)?;
        if count == 0 {
            return Ok(None);
        }
        let block = &block[..count];
        let (header, content) = block.split_first_chunk::<HEADER>().ok_or(Broken)?;
        let length = usize::from(u16::from_le_bytes([header[0], header[1]]));
        let address = decode_address(&header[2..]).ok_or(Broken)?;
        let content = content.get(..length).ok_or(Broken)?;
        target[..length].copy_from_slice(content);
        Ok(Some((length, address)))
    }

    /// Libera il messaggio restituito da [`Self::peek`], lungo `length` byte.
    pub fn advance(&mut self, memory: &impl Memory, length: usize) {
        self.0.advance(memory, HEADER + length);
    }

    /// Come [`Receiver::take_signal`].
    pub fn take_signal(&mut self) -> bool {
        self.0.take_signal()
    }
}

#[cfg(test)]
mod tests {
    use core::net::{Ipv4Addr, Ipv6Addr};

    use super::*;
    use crate::stream::tests::shared;

    fn address(port: u16) -> SocketAddr {
        if port.is_multiple_of(2) {
            SocketAddr::new(Ipv4Addr::new(10, 0, 0, 1).into(), port)
        } else {
            SocketAddr::new(Ipv6Addr::LOCALHOST.into(), port)
        }
    }

    #[test]
    fn messages_keep_length_and_address() {
        let memory = shared();
        let mut sender = MessageSender::new(Direction::Outgoing);
        let mut receiver = MessageReceiver::new(Direction::Outgoing);
        let mut target = [0; MAX_MESSAGE];
        let data: [u8; MAX_MESSAGE] = core::array::from_fn(|index| index as u8);
        // La fila ricomincia più volte da capo.
        for round in 0..500_usize {
            let lengths = [0, 1, round * 3 % MAX_MESSAGE, MAX_MESSAGE];
            for length in lengths {
                let sent = sender.push(&memory, &data[..length], address(round as u16));
                assert_eq!(sent, Ok(true));
            }
            for length in lengths {
                let expected = Some((length, address(round as u16)));
                assert_eq!(receiver.peek(&memory, &mut target), Ok(expected));
                assert_eq!(target[..length], data[..length]);
                receiver.advance(&memory, length);
            }
            assert_eq!(receiver.peek(&memory, &mut target), Ok(None));
        }
    }

    #[test]
    fn a_waiting_sender_is_signaled() {
        let memory = shared();
        let mut sender = MessageSender::new(Direction::Outgoing);
        let mut receiver = MessageReceiver::new(Direction::Outgoing);
        let mut count = 0;
        while sender.push(&memory, &[7; 1000], address(1)).unwrap() {
            count += 1;
        }
        assert!(count > 20);
        receiver.advance(&memory, 1000);
        assert!(receiver.take_signal(), "chi invia può essersi fermato");
        while !sender.has_room(&memory).unwrap() {
            receiver.advance(&memory, 1000);
            receiver.take_signal();
        }
        receiver.advance(&memory, 1000);
        assert!(!receiver.take_signal(), "c'era già posto");
    }

    #[test]
    fn reach_survives_the_round_trip() {
        let memory = shared();
        assert_eq!(Reach::read(&memory), Reach::default());
        for (v4, v6) in [(true, false), (false, true), (true, true)] {
            let reach = Reach { v4, v6 };
            reach.write(&memory);
            assert_eq!(Reach::read(&memory), reach);
            assert_eq!(reach.contains("192.0.2.1".parse().unwrap()), v4);
            assert_eq!(reach.contains("2001:db8::1".parse().unwrap()), v6);
        }
        // Questo computer si raggiunge sempre.
        for local in ["127.0.0.1", "::1"] {
            assert!(Reach::default().contains(local.parse().unwrap()));
        }
    }

    #[test]
    fn impossible_messages_are_refused() {
        let mut target = [0; MAX_MESSAGE];
        // Troppo corto, più lungo di quanto c'è, più lungo del massimo.
        let mut long = [0; HEADER];
        long[0] = 1;
        for data in [&[0; HEADER - 1][..], &long, &[0xff; 2000]] {
            let memory = shared();
            let mut sender = Sender::new(Direction::Incoming);
            sender.push(&memory, data).unwrap();
            let receiver = MessageReceiver::new(Direction::Incoming);
            assert_eq!(receiver.peek(&memory, &mut target), Err(Broken));
        }
    }
}
