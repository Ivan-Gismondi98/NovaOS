//! Comandi per il programma della scheda.

use crate::Failure;
use crate::bus::Bus;
use crate::frame::Description;
use crate::mac::{BOUNDARY, PROGRAM_START};
use crate::queues::{COMMAND, Queue, Queues};
use crate::settings::Settings;

/// Comandi brevi, scritti in uno di quattro posti a turno.
const SHORT: u16 = 0x1d0;
const SHORT_MORE: u16 = 0x1f0;
const SHORT_BUSY: u16 = 0x1cc;

/// Prossimo posto e prossimo numero dei comandi.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Commands {
    place: u16,
    number: u16,
}

impl Commands {
    /// Un comando breve: tipo e dati.
    pub(crate) fn short(&mut self, bus: &mut impl Bus, command: [u8; 8]) -> Result<(), Failure> {
        let is_free = (0..30).any(|_| {
            let is_free = bus.read8(SHORT_BUSY) >> self.place & 1 == 0;
            if !is_free {
                bus.pause(100);
            }
            is_free
        });
        if !is_free {
            return Err(Failure("il programma della scheda non legge i comandi"));
        }
        let [a, b, c, d, more @ ..] = command;
        bus.write32(SHORT_MORE + self.place * 4, u32::from_le_bytes(more));
        bus.write32(SHORT + self.place * 4, u32::from_le_bytes([a, b, c, d]));
        self.place = (self.place + 1) % 4;
        Ok(())
    }

    /// Un comando nella coda. `length` conta i byte usati dopo la prima parola.
    fn long(
        &mut self,
        bus: &mut impl Bus,
        queues: &mut Queues,
        kind: u8,
        length: u16,
        content: u32,
    ) -> Result<(), Failure> {
        let mut data = [0; COMMAND];
        data[..4].copy_from_slice(&[1, 0xff, kind, 0]);
        data[4..6].copy_from_slice(&length.to_le_bytes());
        data[6..8].copy_from_slice(&self.number.to_le_bytes());
        data[8..12].copy_from_slice(&content.to_le_bytes());
        self.number = self.number.wrapping_add(1);
        if queues.send(bus, Queue::Commands, Description::command(), &data)? {
            Ok(())
        } else {
            Err(Failure("la coda dei comandi della scheda è piena"))
        }
    }

    /// Descrive al programma la memoria riservata e la versione della scheda.
    pub(crate) fn introduce(
        &mut self,
        bus: &mut impl Bus,
        queues: &mut Queues,
        settings: &Settings,
        cut: u8,
    ) -> Result<(), Failure> {
        let start = u32::from(PROGRAM_START - BOUNDARY);
        self.long(bus, queues, 0x0d, 12, start << 16)?;
        // Un'antenna per trasmettere e una per ricevere.
        let version = u32::from(settings.variant) | 4 << 8 | u32::from(cut) << 16;
        self.long(bus, queues, 0x11, 16, version | 1 << 24 | 1 << 28)
    }

    /// Calibra la radio sul canale attuale. La fine si attende con [`crate::radio::finish_calibration`].
    pub(crate) fn calibrate(
        &mut self,
        bus: &mut impl Bus,
        queues: &mut Queues,
    ) -> Result<(), Failure> {
        self.long(bus, queues, 0x0e, 9, 0)
    }
}
