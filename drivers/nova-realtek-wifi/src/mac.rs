//! Parte della scheda che gestisce code, tempi e filtri dei messaggi.

use crate::Failure;
use crate::bus::{Access, Bus};
use crate::power::CONTROL;

/// Memoria dei messaggi in partenza, in pagine di 128 byte: prima quelle delle code, poi quelle riservate.
const PAGES: u16 = 512;
/// Pagine della coda dei comandi, e loro inizio.
const COMMAND_PAGES: u32 = 8;
const COMMAND_START: u32 = 500;
/// Prima pagina che il programma usa per i propri messaggi.
pub(crate) const PROGRAM_START: u16 = 508;
/// Fine delle pagine delle code.
pub(crate) const BOUNDARY: u16 = 460;
/// Pagine di ciascuna coda. Le altre sono in comune.
const HIGH: u16 = 16;
const LOW: u16 = 16;
const NORMAL: u16 = 16;
const EXTRA: u16 = 14;
const COMMON: u16 = BOUNDARY - HIGH - LOW - NORMAL - EXTRA - 1;
/// Memoria dei messaggi ricevuti, in byte. Gli ultimi 256 sono per le risposte ai comandi.
const RECEIVED: u32 = 16 * 1024 - 256;

const _: () = assert!(COMMAND_START + COMMAND_PAGES == PROGRAM_START as u32);
const _: () = assert!(PROGRAM_START < PAGES);

/// Messaggi da consegnare al driver: quelli per questa scheda e per molte, con la somma di controllo e le misure del
/// segnale. Quelli danneggiati no.
const FILTER: u32 = 0xf410_400e;
const FILTER_REGISTER: u16 = 0x608;

/// Prepara code e tempi. Il programma della scheda è già in funzione.
pub(crate) fn prepare(bus: &mut impl Bus) -> Result<(), Failure> {
    prepare_queues(bus)?;
    prepare_commands(bus)?;
    set_times(bus);

    // Misure del segnale prima di ogni messaggio ricevuto.
    bus.write8(0x60f, 4);
    bus.change8(0x115, 0x0f, 0x0f);
    bus.change32(FILTER_REGISTER, 0, 1 << 28);
    bus.change32(0x7d4, 0x300, 0);
    Ok(())
}

fn prepare_queues(bus: &mut impl Bus) -> Result<(), Failure> {
    // Urgente alla coda alta, gestione a quella in più, voce e video a quella normale, dati a quella bassa.
    bus.write16(0x10c, 0xc5a0);
    bus.write8(CONTROL, 0);
    bus.write8(CONTROL, 0xff);
    bus.write32(0x1330, 1 << 31);

    bus.write16(0x230, HIGH);
    bus.write16(0x234, LOW);
    bus.write16(0x238, NORMAL);
    bus.write16(0x23c, EXTRA);
    bus.write16(0x240, COMMON);
    bus.change32(0x22c, 0, 1 << 31);
    bus.write16(0x204, BOUNDARY);
    bus.change8(0x422, 0, 1 << 4);
    bus.write16(0x424, BOUNDARY);
    bus.write16(0x206, BOUNDARY);
    bus.write16(0x456, BOUNDARY);
    bus.write32(0x11c, RECEIVED - 1);
    // La scheda ordina da sola le proprie pagine.
    const ORDER: u16 = 0x208;
    bus.change8(ORDER, 0, 1);
    bus.wait32(ORDER, 1, 0)?;
    bus.write8(0x103, 0);
    Ok(())
}

fn prepare_commands(bus: &mut impl Bus) -> Result<(), Failure> {
    const ADDRESS: u32 = 0x3_ffff;
    const START: u32 = COMMAND_START << 7;
    const LENGTH: u32 = COMMAND_PAGES << 7;
    bus.change32(0x244, ADDRESS, START);
    bus.change32(0x24c, ADDRESS, START);
    bus.change32(0x248, ADDRESS, START + LENGTH);
    bus.change8(0x254, 0x03, 0x01);
    bus.change8(0x254, 0x04, 0x04);
    bus.change8(0x20d, 0x80, 0x80);
    let written = bus.read32(0x10d4) & ADDRESS;
    let read = bus.read32(0x10d0) & ADDRESS;
    if written != read {
        return Err(Failure("la coda dei comandi della scheda non è vuota"));
    }
    Ok(())
}

/// Tempi e limiti di trasmissione, quelli consigliati dal costruttore.
fn set_times(bus: &mut impl Bus) {
    bus.write8(0x455, 0x70);
    bus.change8(0x45e, 0, 1 << 2);
    bus.write8(0x4e5, 0xe4);
    bus.write8(0x4e6, 0x09);
    bus.write32(0x4c8, 0x2020_08ff);
    bus.write16(0x4ce, 0x0801);
    for offset in [0x1448, 0x144a, 0x144c, 0x144e] {
        bus.write8(offset, 0x06);
    }
    bus.change8(0x480, 0, 1 << 5);

    bus.change8(0x5b4, 0x70, 0);
    bus.write16(0x522, 0);
    bus.write8(0x51b, 0x09);
    bus.write8(0x512, 0x19);
    bus.write32(0x514, 0x1010_0e0a);
    bus.write16(0x502, 0x186);
    bus.write16(0x506, 0x3bc);
    bus.write32(0x544, 0x001b_0005);
    bus.write16(0x55e, 0x3030);

    bus.change8(0x550, 0, 1 << 3);
    bus.write32(0x540, 0x6404);
    bus.write8(0x558, 0x04);
    bus.write8(0x559, 0x02);
    bus.change8(0x521, 1 << 4, 0);

    bus.write32(0x6a0, 0x0fff_ffff);
    bus.write16(0x6a4, 0xffff);
    bus.write32(FILTER_REGISTER, 0xe400_220e);
    bus.write8(0x60c, 0x18);
    bus.write8(0x606, 0x30);
    bus.write8(0x605, 0x30);
    bus.write8(0x639, 0x40);
    bus.change8(0x66c, 0, 1 << 1);
    bus.change8(0x718, 0, 1 << 6);
    bus.write32(0x7d8, 0xb081_0041);
    bus.write8(0x7d4, 0x98);
}

/// Come la scheda sta in una rete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    None = 0,
    Member = 2,
}

/// Dichiara l'indirizzo della scheda, a cui risponde da sola, e comincia a ricevere.
pub(crate) fn listen(bus: &mut impl Bus, address: [u8; 6]) {
    bus.write32(FILTER_REGISTER, FILTER);
    set_address(bus, address);
    set_role(bus, Role::None);
    bus.write8(0x550, 1 << 3);
}

/// Indirizzo a cui la scheda risponde.
pub(crate) fn set_address(bus: &mut impl Bus, address: [u8; 6]) {
    write_address(bus, 0x610, address);
}

/// Punto di accesso con cui la scheda parla.
pub(crate) fn set_access_point(bus: &mut impl Bus, address: [u8; 6]) {
    write_address(bus, 0x618, address);
}

pub(crate) fn set_role(bus: &mut impl Bus, role: Role) {
    bus.field(CONTROL, 0x3_0000, role as u32);
}

/// Numero assegnato dal punto di accesso.
pub(crate) fn set_member(bus: &mut impl Bus, number: u16) {
    bus.field(0x6a8, 0x7ff, number.into());
}

fn write_address(bus: &mut impl Bus, offset: u16, address: [u8; 6]) {
    for (index, byte) in (0..).zip(address) {
        bus.write8(offset + index, byte);
    }
}

/// Registro interno con cui Wi-Fi e Bluetooth si dividono l'antenna.
pub(crate) const ANTENNA: u16 = 0x38;
const ANTENNA_CONTROL: u16 = 0x1700;
const ANTENNA_READY: u32 = 1 << 29;

pub(crate) fn read_antenna(bus: &mut impl Bus, offset: u16) -> Result<u32, Failure> {
    bus.wait32(ANTENNA_CONTROL, ANTENNA_READY, ANTENNA_READY)?;
    bus.write32(ANTENNA_CONTROL, 0x800f_0000 | u32::from(offset));
    Ok(bus.read32(0x1708))
}

pub(crate) fn write_antenna(bus: &mut impl Bus, offset: u16, value: u32) -> Result<(), Failure> {
    bus.wait32(ANTENNA_CONTROL, ANTENNA_READY, ANTENNA_READY)?;
    bus.write32(0x1704, value);
    bus.write32(ANTENNA_CONTROL, 0xc00f_0000 | u32::from(offset));
    Ok(())
}
