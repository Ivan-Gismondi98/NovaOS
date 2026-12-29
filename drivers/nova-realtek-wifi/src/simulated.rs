//! Scheda simulata per le prove: accensione, memoria permanente, consegna del programma, code e componenti radio.
//!
//! Riproduce ciò che il driver si aspetta dalla scheda vera, non la radio: dice se il driver segue il protocollo, non se
//! una rete si sente.

use std::collections::HashMap;
use std::vec;
use std::vec::Vec;

use crate::bus::Bus;

const SIZE: usize = 0x1_0000;
const TRANSMIT_MEMORY: usize = 64 * 1024;

/// Coda in partenza della scheda: indirizzo, posti, posizione.
const QUEUES: [[u16; 3]; 7] = [
    [0x328, 0x388, 0x3a8],
    [0x310, 0x380, 0x3b0],
    [0x1320, 0x1328, 0x132c],
    [0x330, 0x38a, 0x3ac],
    [0x318, 0x384, 0x3a0],
    [0x320, 0x386, 0x3a4],
    [0x340, 0x38c, 0x3b8],
];

/// Un messaggio che la scheda ha preso da una coda.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub queue: usize,
    pub description: Vec<u8>,
    pub data: Vec<u8>,
}

/// Memoria condivisa, com'è vista dalla scheda.
#[derive(Clone, Copy, Debug)]
pub struct Shared {
    pub start: *mut u8,
    pub address: u32,
    pub length: usize,
}

impl Shared {
    fn pointer(self, address: u32, length: usize) -> *mut u8 {
        let offset = address
            .checked_sub(self.address)
            .expect("indirizzo fuori dalla memoria condivisa") as usize;
        assert!(
            offset + length <= self.length,
            "la scheda esce dalla memoria"
        );
        self.start.wrapping_add(offset)
    }

    fn read(self, address: u32, length: usize) -> Vec<u8> {
        let source = self.pointer(address, length);
        // SAFETY: `pointer` controlla i limiti, e nessun riferimento indica questa memoria.
        (0..length)
            .map(|index| unsafe { source.add(index).read_volatile() })
            .collect()
    }

    fn write(self, address: u32, data: &[u8]) {
        let target = self.pointer(address, data.len());
        for (index, byte) in data.iter().enumerate() {
            // SAFETY: come in `read`.
            unsafe { target.add(index).write_volatile(*byte) };
        }
    }

    fn word(self, address: u32) -> u32 {
        u32::from_le_bytes(self.read(address, 4).try_into().unwrap())
    }
}

/// Che cosa non funziona.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fault {
    #[default]
    None,
    /// Nessun registro risponde, come in una scheda tolta.
    Absent,
    /// L'alimentazione non segue i comandi.
    Power,
    Efuse,
    /// Il programma arriva alterato.
    Checksum,
    /// Il programma non parte.
    Silent,
}

#[derive(Debug)]
pub struct Simulated {
    registers: Vec<u8>,
    components: [u32; 256],
    antenna: HashMap<u32, u32>,
    pub efuse: Vec<u8>,
    transmit: Vec<u8>,
    /// Programma ricevuto, per indirizzo.
    pub program: HashMap<u32, u8>,
    pub shared: Shared,
    pub sent: Vec<Sent>,
    /// Comandi brevi.
    pub commands: Vec<[u8; 8]>,
    pub fault: Fault,
    /// Registri scritti: byte, posizione e valore.
    pub log: Vec<(u8, u16, u32)>,
    /// Microsecondi di attesa.
    pub time: u64,
}

impl Simulated {
    pub fn new(shared: Shared, efuse: Vec<u8>) -> Self {
        let mut card = Self {
            registers: vec![0; SIZE],
            components: [0; 256],
            antenna: HashMap::new(),
            efuse,
            transmit: vec![0; TRANSMIT_MEMORY],
            program: HashMap::new(),
            shared,
            sent: Vec::new(),
            commands: Vec::new(),
            fault: Fault::None,
            log: Vec::new(),
            time: 0,
        };
        card.set(0x100, 0xea);
        card.set(0x06, 0x02);
        card.set(0xf1, 0x30);
        // Valori di partenza, per vedere quali bit cambiano.
        for offset in (0x400..0x700).chain(0x800..0x1000) {
            card.registers[offset] = (offset * 37 / 4) as u8;
        }
        card
    }

    fn set(&mut self, offset: usize, value: u8) {
        self.registers[offset] = value;
    }

    fn word(&self, offset: u16) -> u32 {
        let offset = usize::from(offset);
        u32::from_le_bytes(self.registers[offset..offset + 4].try_into().unwrap())
    }

    fn put(&mut self, offset: u16, value: u32) {
        let offset = usize::from(offset);
        self.registers[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn read(&mut self, offset: u16, length: usize) -> u32 {
        if self.fault == Fault::Absent {
            return u32::MAX >> (32 - length * 8);
        }
        let start = offset & !3;
        let word = match start {
            0x1700 => self.word(start) | 1 << 29,
            0x2800..0x2c00 => self.components[usize::from(start - 0x2800) / 4],
            _ => self.word(start),
        };
        let shift = u32::from(offset & 3) * 8;
        word >> shift & (u32::MAX >> (32 - length * 8))
    }

    fn write(&mut self, offset: u16, value: u32, length: usize) {
        assert!(
            usize::from(offset).is_multiple_of(length),
            "accesso non allineato"
        );
        self.log.push((length as u8, offset, value));
        if self.fault == Fault::Absent {
            return;
        }
        let start = offset & !3;
        let before = self.word(start);
        for (index, byte) in (usize::from(offset)..).zip(&value.to_le_bytes()[..length]) {
            self.registers[index] = *byte;
        }
        let word = self.word(start);
        self.react(start, offset, before, word);
    }

    fn react(&mut self, start: u16, offset: u16, before: u32, word: u32) {
        match start {
            0x04 => {
                // L'accensione e lo spegnimento finiscono da soli.
                let state = self.registers[5];
                if self.fault == Fault::Power {
                    return;
                }
                if state & 1 != 0 {
                    self.set(0x100, 0);
                } else if state & 2 != 0 {
                    self.set(0x100, 0xea);
                    self.put(0x80, 0);
                }
                self.set(5, state & !3);
                let ready = self.registers[6] | 2;
                self.set(6, ready);
            }
            0x30 if word & 1 << 31 == 0 && self.fault != Fault::Efuse => {
                let address = (word >> 8 & 0x3ff) as usize;
                let byte = self.efuse.get(address).copied().unwrap_or(0xff);
                self.put(0x30, word & !0xff | u32::from(byte) | 1 << 31);
            }
            0x204 if offset == 0x204 && word & 1 << 15 != 0 => self.put(0x204, word & !(1 << 15)),
            0x380 if offset == 0x383 => {
                self.set(0x383, (word >> 24) as u8 & !0x10);
                self.take_part();
            }
            0x208 => self.put(0x208, word & !1),
            0x3f8 => self.put(0x3f8, word & !(1 << 5)),
            0x39c => {
                self.put(0x39c, 0);
                for queue in QUEUES {
                    self.put(queue[2], 0);
                }
                self.put(0x3b4, 0);
            }
            0x1204 | 0x1200 => {}
            0x1208 if word & 1 << 31 != 0 => self.copy(word),
            0x00 | 0x1c | 0x80 => self.run(),
            0x1700 => {
                let register = word & 0xffff;
                if word >> 30 == 3 {
                    let value = self.word(0x1704);
                    self.antenna.insert(register, value);
                } else {
                    let value = self.antenna.get(&register).copied().unwrap_or(0x1234_5600);
                    self.put(0x1708, value);
                }
            }
            0x1d0..0x1e0 => {
                let more = self.word(start + 0x20);
                let mut command = [0; 8];
                command[..4].copy_from_slice(&word.to_le_bytes());
                command[4..].copy_from_slice(&more.to_le_bytes());
                self.commands.push(command);
            }
            0xc90 => self.components[(word >> 20) as usize & 0xff] = word & 0xf_ffff,
            // Un bit scritto a uno si azzera.
            0xb4 | 0xbc | 0x10bc => self.put(start, before & !word),
            0x3b4 => self.put(start, before & 0xffff_0000 | word & 0xffff),
            _ => {
                if let Some(index) = QUEUES.iter().position(|queue| queue[2] == start) {
                    self.take(index);
                }
            }
        }
    }

    /// Prende una parte del programma dalla coda degli annunci.
    fn take_part(&mut self) {
        let entry = self.word(0x308);
        let entry = [0, 4, 8, 12].map(|offset| self.shared.word(entry + offset));
        assert!(entry[0] >> 31 != 0, "il posto non è della scheda");
        let mut data = self.shared.read(entry[1], entry[0] as usize & 0xffff);
        data.extend(self.shared.read(entry[3], entry[2] as usize & 0xffff));
        let units = (entry[0] >> 16 & 0x7fff) as usize;
        assert_eq!(units, data.len().div_ceil(128));
        let page = (self.word(0x204) & 0xfff) as usize * 128;
        self.transmit[page..page + data.len()].copy_from_slice(&data);
        let value = self.word(0x204);
        self.put(0x204, value | 1 << 15);
    }

    /// Copia tra le memorie della scheda.
    fn copy(&mut self, control: u32) {
        let from = (self.word(0x1200) - 0x1878_0000) as usize;
        let to = self.word(0x1204);
        for index in 0..control & 0x3_ffff {
            let byte = self.transmit[from + index as usize];
            self.program.insert(to + index, byte);
        }
        let mut result = control & !(1 << 31 | 1 << 27);
        if self.fault == Fault::Checksum {
            result |= 1 << 27;
        }
        self.put(0x1208, result);
    }

    /// Avvia il processore interno, se tutto è pronto.
    fn run(&mut self) {
        let state = self.word(0x80);
        let is_enabled = self.registers[0x1d] & 1 != 0 && self.registers[3] & 4 != 0;
        if is_enabled && state & 0x7fff == 0x4078 && self.fault != Fault::Silent {
            self.put(0x80, state | 0xc078);
            if self.registers[0x1a0] == 0xfd {
                self.registers[0x1a0..0x1b0].fill(0);
                self.set(0x1a0, 0x19);
            }
        }
    }

    /// Prende i messaggi aggiunti a una coda.
    fn take(&mut self, index: usize) {
        let [address, count, position] = QUEUES[index];
        let count = self.read(count, 2) as usize;
        let value = self.word(position);
        let last = value as usize & 0xfff;
        let mut next = (value >> 16) as usize & 0xfff;
        assert!(last < count, "posizione fuori dalla coda");
        while next != last {
            let entry = self.word(address) + next as u32 * 16;
            let entry = [0, 4, 8, 12].map(|offset| self.shared.word(entry + offset));
            let description = self.shared.read(entry[1], entry[0] as usize & 0xffff);
            let data = self.shared.read(entry[3], entry[2] as usize & 0xffff);
            let units = (entry[0] >> 16) as usize;
            assert_eq!(units, (description.len() + data.len()).div_ceil(128));
            // Una calibrazione finisce subito.
            if index == 2 && data.get(2) == Some(&0x0e) {
                self.components[8] = 0xa_bcde;
            }
            self.sent.push(Sent {
                queue: index,
                description,
                data,
            });
            next = (next + 1) % count;
        }
        self.put(position, last as u32 | (last as u32) << 16);
    }

    /// Consegna dei byte ricevuti, informazioni comprese. Falso se non c'è posto.
    pub fn deliver(&mut self, bytes: &[u8]) -> bool {
        let count = self.word(0x380) >> 16 & 0xfff;
        let value = self.word(0x3b4);
        let next = value >> 16 & 0xfff;
        if (next + 1) % count == value & 0xfff {
            return false;
        }
        let entry = self.word(0x338) + next * 8;
        let length = self.shared.word(entry) as usize;
        assert!(bytes.len() <= length);
        self.shared.write(self.shared.word(entry + 4), bytes);
        self.put(0x3b4, value & 0xffff | ((next + 1) % count) << 16);
        true
    }

    /// Cambia la posizione dichiarata dalla scheda, anche con un valore impossibile.
    pub fn disturb(&mut self, offset: u16, value: u32) {
        self.put(offset, value);
    }
}

impl Bus for Simulated {
    fn read8(&mut self, offset: u16) -> u8 {
        self.read(offset, 1) as u8
    }

    fn read16(&mut self, offset: u16) -> u16 {
        self.read(offset, 2) as u16
    }

    fn read32(&mut self, offset: u16) -> u32 {
        self.read(offset, 4)
    }

    fn write8(&mut self, offset: u16, value: u8) {
        self.write(offset, value.into(), 1);
    }

    fn write16(&mut self, offset: u16, value: u16) {
        self.write(offset, value.into(), 2);
    }

    fn write32(&mut self, offset: u16, value: u32) {
        self.write(offset, value, 4);
    }

    fn pause(&mut self, microseconds: u32) {
        self.time += u64::from(microseconds);
    }
}
