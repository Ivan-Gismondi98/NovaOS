//! Protocollo tra i driver delle schede Wi-Fi e il servizio che le usa.
//!
//! Il driver trasmette e riceve messaggi radio, e nient'altro: ricerca delle reti, password e cifratura sono del
//! servizio, così un driver difettoso non può perderle. La porta è quella di `nova-ethernet`, con un [`Envelope`] prima
//! di ogni messaggio. Lo stato del cavo non si usa.

#![no_std]
#![forbid(unsafe_code)]

/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5241_0003;

/// Chiede le caratteristiche della scheda, senza dati. Risposta: [`reply::DESCRIPTION`].
pub const DESCRIBE: u32 = 1;
/// Chiede la porta, senza dati. Risposta: [`reply::OPENED`], oppure [`reply::BUSY`] se la usa un altro client.
pub const OPEN: u32 = 2;
/// Sceglie il canale, un byte. Risposta: [`reply::TUNED`], quando la scheda è in ascolto lì.
pub const TUNE: u32 = 3;
/// Sceglie l'indirizzo a cui la scheda risponde, sei byte, dopo aver trasmesso ciò che è in coda. Vale finché la porta
/// resta aperta. Risposta: [`reply::MOVED`].
pub const SET_ADDRESS: u32 = 4;

/// Tipi delle risposte.
pub mod reply {
    /// Dati: [`super::Description`].
    pub const DESCRIPTION: u32 = 1;
    /// Handle di `nova_ethernet_port::Port::create`.
    pub const OPENED: u32 = 2;
    pub const BUSY: u32 = 3;
    pub const TUNED: u32 = 4;
    /// Richiesta errata, canale o indirizzo non ammesso oppure memoria esaurita.
    pub const REFUSED: u32 = 5;
    pub const MOVED: u32 = 6;
}

/// Il messaggio radio più lungo, senza la somma di controllo finale: un pacchetto Ethernet intero, cifrato.
pub const MAX_FRAME: usize = 1600;
pub const MAX_CHANNELS: usize = 64;

/// Vero per l'indirizzo di una sola scheda.
#[must_use]
pub fn is_card(address: [u8; 6]) -> bool {
    address[0] & 1 == 0 && address != [0; 6]
}

/// Ciò che una scheda sa usare di 802.11n su canali da 20 MHz. Chi lo dichiara si impegna a ricevere messaggi a gruppi e a
/// confermarli: la loro ricomposizione spetta al servizio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HighRates {
    /// Da 1 a 4.
    pub streams: u8,
    /// Pausa più breve tra un simbolo e l'altro.
    pub has_short_interval: bool,
    /// Limiti dei gruppi, nella forma di 802.11, capitolo 9.4.2.55.3.
    pub aggregation: u8,
}

impl HighRates {
    const LENGTH: usize = 2;
    const SHORT: u8 = 0x80;

    /// Due zeri se la scheda si ferma alle velocità di base.
    fn encode(rates: Option<Self>) -> [u8; Self::LENGTH] {
        rates.map_or([0; 2], |it| {
            let short = if it.has_short_interval {
                Self::SHORT
            } else {
                0
            };
            [it.streams | short, it.aggregation]
        })
    }

    fn decode(data: [u8; Self::LENGTH]) -> Option<Option<Self>> {
        match data {
            [0, 0] => Some(None),
            [first, aggregation @ ..=0x1f] => {
                let streams = first & !Self::SHORT;
                (1..=4).contains(&streams).then_some(Some(Self {
                    streams,
                    has_short_interval: first & Self::SHORT != 0,
                    aggregation,
                }))
            }
            _ => None,
        }
    }
}

/// Caratteristiche di una scheda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Description<'a> {
    /// Assegnato dal costruttore: chi lo sente riconosce il computer ovunque.
    pub address: [u8; 6],
    /// `None` se la scheda, o il suo driver, usa solo le velocità di base.
    pub high_rates: Option<HighRates>,
    /// Canali su cui può trasmettere.
    pub channels: &'a [u8],
}

impl<'a> Description<'a> {
    const FIXED: usize = 6 + HighRates::LENGTH;
    pub const MAX_LENGTH: usize = Self::FIXED + MAX_CHANNELS;

    /// Ne restituisce la lunghezza, o `None` se i canali sono troppi.
    pub fn encode(&self, buffer: &mut [u8]) -> Option<usize> {
        let length = Self::FIXED + self.channels.len();
        let buffer = buffer.get_mut(..length.min(Self::MAX_LENGTH + 1))?;
        if self.channels.len() > MAX_CHANNELS {
            return None;
        }
        let (address, rest) = buffer.split_at_mut(6);
        let (rates, channels) = rest.split_at_mut(HighRates::LENGTH);
        address.copy_from_slice(&self.address);
        rates.copy_from_slice(&HighRates::encode(self.high_rates));
        channels.copy_from_slice(self.channels);
        Some(length)
    }

    #[must_use]
    pub fn decode(data: &'a [u8]) -> Option<Self> {
        let (address, rest) = data.split_first_chunk()?;
        let (rates, channels) = rest.split_first_chunk()?;
        let high_rates = HighRates::decode(*rates)?;
        let is_valid = is_card(*address)
            && (1..=MAX_CHANNELS).contains(&channels.len())
            && !channels.contains(&0);
        is_valid.then_some(Self {
            address: *address,
            high_rates,
            channels,
        })
    }
}

/// Ciò che precede un messaggio nella porta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Envelope {
    /// Canale su cui il messaggio è arrivato, o su cui trasmetterlo: se la scheda intanto lo ha cambiato va perso.
    pub channel: u8,
    /// Forza del segnale ricevuto, in dBm.
    pub signal: i8,
}

impl Envelope {
    pub const LENGTH: usize = 2;
    /// Byte di un messaggio con la sua descrizione.
    pub const MAX_LENGTH: usize = Self::LENGTH + MAX_FRAME;

    #[must_use]
    pub fn encode(self) -> [u8; Self::LENGTH] {
        [self.channel, self.signal.cast_unsigned()]
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<(Self, &[u8])> {
        let (&[channel, signal], frame) = data.split_first_chunk()?;
        let signal = signal.cast_signed();
        Some((Self { channel, signal }, frame))
    }
}

/// Radio simulata: ogni messaggio viaggia in uno o più pacchetti Ethernet, verso un programma che lo consegna a un router
/// vero. Serve solo alle prove.
pub mod simulated {
    use crate::{Envelope, MAX_FRAME};

    /// Tipo Ethernet riservato agli esperimenti.
    const KIND: [u8; 2] = [0x88, 0xb5];
    const START: usize = 14;
    const HEADER: usize = START + 6;
    /// Byte di messaggio in un pacchetto.
    const PART: usize = 1400;
    pub const MAX_PACKET: usize = HEADER + PART;

    /// Pacchetti che trasportano un messaggio, consegnati a `send`.
    pub fn split(envelope: Envelope, frame: &[u8], mut send: impl FnMut(&[u8])) {
        let last = frame.len().div_ceil(PART).saturating_sub(1);
        for (index, part) in frame.chunks(PART).enumerate() {
            let mut packet = [0xff; MAX_PACKET];
            packet[6..12].copy_from_slice(&[2, 0, 0, 0, 0, 1]);
            packet[12..START].copy_from_slice(&KIND);
            let [channel, signal] = envelope.encode();
            let [high, low] = (part.len() as u16).to_be_bytes();
            let is_last = u8::from(index == last);
            packet[START..HEADER].copy_from_slice(&[
                is_last,
                index as u8,
                high,
                low,
                channel,
                signal,
            ]);
            let end = HEADER + part.len();
            packet[HEADER..end].copy_from_slice(part);
            send(&packet[..end]);
        }
    }

    /// Ricompone i messaggi.
    pub struct Joiner {
        frame: [u8; MAX_FRAME],
        length: usize,
        next: u8,
    }

    impl Default for Joiner {
        fn default() -> Self {
            Self {
                frame: [0; MAX_FRAME],
                length: 0,
                next: 0,
            }
        }
    }

    impl Joiner {
        /// Aggiunge un pacchetto. Restituisce il messaggio che conclude; se ne manca una parte va perso.
        pub fn add(&mut self, packet: &[u8]) -> Option<(Envelope, &[u8])> {
            let (header, part) = packet.split_first_chunk::<HEADER>()?;
            let &[is_last, index, high, low, channel, signal] = header.last_chunk()?;
            // Un pacchetto corto arriva con degli zeri in più.
            let part = part.get(..u16::from_be_bytes([high, low]).into())?;
            if header[12..START] != KIND {
                return None;
            }
            if index == 0 {
                (self.length, self.next) = (0, 0);
            }
            let end = self.length + part.len();
            let target = self.frame.get_mut(self.length..end);
            let Some(target) = target.filter(|_| index == self.next) else {
                // Le parti successive non trovano più il loro posto.
                self.next = u8::MAX;
                return None;
            };
            target.copy_from_slice(part);
            self.length = end;
            self.next += 1;
            if is_last == 0 {
                return None;
            }
            self.next = u8::MAX;
            let (envelope, _) = Envelope::decode(&[channel, signal])?;
            Some((envelope, &self.frame[..self.length]))
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec;
    use std::vec::Vec;

    use super::simulated::{Joiner, MAX_PACKET, split};
    use super::*;

    const HERE: Envelope = Envelope {
        channel: 11,
        signal: -70,
    };

    #[test]
    fn descriptions_survive_the_round_trip() {
        let address = [0x52, 0x54, 0, 1, 2, 3];
        let fast = |streams, has_short_interval| {
            Some(HighRates {
                streams,
                has_short_interval,
                aggregation: 0x17,
            })
        };
        for (count, high_rates) in [
            (1, None),
            (13, fast(1, true)),
            (MAX_CHANNELS, fast(4, false)),
        ] {
            let channels = vec![7; count];
            let description = Description {
                address,
                high_rates,
                channels: &channels,
            };
            let mut data = [0; 100];
            let length = description.encode(&mut data).unwrap();
            assert_eq!(Description::decode(&data[..length]), Some(description));
        }
        let channels = [1; MAX_CHANNELS + 1];
        let description = Description {
            address,
            high_rates: None,
            channels: &channels,
        };
        assert_eq!(description.encode(&mut [0; 100]), None);
        for wrong in [
            &[2, 0, 0, 0, 0, 1][..],
            &[2, 0, 0, 0, 0, 1, 0, 0],
            &[2, 0, 0, 0, 0, 1, 0, 0, 0],
            &[3, 0, 0, 0, 0, 1, 0, 0, 1],
            &[0, 0, 0, 0, 0, 0, 0, 0, 1],
            // Nessun flusso, cinque flussi, limiti sconosciuti.
            &[2, 0, 0, 0, 0, 1, 0x80, 0, 1],
            &[2, 0, 0, 0, 0, 1, 5, 0, 1],
            &[2, 0, 0, 0, 0, 1, 1, 0x20, 1],
        ] {
            assert_eq!(Description::decode(wrong), None);
        }
    }

    #[test]
    fn envelopes_keep_the_sign_of_the_signal() {
        let data = [&HERE.encode()[..], b"messaggio"].concat();
        assert_eq!(Envelope::decode(&data), Some((HERE, &b"messaggio"[..])));
        assert_eq!(Envelope::decode(&[1]), None);
    }

    #[test]
    fn long_frames_are_split_and_joined() {
        let mut joiner = Joiner::default();
        for length in [1, 24, 1400, 1401, MAX_FRAME] {
            let frame: Vec<u8> = (0..length).map(|index| index as u8).collect();
            let mut packets = Vec::new();
            split(HERE, &frame, |packet| packets.push(packet.to_vec()));
            assert_eq!(packets.len(), length.div_ceil(1400));
            assert!(packets.iter().all(|packet| packet.len() <= MAX_PACKET));
            let (last, first) = packets.split_last().unwrap();
            for packet in first {
                assert_eq!(joiner.add(packet), None);
            }
            // La scheda può allungare i pacchetti corti.
            let last = [&last[..], &[0; 40]].concat();
            assert_eq!(joiner.add(&last), Some((HERE, &frame[..])));
            // Una parte ripetuta o senza la precedente non conclude nulla.
            if !first.is_empty() {
                assert_eq!(joiner.add(&last), None);
            }
        }
    }

    #[test]
    fn other_packets_are_ignored() {
        let mut joiner = Joiner::default();
        let mut packets = Vec::new();
        split(HERE, &[1; 100], |packet| packets.push(packet.to_vec()));
        let mut other = packets[0].clone();
        other[12] = 8;
        assert_eq!(joiner.add(&other), None);
        assert_eq!(joiner.add(&packets[0][..50]), None);
        assert_eq!(joiner.add(&[]), None);
        assert!(joiner.add(&packets[0]).is_some());
    }
}
