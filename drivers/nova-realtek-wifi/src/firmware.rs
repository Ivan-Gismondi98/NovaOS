//! Consegna del programma che lavora dentro la scheda. Lo scrive Realtek ed è un file a parte.

use crate::Failure;
use crate::bus::{Access, Bus};
use crate::mac;
use crate::power::{CONTROL, FIRMWARE};
use crate::queues::{DESCRIPTION, PART, Queues};

const HEADER: usize = 64;
/// Somma di controllo in fondo a ogni parte.
const CHECKSUM: usize = 8;
/// Byte di una memoria della scheda, al massimo.
const MAX_PART: usize = 256 * 1024;

/// Programma della scheda, controllato solo nella forma.
#[derive(Clone, Copy, Debug)]
pub struct Firmware<'a> {
    /// Versione, sottoversione e revisione.
    pub version: [u16; 3],
    /// Contenuto e indirizzo nella scheda di dati, istruzioni e seconda parte delle istruzioni.
    parts: [Option<(&'a [u8], u32)>; 3],
}

impl<'a> Firmware<'a> {
    /// `None` se il file è incompleto o non è un programma per questa scheda.
    #[must_use]
    pub fn decode(file: &'a [u8]) -> Option<Self> {
        let word = |offset: usize| {
            let bytes = file.get(offset..offset + 4)?;
            Some(u32::from_le_bytes(bytes.try_into().ok()?))
        };
        if word(0)? as u16 != 0x8821 {
            return None;
        }
        let mut rest = file.get(HEADER..)?;
        let mut part = |length: u32, address: u32| {
            let length = length as usize;
            if length == 0 || length > MAX_PART {
                return None;
            }
            let (content, others) = rest.split_at_checked(length + CHECKSUM)?;
            rest = others;
            // Il bit più alto indica la memoria del processore interno, che qui è sottinteso.
            Some((content, address & !(1 << 31)))
        };
        let data = part(word(0x24)?, word(0x20)?)?;
        let instructions = part(word(0x30)?, word(0x3c)?)?;
        let has_more = file[0x18] & 1 << 4 != 0;
        let more = if has_more {
            Some(part(word(0x34)?, word(0x38)?)?)
        } else {
            None
        };
        rest.is_empty().then_some(Self {
            version: [
                u16::from_le_bytes([file[4], file[5]]),
                file[6].into(),
                file[7].into(),
            ],
            parts: [Some(data), Some(instructions), more],
        })
    }
}

/// Registri con cui il driver chiede copie tra le memorie della scheda.
const COPY_FROM: u16 = 0x1200;
const COPY_TO: u16 = 0x1204;
const COPY: u16 = 0x1208;
const COPYING: u32 = 1 << 31;
/// Dove la scheda conserva i messaggi in partenza, visto dal suo processore.
const TRANSMIT_MEMORY: u32 = 0x1878_0000;

/// Copia il programma nella scheda, appena accesa, e lo avvia.
pub(crate) fn load(
    bus: &mut impl Bus,
    queues: &mut Queues,
    firmware: &Firmware<'_>,
) -> Result<(), Failure> {
    // Il processore interno perde l'impostazione dell'antenna condivisa con il Bluetooth.
    let antenna = mac::read_antenna(bus, mac::ANTENNA)?;
    enable_processor(bus, false);

    // Solo la coda più urgente, con quasi tutta la memoria.
    let saved = [bus.read8(0x10d), bus.read8(CONTROL)];
    bus.write8(0x10d, 0xc0);
    bus.write8(CONTROL, 0x05);
    bus.write32(0x1330, 1 << 31);
    let pages = bus.read16(0x230);
    let share = bus.read32(0x22c) | 1 << 31;
    bus.write16(0x230, 0x200);
    bus.write32(0x22c, share);
    let beacons = bus.read8(0x550);
    bus.write8(0x550, beacons & !(1 << 3) | 1 << 4);

    // Riavvia il processore interno.
    bus.change8(0x1082, 1, 0);
    bus.change8(0x09, 1 << 6, 0);
    bus.change8(0x1082, 0, 1);
    bus.change8(0x09, 0, 1 << 6);

    let result = copy(bus, queues, firmware);
    if result.is_err() {
        // Il processore non deve eseguire un programma incompleto.
        bus.change8(FIRMWARE, 1, 0);
        bus.change8(0x03, 0, 1 << 2);
        return result;
    }

    bus.write8(0x10d, saved[0]);
    bus.write8(CONTROL, saved[1]);
    bus.write32(0x1330, 1 << 31);
    bus.write16(0x230, pages);
    bus.write32(0x22c, share);
    bus.write8(0x550, beacons);

    // La consegna è finita: il processore può partire.
    bus.write32(0x210, 1 << 2);
    let state = bus.read16(FIRMWARE);
    if state & 0x50 == 0x50 {
        bus.write16(FIRMWARE, (state | 1 << 14) & !1);
    }
    enable_processor(bus, true);
    mac::write_antenna(bus, mac::ANTENNA, antenna)?;
    if !is_running(bus) {
        return Err(Failure("il programma della scheda non parte"));
    }
    // Le code ripartono da zero insieme al programma.
    queues.reset(bus);
    Ok(())
}

fn is_running(bus: &mut impl Bus) -> bool {
    bus.wait32(FIRMWARE, 0xcfff, 0xc078).is_ok()
}

fn enable_processor(bus: &mut impl Bus, is_enabled: bool) {
    if is_enabled {
        bus.change8(0x1d, 0, 1);
        bus.change8(0x03, 0, 1 << 2);
    } else {
        bus.change8(0x03, 1 << 2, 0);
        bus.change8(0x1d, 1, 0);
    }
}

fn copy(bus: &mut impl Bus, queues: &mut Queues, firmware: &Firmware<'_>) -> Result<(), Failure> {
    let state = bus.read16(FIRMWARE) & 0x3800 | 1;
    bus.write16(FIRMWARE, state);
    for &(content, address) in firmware.parts.iter().flatten() {
        // Azzera la somma di controllo.
        bus.change32(COPY, 0, 1 << 25);
        for (index, chunk) in content.chunks(PART).enumerate() {
            send(bus, queues, chunk)?;
            bus.wait32(COPY, COPYING, 0)?;
            let target = address + (index * PART) as u32;
            // Le parti successive continuano la stessa somma.
            let continues = if index == 0 { 0 } else { 1 << 24 };
            bus.write32(COPY_FROM, TRANSMIT_MEMORY + DESCRIPTION as u32);
            bus.write32(COPY_TO, target);
            bus.write32(COPY, COPYING | 1 << 29 | continues | chunk.len() as u32);
            bus.wait32(COPY, COPYING, 0)?;
        }
        // Un bit dice che la parte è arrivata e uno che è corretta, diversi per istruzioni e dati.
        let is_data = address >= 0x20_0000;
        if bus.read32(COPY) & 1 << 27 != 0 {
            bus.change8(FIRMWARE, if is_data { 0x40 } else { 0x10 }, 0);
            return Err(Failure("il programma arriva alterato nella scheda"));
        }
        bus.change8(FIRMWARE, 0, if is_data { 0x60 } else { 0x18 });
    }
    Ok(())
}

/// Consegna una parte alla memoria dei messaggi in partenza, con la coda degli annunci.
fn send(bus: &mut impl Bus, queues: &mut Queues, chunk: &[u8]) -> Result<(), Failure> {
    const PAGE: u16 = 0x204;
    const ARRIVED: u16 = 1 << 15;
    bus.write16(PAGE, ARRIVED);
    let control = bus.read8(0x101);
    bus.write8(0x101, control | 1);
    let beacons = bus.read8(0x422);
    bus.write8(0x422, beacons & !(1 << 6));
    queues.put_part(chunk);
    bus.change8(0x383, 0, 1 << 4);
    let result = bus.wait32(PAGE, ARRIVED.into(), ARRIVED.into());
    bus.write16(PAGE, mac::BOUNDARY | ARRIVED);
    bus.write8(0x422, beacons);
    bus.write8(0x101, control);
    result
}
