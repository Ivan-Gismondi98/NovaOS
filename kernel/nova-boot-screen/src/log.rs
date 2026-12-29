//! Ultimi messaggi del kernel, conservati per mostrarli sullo schermo.

use core::str;
use core::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

/// Bastano per riempire più volte uno schermo.
const SIZE: usize = 16 * 1024;

/// Scrive uno alla volta; si può leggere in ogni momento, anche se chi scriveva si è fermato a metà.
pub struct Log {
    bytes: [AtomicU8; SIZE],
    /// Byte scritti dall'inizio: i più vecchi sono stati sostituiti.
    count: AtomicUsize,
}

impl Log {
    #[expect(clippy::new_without_default, reason = "serve in una variabile statica")]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [const { AtomicU8::new(0) }; SIZE],
            count: AtomicUsize::new(0),
        }
    }

    pub fn push(&self, text: &str) {
        let start = self.count.load(Ordering::Relaxed);
        for (index, byte) in text.bytes().enumerate() {
            self.bytes[start.wrapping_add(index) % SIZE].store(byte, Ordering::Relaxed);
        }
        self.count
            .store(start.wrapping_add(text.len()), Ordering::Release);
    }

    /// Copia in `buffer` la parte finale, da un carattere intero, e la restituisce.
    pub fn tail<'a>(&self, buffer: &'a mut [u8]) -> &'a str {
        let count = self.count.load(Ordering::Acquire);
        let length = buffer.len().min(count).min(SIZE);
        let buffer = &mut buffer[..length];
        for (index, byte) in buffer.iter_mut().enumerate() {
            *byte = self.bytes[(count - length + index) % SIZE].load(Ordering::Relaxed);
        }
        let is_inside = |byte: &&u8| **byte & 0xc0 == 0x80;
        let start = buffer.iter().take_while(is_inside).count();
        let buffer: &'a [u8] = &buffer[start..];
        match str::from_utf8(buffer) {
            Ok(text) => text,
            // Una scrittura interrotta: resta ciò che la precede.
            Err(error) => str::from_utf8(&buffer[..error.valid_up_to()]).unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_messages_remain() {
        let log = Log::new();
        let mut buffer = [0; 8];
        assert_eq!(log.tail(&mut buffer), "");
        log.push("uno\n");
        assert_eq!(log.tail(&mut buffer), "uno\n");
        log.push("è già\n");
        // Il taglio cade dentro alla prima lettera, che va scartata.
        let mut buffer = [0; 7];
        assert_eq!(log.tail(&mut buffer), " già\n");
        for _ in 0..SIZE {
            log.push("riga ripetuta\n");
        }
        let mut buffer = [0; 2 * SIZE];
        let text = log.tail(&mut buffer);
        assert!(text.len() == SIZE && text.ends_with("ripetuta\nriga ripetuta\n"));
    }
}
