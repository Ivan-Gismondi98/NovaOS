//! Antenna, che la scheda divide con il proprio Bluetooth. NOVA OS non lo usa, quindi resta sempre al Wi-Fi.

use crate::Failure;
use crate::bus::{Access, Bus};
use crate::mac::{ANTENNA, read_antenna, write_antenna};
use crate::program::Commands;
use crate::radio::FIRST_HIGH;
use crate::settings::Settings;

pub(crate) fn prepare(
    bus: &mut impl Bus,
    commands: &mut Commands,
    settings: &Settings,
) -> Result<(), Failure> {
    bus.change8(0x02, 0, 0x03);
    // Precedenza al Wi-Fi in ogni incontro tra i due.
    bus.write32(0x6c0, 0x5555_5555);
    bus.write32(0x6c4, 0x5555_5555);
    bus.write32(0x6c8, 0xf0ff_ffff);
    bus.write8(0xff1a, 0);
    // I contatti di controllo non mostrano i segnali interni.
    bus.change32(0x64, 1 << 15 | 1 << 20 | 1 << 24, 0);
    bus.change32(0x40, 1 << 19, 0);
    bus.change32(0x70, 1 << 18 | 1 << 27, 0);
    // Il programma non deve lasciare tempo all'altro.
    commands.short(bus, [0x69, 0x0c, 0x01, 0, 0, 0, 0, 0])?;

    bus.change8(0x550, 0, 1 << 3);
    bus.change8(0x790, 0x3f, 5);
    bus.write8(0x778, 1);
    bus.change32(0x40, 0, 1 << 5 | 1 << 9);
    bus.change8(0x4c6, 1 << 5, 1 << 4);
    let state = bus.read16(0x762);
    bus.write16(0x762, state | 1 << 12);
    bus.change8(0x6cf, 0, 1 << 3);
    bus.change8(0x6cc, 0, 1 << 3 | 1 << 4);

    // Il Bluetooth non ottiene mai l'antenna, il Wi-Fi sempre.
    let state = read_antenna(bus, ANTENNA)?;
    write_antenna(bus, ANTENNA, state & !0xff00 | 0x7700)?;
    bus.change8(0x73, 0, 1 << 2);
    // Dichiara che il Wi-Fi è attivo.
    bus.write16(0xaa, 0x8003);
    select(bus, settings, 1);
    // Nessuna divisione del tempo.
    commands.short(bus, [0x60, 0, 0, 0, 0, 0, 0, 0])
}

/// Porta l'antenna sulla banda del canale.
pub(crate) fn select(bus: &mut impl Bus, settings: &Settings, channel: u8) {
    let position = match settings.variant {
        // Queste schede non hanno un commutatore.
        6 => return,
        0 if channel >= FIRST_HIGH => 1,
        _ => 2,
    };
    bus.change32(0x4c, 1 << 23, 1 << 24);
    bus.write8(0xcb4, 0x77);
    bus.field(0xcb4, 0xf000_0000, position);
    bus.change8(0x67, 0, 1 << 5 | 1 << 4);
}
