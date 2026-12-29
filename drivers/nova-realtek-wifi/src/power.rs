//! Accensione e spegnimento.

use crate::Failure;
use crate::bus::{Access, Bus};

/// Stato del programma della scheda.
pub(crate) const FIRMWARE: u16 = 0x80;
/// Direzioni e funzioni attive. Con la scheda spenta contiene [`OFF`].
pub(crate) const CONTROL: u16 = 0x100;
const OFF: u8 = 0xea;

enum Step {
    /// Registro, bit da cambiare e loro valore.
    Write(u16, u8, u8),
    /// Attende che quei bit abbiano il valore indicato.
    Wait(u16, u8, u8),
}

use Step::{Wait, Write};

const TURN_ON: [Step; 18] = [
    Write(0x0005, 0x98, 0),
    Write(0x0300, 0xff, 0),
    Write(0x0301, 0xff, 0),
    Write(0x0005, 0x1c, 0),
    Write(0x0075, 0x01, 0x01),
    Wait(0x0006, 0x02, 0x02),
    Write(0x0075, 0x01, 0),
    Write(0x0006, 0x01, 0x01),
    Write(0x0005, 0x80, 0),
    Write(0x0005, 0x18, 0),
    Write(0x0005, 0x01, 0x01),
    Wait(0x0005, 0x01, 0),
    Write(0x0020, 0x08, 0x08),
    Write(0x0074, 0x20, 0x20),
    Write(0x0022, 0x02, 0),
    Write(0x0062, 0xe0, 0xe0),
    Write(0x0061, 0xe0, 0),
    Write(0x007c, 0x02, 0),
];

const TURN_OFF: [Step; 12] = [
    Write(0x0093, 0x08, 0),
    Write(0x001f, 0xff, 0),
    Write(0x0049, 0x02, 0),
    Write(0x0006, 0x01, 0x01),
    Write(0x0002, 0x02, 0),
    Write(0x0005, 0x02, 0x02),
    Wait(0x0005, 0x02, 0),
    Write(0x0020, 0x08, 0),
    Write(0x0067, 0x20, 0),
    Write(0x0005, 0x04, 0x04),
    Write(0x0081, 0xc0, 0),
    Write(0x0090, 0x02, 0),
];

/// Accende la scheda. Se era già accesa, per esempio dal sistema precedente, la spegne prima.
pub(crate) fn turn_on(bus: &mut impl Bus) -> Result<(), Failure> {
    prepare(bus);
    wake(bus);
    if bus.read8(CONTROL) != OFF {
        turn_off(bus)?;
        prepare(bus);
        wake(bus);
        if bus.read8(CONTROL) != OFF {
            return Err(Failure("la scheda non si spegne"));
        }
    }
    follow(bus, &TURN_ON)?;

    // Memoria del processore interno e copie tra le memorie.
    bus.change32(0x1080, 0, 1 << 16 | 1 << 8);
    bus.change8(0x03, 0, 0xd8);
    bus.change8(0x1103, 0x0f, 0x0c);
    // Il programma arriva dal driver, non da una memoria della scheda.
    const FROM_FLASH: u32 = 1 << 20;
    let state = bus.read32(FIRMWARE);
    if state & FROM_FLASH != 0 {
        bus.write32(FIRMWARE, state & !FROM_FLASH);
        bus.change32(0x40, 1 << 19, 0);
    }
    Ok(())
}

pub(crate) fn turn_off(bus: &mut impl Bus) -> Result<(), Failure> {
    wake(bus);
    follow(bus, &TURN_OFF)
}

/// Contatti e radio come li vuole l'accensione.
fn prepare(bus: &mut impl Bus) {
    bus.write8(0x1c, 0);
    bus.change32(0x74, 0, 1 << 8);
    bus.change32(0x64, 0, 1 << 29 | 1 << 28);
    bus.change32(0x4c, 1 << 26 | 1 << 25, 0);
    bus.change32(0x40, 0, 1 << 2);
    bus.change8(0x02, 0x03, 0);
    bus.change8(0x1f, 0x07, 0);
    bus.change32(0xec, 0x0700_0000, 0);
}

/// Sveglia un programma lasciato in funzione, che altrimenti non segue l'accensione.
fn wake(bus: &mut impl Bus) {
    const REQUEST: u16 = 0x3d9;
    const TOGGLE: u8 = 1 << 7;
    let request = bus.read8(REQUEST);
    if bus.read16(FIRMWARE) == 0xc078 {
        bus.write8(REQUEST, (request ^ TOGGLE) & TOGGLE);
    }
}

fn follow(bus: &mut impl Bus, steps: &[Step]) -> Result<(), Failure> {
    for step in steps {
        match *step {
            Write(offset, mask, value) => bus.change8(offset, mask, value),
            Wait(offset, mask, value) => {
                if !wait(bus, offset, mask, value) {
                    // Un secondo tentativo, dopo aver scosso il controllo dell'alimentazione.
                    const SHAKE: u8 = 1 << 3;
                    let state = bus.read8(0x04);
                    bus.write8(0x04, state | SHAKE);
                    bus.write8(0x04, state & !SHAKE);
                    if !wait(bus, offset, mask, value) {
                        return Err(Failure("la scheda non segue l'accensione"));
                    }
                }
            }
        }
    }
    Ok(())
}

fn wait(bus: &mut impl Bus, offset: u16, mask: u8, value: u8) -> bool {
    (0..20_000).any(|_| {
        let is_ready = bus.read8(offset) & mask == value;
        if !is_ready {
            bus.pause(50);
        }
        is_ready
    })
}
