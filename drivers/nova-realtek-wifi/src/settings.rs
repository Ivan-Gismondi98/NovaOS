//! Memoria permanente della scheda: indirizzo, varianti di costruzione e potenze misurate in fabbrica.

use crate::Failure;
use crate::bus::{Access, Bus};

/// Byte leggibili della memoria: gli ultimi sono riservati al costruttore.
const PHYSICAL: u16 = 512 - 96;
const LOGICAL: usize = 512;
/// Valore di un byte mai scritto.
const EMPTY: u8 = 0xff;

/// Potenze di una banda misurate in fabbrica.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Power {
    /// Velocità del primo Wi-Fi a 2,4 GHz, per gruppo di canali.
    pub old: [u8; 6],
    /// Le altre a 2,4 GHz.
    pub low: [u8; 5],
    pub low_difference: i8,
    /// A 5 GHz.
    pub high: [u8; 14],
    pub high_difference: i8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    pub address: [u8; 6],
    /// Variante dei componenti radio.
    pub variant: u8,
    pub package: u8,
    /// Correzione dell'oscillatore.
    pub crystal: u8,
    /// Wi-Fi e Bluetooth usano la stessa antenna.
    pub shares_antenna: bool,
    /// Ampiezza del segnale a 2,4 e a 5 GHz.
    pub swing: [u8; 2],
    pub power: Power,
}

impl Settings {
    pub(crate) fn read(bus: &mut impl Bus) -> Result<Self, Failure> {
        let mut physical = [EMPTY; PHYSICAL as usize];
        // Sceglie la memoria del Wi-Fi e la tensione di sola lettura.
        bus.change32(0x34, 0x300, 0);
        bus.change8(0x37, 1 << 7, 0);
        for (address, byte) in physical.iter_mut().enumerate() {
            *byte = read_byte(bus, address as u32)?;
        }
        Self::decode(&expand(&physical))
    }

    pub(crate) fn decode(map: &[u8; LOGICAL]) -> Result<Self, Failure> {
        let or_zero = |offset: usize| if map[offset] == EMPTY { 0 } else { map[offset] };
        let options = map[0xca];
        let variant = options & 0x1f;
        if !matches!(variant, 0 | 2 | 4 | 6) {
            return Err(Failure("variante della scheda sconosciuta"));
        }
        let address: [u8; 6] = array(map, 0xd0);
        if address[0] & 1 != 0 || address == [0; 6] {
            return Err(Failure("la scheda non ha un indirizzo valido"));
        }
        // Due varianti usano a 2,4 GHz l'altra uscita, con le proprie misure.
        let path = |index: usize| &map[0x10 + index * 42..][..42];
        let low = path(if matches!(variant, 2 | 4) { 1 } else { 0 });
        let high = &path(0)[18..];
        Ok(Self {
            address,
            variant,
            package: options >> 5 & 1,
            crystal: or_zero(0xb9) & 0x3f,
            shares_antenna: map[0xc3] & 1 != 0,
            swing: [or_zero(0xc6), or_zero(0xc7)],
            power: Power {
                old: array(low, 0),
                low: array(low, 6),
                low_difference: low_nibble(low[11]),
                high: array(high, 0),
                high_difference: low_nibble(high[14]),
            },
        })
    }
}

fn array<const LENGTH: usize>(bytes: &[u8], start: usize) -> [u8; LENGTH] {
    core::array::from_fn(|index| bytes[start + index])
}

/// I quattro bit bassi, con il segno.
fn low_nibble(byte: u8) -> i8 {
    (byte << 4).cast_signed() >> 4
}

fn read_byte(bus: &mut impl Bus, address: u32) -> Result<u8, Failure> {
    const ACCESS: u16 = 0x30;
    const DONE: u32 = 1 << 31;
    let control = bus.read32(ACCESS) & !0x3_ffff & !DONE;
    bus.write32(ACCESS, control | address << 8);
    for _ in 0..1_000_000 {
        let value = bus.read32(ACCESS);
        if value & DONE != 0 {
            return Ok(value as u8);
        }
        bus.pause(1);
    }
    Err(Failure("la memoria permanente della scheda non risponde"))
}

/// La memoria contiene solo i gruppi di otto byte modificati, nell'ordine in cui sono stati scritti.
fn expand(physical: &[u8]) -> [u8; LOGICAL] {
    let mut map = [EMPTY; LOGICAL];
    let mut bytes = physical.iter().copied();
    while let Some(first) = bytes.next().filter(|byte| *byte != EMPTY) {
        let (block, missing) = if first & 0x1f == 0x0f {
            let Some(second) = bytes.next().filter(|byte| *byte != EMPTY) else {
                break;
            };
            ((second & 0xf0) >> 1 | first >> 5, second & 0x0f)
        } else {
            (first >> 4, first & 0x0f)
        };
        for word in (0..4).filter(|word| missing >> word & 1 == 0) {
            let start = usize::from(block) * 8 + word * 2;
            let (Some(low), Some(high)) = (bytes.next(), bytes.next()) else {
                return map;
            };
            if let Some(target) = map.get_mut(start..start + 2) {
                target.copy_from_slice(&[low, high]);
            }
        }
    }
    map
}
