//! Registri della scheda vera, e attese.

use core::time::Duration;

use nova_realtek_wifi::Bus;
use nova_registers::Registers;

/// Sotto questa durata un'attesa del sistema durerebbe molto di più del necessario.
const SHORTEST: Duration = Duration::from_micros(200);

/// Accesso ai registri senza intermediari.
pub(crate) struct Direct(pub(crate) Registers);

impl Bus for Direct {
    fn read8(&mut self, offset: u16) -> u8 {
        self.0.read(offset.into())
    }

    fn read16(&mut self, offset: u16) -> u16 {
        self.0.read(offset.into())
    }

    fn read32(&mut self, offset: u16) -> u32 {
        self.0.read(offset.into())
    }

    fn write8(&mut self, offset: u16, value: u8) {
        self.0.write(offset.into(), value);
    }

    fn write16(&mut self, offset: u16, value: u16) {
        self.0.write(offset.into(), value);
    }

    fn write32(&mut self, offset: u16, value: u32) {
        self.0.write(offset.into(), value);
    }

    fn pause(&mut self, microseconds: u32) {
        let duration = Duration::from_micros(microseconds.into());
        if duration >= SHORTEST && nova_rt::sleep(duration).is_ok() {
            return;
        }
        let end = nova_rt::now() + duration;
        while nova_rt::now() < end {
            core::hint::spin_loop();
        }
    }
}
