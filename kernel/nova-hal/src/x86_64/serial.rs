//! Porta seriale compatibile con il 16550, solo in uscita e senza interrupt.

use core::fmt;

use super::port;

const COM1: u16 = 0x3f8;

const DATA: u16 = 0;
const INTERRUPT_ENABLE: u16 = 1;
const FIFO_CONTROL: u16 = 2;
const LINE_CONTROL: u16 = 3;
const MODEM_CONTROL: u16 = 4;
const LINE_STATUS: u16 = 5;

/// Bit di `LINE_STATUS`: il trasmettitore accetta un altro byte.
const TRANSMIT_EMPTY: u8 = 1 << 5;
/// Letture dello stato prima di rinunciare a un byte: un dispositivo guasto o assente non deve
/// bloccare il kernel.
const MAX_POLLS: u32 = 100_000;

/// La prima porta seriale. Non conserva alcuno stato, quindi anche la gestione dei panic può
/// usarla in qualunque momento.
#[derive(Clone, Copy, Debug)]
pub struct SerialPort(());

impl SerialPort {
    #[must_use]
    pub fn first() -> Self {
        Self(())
    }

    /// Imposta 115200 baud, 8 bit, nessuna parità, 1 bit di stop, senza interrupt.
    pub fn init(self) {
        self.write(INTERRUPT_ENABLE, 0);
        // Con il bit 7 attivo i primi due registri contengono il divisore della velocità.
        self.write(LINE_CONTROL, 0x80);
        self.write(DATA, 1);
        self.write(INTERRUPT_ENABLE, 0);
        self.write(LINE_CONTROL, 0x03);
        // Code attive e svuotate.
        self.write(FIFO_CONTROL, 0x07);
        // Segnali DTR e RTS: pronto a trasmettere.
        self.write(MODEM_CONTROL, 0x03);
    }

    fn send(self, byte: u8) {
        for _ in 0..MAX_POLLS {
            if self.read(LINE_STATUS) & TRANSMIT_EMPTY != 0 {
                self.write(DATA, byte);
                return;
            }
            core::hint::spin_loop();
        }
    }

    fn write(self, register: u16, value: u8) {
        // SAFETY: i registri di COM1 controllano solo la seriale, che qui non usa DMA né interrupt.
        unsafe { port::write(COM1 + register, value) };
    }

    fn read(self, register: u16) -> u8 {
        // SAFETY: come per la scrittura.
        unsafe { port::read(COM1 + register) }
    }
}

impl fmt::Write for SerialPort {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            if byte == b'\n' {
                self.send(b'\r');
            }
            self.send(byte);
        }
        Ok(())
    }
}
