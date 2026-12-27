//! Concentratori: descrizione, richieste e stato delle porte.
//!
//! Dalla versione 3 alcuni valori sono diversi. Un concentratore recente si presenta come due dispositivi, uno per
//! versione.

use crate::{Request, descriptor};

/// Numeri delle funzioni di una porta.
const RESET: u16 = 4;
const POWER: u16 = 8;
const RESET_CHANGED: u16 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hub {
    pub ports: u8,
    /// Millisecondi tra l'accensione di una porta e il suo uso.
    pub power_delay: u16,
    /// Tempo chiesto tra due trasferimenti verso dispositivi più lenti, da 0 a 3.
    pub think_time: u8,
}

impl Hub {
    /// Byte della descrizione, al massimo.
    pub const LENGTH: usize = Self::START_3 as usize;
    const START: u8 = 7;
    const START_3: u8 = 12;

    /// Legge la descrizione chiesta con [`Self::read_descriptor`].
    #[must_use]
    pub fn read(data: &[u8], is_version_3: bool) -> Option<Self> {
        let (kind, length) = Self::layout(is_version_3);
        let data = data.get(..length.into())?;
        if data[0] < length || data[1] != kind || data[2] == 0 {
            return None;
        }
        Some(Self {
            ports: data[2],
            power_delay: 2 * u16::from(data[5]),
            think_time: if is_version_3 { 0 } else { data[3] >> 5 & 3 },
        })
    }

    fn layout(is_version_3: bool) -> (u8, u8) {
        if is_version_3 {
            (descriptor::HUB_3, Self::START_3)
        } else {
            (descriptor::HUB, Self::START)
        }
    }

    #[must_use]
    pub fn read_descriptor(is_version_3: bool) -> Request {
        let (kind, length) = Self::layout(is_version_3);
        Request {
            kind: Request::READ | Request::CLASS,
            ..Request::read_descriptor(kind, length.into())
        }
    }

    /// Dalla versione 3 un concentratore deve sapere quanti altri lo precedono.
    #[must_use]
    pub fn set_depth(depth: u16) -> Request {
        change(None, 12, depth)
    }

    /// Chiede lo stato di una porta, da leggere con [`PortStatus::read`].
    #[must_use]
    pub fn read_port(port: u8) -> Request {
        read(Some(port))
    }

    /// Chiede lo stato del concentratore, da leggere con [`Self::changes`].
    #[must_use]
    pub fn read_state() -> Request {
        read(None)
    }

    /// Cambiamenti del concentratore, da confermare con [`Self::acknowledge`].
    #[must_use]
    pub fn changes(data: &[u8]) -> Option<Changes> {
        let data = data.first_chunk::<4>()?;
        Some(Changes(u32::from(data[2] & 0b11)))
    }

    #[must_use]
    pub fn power_port(port: u8) -> Request {
        change(Some(port), SET, POWER)
    }

    #[must_use]
    pub fn reset_port(port: u8) -> Request {
        change(Some(port), SET, RESET)
    }

    /// Conferma che un ripristino è concluso.
    #[must_use]
    pub fn acknowledge_reset(port: u8) -> Request {
        change(Some(port), CLEAR, RESET_CHANGED)
    }

    /// Conferma un cambiamento di una porta, o del concentratore. Finché non lo si fa, continua a segnalarlo.
    #[must_use]
    pub fn acknowledge(port: Option<u8>, change: u16) -> Request {
        self::change(port, CLEAR, change)
    }
}

const CLEAR: u8 = 1;
const SET: u8 = 3;

/// Richiesta sul concentratore, o su una sua porta.
fn change(port: Option<u8>, code: u8, value: u16) -> Request {
    Request {
        kind: Request::CLASS | port.map_or(0, |_| Request::OTHER),
        code,
        value,
        index: port.unwrap_or(0).into(),
        length: 0,
    }
}

fn read(port: Option<u8>) -> Request {
    let request = change(port, 0, 0);
    Request {
        kind: Request::READ | request.kind,
        length: PortStatus::LENGTH as u16,
        ..request
    }
}

/// Cambiamenti da confermare, ciascuno con il numero per [`Hub::acknowledge`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes(u32);

impl Iterator for Changes {
    type Item = u16;

    fn next(&mut self) -> Option<u16> {
        let first = self.0.trailing_zeros();
        self.0 &= self.0.wrapping_sub(1);
        (first < u32::BITS).then_some(first as u16)
    }
}

/// Stato della porta di un concentratore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortStatus {
    state: u16,
    changes: u16,
    is_version_3: bool,
}

impl PortStatus {
    pub const LENGTH: usize = 4;

    #[must_use]
    pub fn read(data: &[u8], is_version_3: bool) -> Option<Self> {
        let data: &[u8; Self::LENGTH] = data.first_chunk()?;
        Some(Self {
            state: u16::from_le_bytes([data[0], data[1]]),
            changes: u16::from_le_bytes([data[2], data[3]]),
            is_version_3,
        })
    }

    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.state & 1 != 0
    }

    /// Il dispositivo può comunicare.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.state & 1 << 1 != 0
    }

    /// Qualcosa è stato collegato o scollegato.
    #[must_use]
    pub fn has_changed(&self) -> bool {
        self.changes & 1 != 0
    }

    /// Un ripristino è concluso.
    #[must_use]
    pub fn is_reset(&self) -> bool {
        const RESETTING: u16 = 1 << 4;
        self.changes & RESETTING != 0 && self.state & RESETTING == 0
    }

    /// Velocità più bassa. Vale solo prima della versione 3.
    #[must_use]
    pub fn is_low_speed(&self) -> bool {
        self.state & 1 << 9 != 0
    }

    /// Come sopra, per quella più alta.
    #[must_use]
    pub fn is_high_speed(&self) -> bool {
        self.state & 1 << 10 != 0
    }

    /// Cambiamenti da confermare. Quelli sconosciuti sono esclusi.
    #[must_use]
    pub fn changes(&self) -> Changes {
        /// Bit dello stato e numero della funzione.
        const COMMON: [(u32, u32); 3] = [(0, 16), (3, 19), (4, 20)];
        const VERSION_2: [(u32, u32); 3] = [(1, 17), (2, 18), (5, 23)];
        const VERSION_3: [(u32, u32); 3] = [(5, 29), (6, 25), (7, 26)];
        let others = if self.is_version_3 {
            VERSION_3
        } else {
            VERSION_2
        };
        let known = COMMON.into_iter().chain(others);
        let present = known.filter(|(bit, _)| self.changes & 1 << bit != 0);
        Changes(present.fold(0, |all, (_, feature)| all | 1 << feature))
    }
}
