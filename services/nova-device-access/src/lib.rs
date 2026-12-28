//! Schede che un amministratore ha autorizzato in modo permanente, e come si riconoscono.
//!
//! Una scheda è la stessa se coincidono il numero di serie e tutti i suoi dispositivi. Un numero di serie si può imitare:
//! serve a non chiedere di nuovo, non a dimostrare chi ha costruito la scheda. Per questo la sua memoria resta isolata.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;
use core::fmt;

use nova_device_access_protocol::{Function, MAX_FUNCTIONS};

/// Cartella e nome dell'elenco nel volume dei dati.
pub const FOLDER: &str = "schede";
pub const FILE: &str = "autorizzate.txt";
/// Schede conservate, al massimo.
pub const MAX_KNOWN: usize = 64;
/// Byte dell'elenco più lungo.
pub const MAX_SIZE: usize = 16 << 10;
/// Prima riga, con la versione del formato.
const HEADER: &str = "nova-schede 1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub serial: u64,
    /// Secondi dal 1970 della conferma, zero se la data non era nota.
    pub added: u64,
    pub functions: Vec<Function>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registry {
    entries: Vec<Known>,
}

impl Registry {
    /// Legge l'elenco. `None` se una riga è errata: allora nessuna scheda è conosciuta.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.strip_suffix('\n')?.split('\n');
        if lines.next()? != HEADER {
            return None;
        }
        let mut registry = Self::default();
        for line in lines {
            let known = parse_line(line)?;
            if registry.find(known.serial, &known.functions).is_some() || !registry.add(known) {
                return None;
            }
        }
        Some(registry)
    }

    #[must_use]
    pub fn entries(&self) -> &[Known] {
        &self.entries
    }

    #[must_use]
    pub fn find(&self, serial: u64, functions: &[Function]) -> Option<&Known> {
        let mut entries = self.entries.iter();
        entries.find(|known| known.serial == serial && known.functions == functions)
    }

    /// Falso se non c'è più posto.
    pub fn add(&mut self, known: Known) -> bool {
        self.remove(known.serial);
        if self.entries.len() == MAX_KNOWN {
            return false;
        }
        self.entries.push(known);
        true
    }

    /// Falso se non c'era.
    pub fn remove(&mut self, serial: u64) -> bool {
        let count = self.entries.len();
        self.entries.retain(|known| known.serial != serial);
        self.entries.len() < count
    }
}

impl fmt::Display for Registry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(formatter, "{HEADER}")?;
        for known in &self.entries {
            write!(formatter, "{:016x} {}", known.serial, known.added)?;
            for function in &known.functions {
                write!(
                    formatter,
                    " {:04x}:{:04x}:{:02x}.{:02x}",
                    function.vendor, function.model, function.class, function.subclass
                )?;
            }
            writeln!(formatter)?;
        }
        Ok(())
    }
}

fn parse_line(line: &str) -> Option<Known> {
    let mut words = line.split(' ');
    let known = Known {
        serial: u64::from_str_radix(words.next()?, 16).ok()?,
        added: words.next()?.parse().ok()?,
        functions: words.map(parse_function).collect::<Option<_>>()?,
    };
    let is_valid = known.serial != 0 && (1..=MAX_FUNCTIONS).contains(&known.functions.len());
    is_valid.then_some(known)
}

fn parse_function(word: &str) -> Option<Function> {
    let (vendor, rest) = word.split_once(':')?;
    let (model, class) = rest.split_once(':')?;
    let (class, subclass) = class.split_once('.')?;
    Some(Function {
        vendor: u16::from_str_radix(vendor, 16).ok()?,
        model: u16::from_str_radix(model, 16).ok()?,
        class: u8::from_str_radix(class, 16).ok()?,
        subclass: u8::from_str_radix(subclass, 16).ok()?,
    })
}

/// Numero di serie di un dispositivo PCI Express, se ne ha uno. `read` legge la configurazione alla posizione indicata.
pub fn serial(mut read: impl FnMut(u16) -> Option<u32>) -> Option<u64> {
    const FIRST: u16 = 0x100;
    const SERIAL_NUMBER: u16 = 3;
    let mut offset = FIRST;
    // Un elenco che si richiude su sé stesso finisce comunque.
    for _ in 0..(0x1000 - FIRST) / 8 {
        let header = read(offset)?;
        if header as u16 == SERIAL_NUMBER && offset <= 0x1000 - 12 {
            let low = read(offset + 4)?;
            let high = read(offset + 8)?;
            let serial = u64::from(high) << 32 | u64::from(low);
            // Valori di chi non lo ha impostato.
            return (serial != 0 && serial != u64::MAX).then_some(serial);
        }
        // Un registro assente si legge come zero o come tutti uno.
        if header == 0 || header == u32::MAX {
            return None;
        }
        offset = (header >> 20) as u16 & !3;
        if offset < FIRST {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::ToString;
    use std::vec;

    use super::*;

    const NETWORK: Function = Function {
        vendor: 0x8086,
        model: 0x10d3,
        class: 2,
        subclass: 0,
    };

    fn known(serial: u64) -> Known {
        Known {
            serial,
            added: 1_766_000_000,
            functions: vec![NETWORK],
        }
    }

    #[test]
    fn the_list_survives_the_round_trip() {
        let mut registry = Registry::default();
        assert_eq!(registry.to_string(), "nova-schede 1\n");
        let mut double = known(7);
        double.functions.push(NETWORK);
        assert!(registry.add(known(u64::MAX - 1)) && registry.add(double.clone()));
        let text = registry.to_string();
        assert_eq!(
            text.lines().nth(1),
            Some("fffffffffffffffe 1766000000 8086:10d3:02.00")
        );
        assert_eq!(Registry::parse(&text), Some(registry.clone()));
        // Con un dispositivo in meno non è la stessa scheda.
        assert_eq!(registry.find(7, &[NETWORK]), None);
        assert_eq!(registry.find(7, &double.functions), Some(&double));
        assert!(registry.remove(7) && !registry.remove(7));
    }

    #[test]
    fn a_damaged_list_is_refused() {
        let line = "0000000000000007 1 8086:10d3:02.00";
        for text in [
            "".into(),
            "nova-schede 1".into(),
            "nova-schede 2\n".into(),
            std::format!("nova-schede 1\n{line}"),
            std::format!("nova-schede 1\n{line}\n{line}\n"),
            "nova-schede 1\n\n".into(),
            "nova-schede 1\n0000000000000000 1 8086:10d3:02.00\n".into(),
            "nova-schede 1\n0000000000000007 1\n".into(),
            "nova-schede 1\n0000000000000007 1 8086:10d3\n".into(),
            "nova-schede 1\n0000000000000007 1 8086:10d3:02.100\n".into(),
        ] {
            let text: std::string::String = text;
            assert_eq!(Registry::parse(&text), None, "{text}");
        }
    }

    #[test]
    fn the_list_has_a_limit() {
        let mut registry = Registry::default();
        for serial in 1..=MAX_KNOWN as u64 {
            let mut known = known(serial);
            known.functions = vec![NETWORK; MAX_FUNCTIONS];
            assert!(registry.add(known));
        }
        assert!(!registry.add(known(1000)));
        // La stessa scheda prende il posto di prima.
        assert!(registry.add(known(5)));
        assert!(registry.to_string().len() <= MAX_SIZE);
    }

    #[test]
    fn serial_numbers_are_found() {
        let read = |words: &'static [(u16, u32)]| {
            move |offset| {
                let mut words = words.iter();
                Some(words.find(|word| word.0 == offset).map_or(0, |word| word.1))
            }
        };
        let last = &[
            (0x100, 0x1401_0001),
            (0x140, 0x0001_0003),
            (0x144, 0xff56_4f4e),
            (0x148, 0x5254_00ff),
        ];
        assert_eq!(serial(read(last)), Some(0x5254_00ff_ff56_4f4e));
        // Assente, non impostato, elenco circolare e registri che non rispondono.
        assert_eq!(serial(read(&[(0x100, 0x0001_0001)])), None);
        assert_eq!(serial(read(&[(0x100, 0x0001_0003)])), None);
        assert_eq!(serial(read(&[(0x100, 0x1001_0001)])), None);
        assert_eq!(serial(|_| Some(u32::MAX)), None);
        assert_eq!(serial(|_| None), None);
    }
}
