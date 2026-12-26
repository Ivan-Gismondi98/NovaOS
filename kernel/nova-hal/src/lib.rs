//! Accesso all'hardware per il kernel di NOVA OS.
//!
//! Qui sta il codice che dipende dal processore; il kernel usa solo i nomi esportati da questo
//! file, uguali per ogni architettura. Oggi esiste soltanto x86-64.

#![no_std]

use core::fmt;

#[cfg(target_arch = "x86_64")]
mod x86_64;
#[cfg(target_arch = "x86_64")]
pub use x86_64::{Exception, SerialPort, cpu_info, exit_emulator, halt, init, provoke};

#[cfg(not(target_arch = "x86_64"))]
compile_error!("nova-hal supporta solo x86-64");

/// Esito di una prova, comunicato all'emulatore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure,
}

/// Errore del processore da provocare in una prova.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Punto di interruzione: l'unico da cui l'esecuzione può riprendere.
    Breakpoint,
    DivideByZero,
    InvalidInstruction,
    /// Accesso a un indirizzo non rappresentabile.
    InvalidAddress,
    /// Lettura di memoria non mappata.
    UnmappedMemory,
    /// Scrittura nel codice del kernel.
    WriteToCode,
    /// Esecuzione di dati.
    ExecuteData,
    StackOverflow,
}

/// Descrizione del processore, letta dal processore stesso.
#[derive(Clone, Copy)]
pub struct CpuInfo {
    vendor: [u8; 12],
    model: [u8; 48],
}

impl fmt::Display for CpuInfo {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_text(formatter, &self.vendor)?;
        formatter.write_str(", ")?;
        write_text(formatter, &self.model)
    }
}

/// Scrive un testo di lunghezza fissa fino al primo zero, senza spazi iniziali e finali. In una
/// macchina virtuale il contenuto è scelto dall'esterno: si mostrano solo caratteri stampabili.
fn write_text(formatter: &mut fmt::Formatter<'_>, bytes: &[u8]) -> fmt::Result {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    let text = bytes[..end].trim_ascii();
    if text.is_empty() {
        return formatter.write_str("sconosciuto");
    }
    for byte in text {
        let shown = if matches!(byte, b' '..=b'~') {
            *byte
        } else {
            b'?'
        };
        fmt::Write::write_char(formatter, char::from(shown))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::string::ToString;

    use super::*;

    #[test]
    fn cpu_text_is_cleaned() {
        let mut info = CpuInfo {
            vendor: *b"Genuine\x1bIntl",
            model: [0; 48],
        };
        assert_eq!(info.to_string(), "Genuine?Intl, sconosciuto");
        info.model[..10].copy_from_slice(b"  CPU 1  \0");
        assert_eq!(info.to_string(), "Genuine?Intl, CPU 1");
    }
}
