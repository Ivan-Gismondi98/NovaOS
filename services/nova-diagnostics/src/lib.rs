//! Resoconto locale sullo stato del computer: quali dispositivi il sistema sa usare, quali servizi sono
//! partiti e perché gli altri no.
//!
//! È testo che una persona può leggere per intero prima di decidere se mostrarlo a qualcuno. **Non contiene
//! nomi di utenti, file, indirizzi, numeri di serie o identificatori di dischi**, e nessuno lo invia.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// Cartella e nome del resoconto nel volume dei dati.
pub const FOLDER: &str = "diagnostica";
pub const FILE: &str = "sistema.txt";
/// Nella stessa cartella, l'ultimo aggiornamento fallito già segnalato: un numero, scritto come testo.
pub const REPORTED_FAILURE: &str = "aggiornamento-fallito.txt";
/// Un nome più lungo si interrompe.
const MAX_NAME: usize = 64;

#[derive(Debug)]
pub struct Report {
    /// Versione del sistema, e se è ancora in prova. Assente se sul disco non ce ne sono due.
    pub version: Option<([u32; 3], bool)>,
    /// Data di avvio, già scritta come testo.
    pub started: String,
    pub processor: String,
    /// Byte di memoria a disposizione dei programmi.
    pub memory: u64,
    pub devices: Vec<Device>,
    pub services: Vec<Service>,
}

#[derive(Clone, Debug)]
pub struct Device {
    /// Codici PCI di produttore e modello, classe e sottoclasse.
    pub vendor: u16,
    pub model: u16,
    pub class: [u8; 2],
    /// Nome del driver. Assente se il sistema non sa usare il dispositivo.
    pub driver: Option<&'static str>,
}

#[derive(Debug)]
pub struct Service {
    pub name: String,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Started,
    /// Serve un dispositivo che manca, o che il sistema non sa usare.
    NoDevice,
    /// La dichiarazione è errata, o manca qualcosa da cui dipende.
    Excluded,
}

/// Toglie da un testo ciò che potrebbe confondere chi legge: ogni voce resta su una riga.
fn clean(text: &str) -> impl fmt::Display {
    let is_plain = |character: &char| !character.is_control();
    let text: String = text.chars().filter(is_plain).take(MAX_NAME).collect();
    String::from(text.trim())
}

fn class_name(class: [u8; 2]) -> &'static str {
    match class {
        [0x01, _] => "disco",
        [0x02, _] => "rete",
        [0x03, _] => "schermo",
        [0x04, _] => "audio",
        [0x06, _] => "collegamento interno",
        [0x09, _] => "input",
        [0x0c, 0x03] => "USB",
        [0x0c, _] => "bus",
        [0x0d, _] => "senza fili",
        _ => "altro",
    }
}

impl fmt::Display for Report {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(formatter, "NOVA OS, diagnostica locale\n")?;
        if let Some(([major, minor, patch], is_trial)) = self.version {
            let note = if is_trial { ", in prova" } else { "" };
            writeln!(formatter, "Versione: {major}.{minor}.{patch}{note}")?;
        }
        writeln!(formatter, "Avvio: {}", clean(&self.started))?;
        writeln!(formatter, "Processore: {}", clean(&self.processor))?;
        writeln!(
            formatter,
            "Memoria per i programmi: {} MiB",
            self.memory >> 20
        )?;

        writeln!(formatter, "\nDispositivi")?;
        for device in &self.devices {
            // Collegano gli altri: non hanno bisogno di un driver.
            let missing = if device.class[0] == 0x06 {
                "nessun driver necessario"
            } else {
                "NESSUN DRIVER"
            };
            writeln!(
                formatter,
                "- {:04x}:{:04x}, {}: {}",
                device.vendor,
                device.model,
                class_name(device.class),
                device.driver.unwrap_or(missing)
            )?;
        }

        writeln!(formatter, "\nServizi")?;
        for service in &self.services {
            let state = match service.state {
                State::Started => "avviato",
                State::NoDevice => "escluso, manca un dispositivo utilizzabile",
                State::Excluded => "ESCLUSO, dichiarazione errata o dipendenza mancante",
            };
            writeln!(formatter, "- {}: {state}", clean(&service.name))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use super::*;

    #[test]
    fn the_report_is_readable() {
        let device = |vendor, model, class, driver| Device {
            vendor,
            model,
            class,
            driver,
        };
        let service = |name: &str, state| Service {
            name: name.into(),
            state,
        };
        let report = Report {
            version: Some(([1, 2, 3], true)),
            started: "2026-12-26T01:02:03Z".into(),
            processor: "  Processore\n- falso: avviato ".into(),
            memory: 200 << 20,
            devices: vec![
                device(0x8086, 0x29c0, [6, 0], None),
                device(0x1af4, 0x1042, [1, 0], Some("nova-disk-driver")),
                device(0x10de, 0x1234, [3, 0], None),
            ],
            services: vec![
                service("registro", State::Started),
                service("audio", State::NoDevice),
                service("errato", State::Excluded),
            ],
        };
        let expected = "\
NOVA OS, diagnostica locale

Versione: 1.2.3, in prova
Avvio: 2026-12-26T01:02:03Z
Processore: Processore- falso: avviato
Memoria per i programmi: 200 MiB

Dispositivi
- 8086:29c0, collegamento interno: nessun driver necessario
- 1af4:1042, disco: nova-disk-driver
- 10de:1234, schermo: NESSUN DRIVER

Servizi
- registro: avviato
- audio: escluso, manca un dispositivo utilizzabile
- errato: ESCLUSO, dichiarazione errata o dipendenza mancante
";
        assert_eq!(report.to_string(), expected);
    }

    #[test]
    fn long_names_are_cut() {
        assert_eq!(clean(&"è".repeat(500)).to_string().chars().count(), 64);
    }
}
