//! Lettura dei servizi dichiarati sul disco.
//!
//! Ogni servizio ha una cartella con il proprio nome, che contiene [`FILE`] e [`PROGRAM`]. Le righe
//! hanno la forma `chiave = valore`; quelle vuote o che iniziano con `#` si ignorano. Una chiave
//! sconosciuta è un errore: potrebbe essere un limite scritto male, che altrimenti non varrebbe.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;

use nova_file_protocol::Access;
use nova_supervision::{Activation, Definition, Priority, Restart};

/// File con la dichiarazione.
pub const FILE: &str = "servizio.txt";
/// File con il programma.
pub const PROGRAM: &str = "programma";
/// Byte di una dichiarazione.
pub const MAX_LENGTH: usize = 4096;
/// Dispositivo e cartelle arrivano al servizio in un solo messaggio, che trasporta 4 handle.
pub const MAX_RESOURCES: usize = 4;
/// Thread di un servizio che non ne dichiara il numero.
const DEFAULT_THREADS: u32 = 8;
/// Percentuale di un processore che si può dichiarare: più di quanti il sistema ne può usare.
const MAX_PROCESSOR: u32 = 6400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration<'a> {
    pub definition: Definition<'a>,
    /// Pagine che si aggiungono solo se il computer ne ha molte: vedere [`Self::add_optional`].
    pub optional_pages: u64,
    /// Dispositivi di cui il servizio riceve i driver, prima delle cartelle.
    pub devices: Vec<Device>,
    /// Cartelle del volume di sistema consegnate al servizio, nell'ordine in cui sono scritte.
    pub folders: Vec<(Access, &'a str)>,
}

/// Parte delle pagine di tutto il sistema che un servizio può ricevere in più: un ottavo.
const OPTIONAL_SHARE: u64 = 8;

/// Tipo di dispositivo che si può affidare a un servizio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// Scheda di rete con il cavo. Il servizio funziona anche con una sola scheda Wi-Fi.
    Network,
    /// Scheda Wi-Fi.
    Wifi,
    /// Scheda audio.
    Audio,
    /// Tastiere, mouse e schermi tattili. Sono una risorsa sola, anche quando non ce ne sono: il servizio
    /// funziona comunque.
    Input,
    /// Scheda grafica, con tutti i suoi schermi.
    Screen,
    /// Appunti del computer che ospita NOVA OS in una macchina virtuale. Sono una risorsa sola, anche quando non ci sono: il
    /// servizio funziona comunque.
    HostText,
    /// Stato delle versioni del sistema, poi partizione di avvio e volume di quella non in esecuzione.
    Versions,
    /// Data del computer, che si può correggere.
    Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Riga, contata da 1, che non si può interpretare.
    Line(usize),
    /// Chiave ripetuta, alla riga indicata.
    Repeated(usize),
    /// Manca il numero di pagine.
    Pages,
    /// Un nome o un limite non è ammesso.
    Definition,
}

impl<'a> Declaration<'a> {
    pub fn parse(name: &'a str, text: &'a str) -> Result<Self, Error> {
        let mut definition = Definition::new(name, 0);
        definition.limits.threads = DEFAULT_THREADS;
        let mut optional_pages = 0;
        let mut devices = Vec::new();
        let mut folders = Vec::new();
        let mut keys = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let error = Error::Line(index + 1);
            let (key, value) = line.split_once('=').ok_or(error)?;
            let (key, value) = (key.trim_end(), value.trim_start());
            if key == "cartella" {
                if folders.len() == MAX_RESOURCES {
                    return Err(error);
                }
                folders.push(folder(value).ok_or(error)?);
                continue;
            }
            if keys.contains(&key) {
                return Err(Error::Repeated(index + 1));
            }
            keys.push(key);
            match key {
                "avvio" => {
                    definition.activation = match value {
                        "sistema" => Activation::AtStart,
                        "richiesta" => Activation::OnDemand,
                        _ => return Err(error),
                    }
                }
                "riavvio" => {
                    definition.restart = match value {
                        "errore" => Restart::OnFailure,
                        "mai" => Restart::Never,
                        _ => return Err(error),
                    }
                }
                "pagine" => definition.pages = value.parse().map_err(|_| error)?,
                "pagine-facoltative" => optional_pages = value.parse().map_err(|_| error)?,
                "stack" => definition.stack_pages = value.parse().map_err(|_| error)?,
                "thread" => definition.limits.threads = positive(value, u32::MAX).ok_or(error)?,
                "processore" => {
                    let percent = positive(value, MAX_PROCESSOR).ok_or(error)?;
                    definition.limits.processor = percent * 10;
                }
                "priorita" => {
                    definition.limits.priority = match value {
                        "ordinaria" => Priority::Inherited,
                        "secondo-piano" => Priority::Background,
                        "riposo" => Priority::Idle,
                        "tempo-reale" => Priority::Realtime,
                        _ => return Err(error),
                    }
                }
                "risposta" => definition.response_limit = value.parse().map_err(|_| error)?,
                "dipendenze" => definition.dependencies = value,
                "dispositivo" => {
                    for name in value.split(' ') {
                        let device = match name {
                            "rete" => Device::Network,
                            "wifi" => Device::Wifi,
                            "audio" => Device::Audio,
                            "input" => Device::Input,
                            "schermo" => Device::Screen,
                            "appunti" => Device::HostText,
                            "versioni" => Device::Versions,
                            "orologio" => Device::Clock,
                            _ => return Err(error),
                        };
                        if devices.contains(&device) {
                            return Err(error);
                        }
                        devices.push(device);
                    }
                }
                _ => return Err(error),
            }
        }
        let resources = folders.len() + devices.len();
        definition.has_resources = resources > 0;
        if definition.pages == 0 {
            return Err(Error::Pages);
        }
        if resources > MAX_RESOURCES || !definition.is_valid() {
            return Err(Error::Definition);
        }
        Ok(Self {
            definition,
            optional_pages,
            devices,
            folders,
        })
    }

    /// Aggiunge le pagine facoltative, se sono poche rispetto alle `limit` di tutto il sistema.
    pub fn add_optional(&mut self, limit: u64) {
        if self.optional_pages <= limit / OPTIONAL_SHARE {
            self.definition.pages = self.definition.pages.saturating_add(self.optional_pages);
        }
    }
}

/// Numero da 1 a `limit`.
fn positive(value: &str, limit: u32) -> Option<u32> {
    let value = value.parse().ok()?;
    (1..=limit).contains(&value).then_some(value)
}

/// Diritti e percorso, che può contenere spazi. Un percorso vuoto indicherebbe l'intero volume.
fn folder(value: &str) -> Option<(Access, &str)> {
    let (access, path) = value.split_once(' ')?;
    let access = match access {
        "lettura" => Access::READ,
        "scrittura" => Access::ALL,
        _ => return None,
    };
    let path = path.trim_start();
    (!path.is_empty()).then_some((access, path))
}

/// Motivo per cui un servizio non può partire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exclusion {
    /// Dipende da un servizio che manca o è escluso, da se stesso o da un ciclo.
    Dependency,
    /// Con quelli già scelti supererebbe le pagine disponibili.
    Memory,
}

/// Servizi che possono partire, in un ordine in cui ognuno segue le proprie dipendenze, e quelli
/// esclusi. Insieme i primi occupano al massimo `pages` pagine. Una dipendenza facoltativa conta solo per
/// l'ordine.
#[must_use]
pub fn select(
    services: &[Definition<'_>],
    mut pages: u64,
) -> (Vec<usize>, Vec<(usize, Exclusion)>) {
    let mut selected: Vec<usize> = Vec::with_capacity(services.len());
    let mut excluded = Vec::new();
    let mut remaining: Vec<usize> = (0..services.len()).collect();
    // Falso quando chi resta attende solo servizi che non possono partire prima.
    let mut awaits_optional = true;
    loop {
        let waiting = remaining.clone();
        remaining.retain(|index| {
            let service = &services[*index];
            let contains =
                |list: &[usize], name| list.iter().any(|one| services[*one].name == name);
            let is_blocked = service.dependencies().any(|other| match other.is_optional {
                true => awaits_optional && contains(&waiting, other.name),
                false => !contains(&selected, other.name),
            });
            if is_blocked {
                return true;
            }
            awaits_optional = true;
            match pages.checked_sub(service.pages) {
                Some(rest) => {
                    pages = rest;
                    selected.push(*index);
                }
                None => excluded.push((*index, Exclusion::Memory)),
            }
            false
        });
        if remaining.len() == waiting.len() {
            if !awaits_optional {
                break;
            }
            awaits_optional = false;
        }
    }
    let remaining = remaining.into_iter();
    excluded.extend(remaining.map(|index| (index, Exclusion::Dependency)));
    (selected, excluded)
}

#[cfg(test)]
mod tests {
    use nova_supervision::Limits;

    use super::*;

    #[test]
    fn a_complete_declaration_is_read() {
        let text = "# Servizio di prova\n\navvio = richiesta\nriavvio=mai\r\n  pagine = 300\n\
                    stack = 20\nthread = 3\nprocessore = 25\npriorita = secondo-piano\nrisposta = 5000\ndipendenze = registro utenti\n\
                    dispositivo = rete\ncartella = scrittura dati/con spazi\ncartella = lettura programmi";
        let declaration = Declaration::parse("prova", text).unwrap();
        assert_eq!(
            declaration.definition,
            Definition {
                activation: Activation::OnDemand,
                restart: Restart::Never,
                has_resources: true,
                stack_pages: 20,
                limits: Limits {
                    threads: 3,
                    processor: 250,
                    priority: Priority::Background,
                },
                response_limit: 5000,
                dependencies: "registro utenti",
                ..Definition::new("prova", 300)
            }
        );
        assert_eq!(declaration.devices, [Device::Network]);
        let folders = [(Access::ALL, "dati/con spazi"), (Access::READ, "programmi")];
        assert_eq!(declaration.folders, folders);
    }

    #[test]
    fn devices_keep_their_order() {
        let text = "pagine = 1\ndispositivo = schermo input\ncartella = lettura a";
        let declaration = Declaration::parse("prova", text).unwrap();
        assert_eq!(declaration.devices, [Device::Screen, Device::Input]);
        assert!(declaration.definition.has_resources);
        let text = alloc::format!("{text}\ncartella = lettura b\ncartella = lettura c");
        assert_eq!(Declaration::parse("prova", &text), Err(Error::Definition));
    }

    #[test]
    fn omitted_values_have_defaults() {
        let declaration = Declaration::parse("prova", "pagine = 1\ndipendenze =").unwrap();
        let mut definition = Definition::new("prova", 1);
        definition.limits.threads = DEFAULT_THREADS;
        assert_eq!(declaration.definition, definition);
        assert!(declaration.folders.is_empty() && declaration.devices.is_empty());
    }

    #[test]
    fn optional_pages_need_a_large_memory() {
        let text = "pagine = 10\npagine-facoltative = 100";
        for (limit, expected) in [(0, 10), (799, 10), (800, 110)] {
            let mut declaration = Declaration::parse("prova", text).unwrap();
            declaration.add_optional(limit);
            assert_eq!(declaration.definition.pages, expected);
        }
        // Da sole non bastano.
        let error = Declaration::parse("prova", "pagine-facoltative = 100").unwrap_err();
        assert_eq!(error, Error::Pages);
    }

    #[test]
    fn mistakes_are_refused() {
        for line in [
            "pagine",
            "Pagine = 1",
            "pagine = -1",
            "pagine = 1 000",
            "risposta = 70000",
            "avvio = subito",
            "riavvio = sempre",
            "limite = 3",
            "thread = 0",
            "processore = 0",
            "processore = 6401",
            "priorita = massima",
            "dispositivo = disco",
            "dispositivo =",
            "dispositivo = rete rete",
            "cartella = dati",
            "cartella = tutto dati",
            "cartella = lettura ",
        ] {
            let text = alloc::format!("\n{line}\n");
            assert_eq!(
                Declaration::parse("prova", &text),
                Err(Error::Line(2)),
                "{line}"
            );
        }
        let parse = |text| Declaration::parse("prova", text).unwrap_err();
        assert_eq!(parse("pagine = 1\npagine = 2"), Error::Repeated(2));
        assert_eq!(parse(""), Error::Pages);
        assert_eq!(parse("pagine = 1\nrisposta = 1"), Error::Definition);
        assert_eq!(parse("pagine = 1\ndipendenze = a  b"), Error::Definition);
        assert_eq!(parse(&"cartella = lettura a\n".repeat(5)), Error::Line(5));
        let mut text = "cartella = lettura a\n".repeat(4);
        text += "dispositivo = rete\npagine = 1";
        assert_eq!(Declaration::parse("prova", &text), Err(Error::Definition));
        assert_eq!(
            Declaration::parse("Prova", "pagine = 1"),
            Err(Error::Definition)
        );
    }

    #[test]
    fn dependencies_come_first() {
        let service = |name, dependencies| Definition {
            dependencies,
            ..Definition::new(name, 1)
        };
        let services = [
            service("sessioni", "utenti registro"),
            service("utenti", "registro"),
            service("registro", ""),
            service("ciclo-a", "ciclo-b"),
            service("ciclo-b", "ciclo-a"),
            service("solo", "solo"),
            service("orfano", "assente"),
            service("figlio", "orfano"),
            service("suoni", "audio? assente? orfano?"),
            service("audio", "registro"),
            service("giro-a", "giro-b?"),
            service("giro-b", "giro-a?"),
        ];
        let (selected, excluded) = select(&services, 100);
        // Chi attende solo un servizio escluso, o un giro di attese, parte per ultimo.
        assert_eq!(selected, [2, 9, 1, 0, 8, 10, 11]);
        let expected = [3, 4, 5, 6, 7].map(|index| (index, Exclusion::Dependency));
        assert_eq!(excluded, expected);
        assert_eq!(select(&[], 0), (Vec::new(), Vec::new()));
    }

    #[test]
    fn pages_are_limited() {
        let services = [
            Definition::new("a", 60),
            Definition::new("b", u64::MAX),
            Definition {
                dependencies: "b",
                ..Definition::new("c", 1)
            },
            Definition::new("d", 40),
            Definition::new("e", 1),
        ];
        let (selected, excluded) = select(&services, 100);
        assert_eq!(selected, [0, 3]);
        let expected = [
            (1, Exclusion::Memory),
            (4, Exclusion::Memory),
            (2, Exclusion::Dependency),
        ];
        assert_eq!(excluded, expected);
    }
}
