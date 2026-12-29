//! Protocollo tra le schede di rete e chi le usa, uguale per ogni driver.
//!
//! Il client chiede le caratteristiche della scheda con [`DESCRIBE`] e una porta con [`OPEN`]. La
//! porta è una memoria condivisa con due file di pacchetti, una per direzione, vedere [`Producer`] e
//! [`Consumer`], più due eventi con cui ciascuna parte avvisa l'altra di aver aggiunto o letto
//! pacchetti. Dopo l'apertura i pacchetti non passano più dal canale. La stessa memoria indica se il cavo
//! è collegato, vedere [`Link`].
//!
//! Un pacchetto è una trama Ethernet senza il codice di controllo finale, che calcola la scheda.
//! Come in ogni rete può andare perso: chi lo riceve deve leggerlo in tempo.

#![no_std]
#![forbid(unsafe_code)]

mod ring;

pub use ring::{Broken, Consumer, Link, MAX_CONTENT, Memory, PORT_LENGTH, Producer, Ring, SLOTS};

/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4554_0001;

/// Chiede le caratteristiche della scheda, senza dati. Risposta: [`reply::DESCRIPTION`].
pub const DESCRIBE: u32 = 1;
/// Chiede la porta, senza dati. Risposta: [`reply::OPENED`], oppure [`reply::BUSY`] se la usa un
/// altro client. Una nuova porta sostituisce quella precedente dello stesso client.
pub const OPEN: u32 = 2;

/// Tipi delle risposte.
pub mod reply {
    /// Dati: [`super::Description`].
    pub const DESCRIPTION: u32 = 1;
    /// Handle, nell'ordine: memoria della porta, evento da segnalare al driver, evento segnalato dal
    /// driver.
    pub const OPENED: u32 = 2;
    pub const BUSY: u32 = 3;
    /// Richiesta errata, oppure memoria esaurita.
    pub const REFUSED: u32 = 4;
}

/// Destinatario, mittente e tipo: ogni pacchetto comincia così.
pub const HEADER: usize = 14;
/// Byte di dati di un pacchetto, dopo [`HEADER`].
pub const MAX_PAYLOAD: usize = 1500;
pub const MAX_PACKET: usize = HEADER + MAX_PAYLOAD;

/// Indirizzo di una scheda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address(pub [u8; 6]);

impl Address {
    /// Vero se indica una sola scheda, e quindi può appartenere a una scheda.
    #[must_use]
    pub fn is_unicast(self) -> bool {
        self.0[0] & 1 == 0 && self.0 != [0; 6]
    }
}

/// Caratteristiche di una scheda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Description {
    pub address: Address,
    /// Il cavo è collegato, al momento della risposta.
    pub connected: bool,
}

impl Description {
    pub const LENGTH: usize = 7;

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (address, rest) = data.split_first_chunk()?;
        let address = Address(*address);
        let connected = match rest {
            [0] => false,
            [1] => true,
            _ => return None,
        };
        address.is_unicast().then_some(Self { address, connected })
    }

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..6].copy_from_slice(&self.address.0);
        data[6] = self.connected.into();
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_survive_the_round_trip() {
        for connected in [false, true] {
            let description = Description {
                address: Address([0x52, 0x54, 0, 1, 2, 3]),
                connected,
            };
            let data = description.encode();
            assert_eq!(Description::decode(&data), Some(description));
            assert_eq!(Description::decode(&data[..6]), None);
        }
    }

    #[test]
    fn wrong_descriptions_are_refused() {
        // Stato sconosciuto, indirizzo di gruppo, indirizzo assente.
        for data in [
            [2, 0, 0, 0, 0, 1, 2],
            [1, 0, 0, 0, 0, 1, 0],
            [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1],
            [0; 7],
        ] {
            assert_eq!(Description::decode(&data), None);
        }
    }
}
