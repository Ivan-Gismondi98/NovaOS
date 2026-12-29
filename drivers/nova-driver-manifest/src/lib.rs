//! Dichiarazione di un driver e protocollo del gestore dei dispositivi.
//!
//! La dichiarazione dice al gestore quali dispositivi il driver sa usare e di che cosa ha bisogno. Non
//! concede nulla da sola: il gestore la controlla e assegna solo ciò che contiene. **Formato e
//! protocollo sono provvisori.**

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

pub use nova_supervision::MAX_NAME;
use nova_supervision::is_valid_name;

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4456_0001;

/// Affida un dispositivo al gestore. Handle: il dispositivo. Dati: [`Addition`].
pub const ADD_DEVICE: u32 = 1;
/// Aggiunge un driver. Dati: due argomenti per il programma, su 8 byte ciascuno, e [`Manifest`].
/// Handle: il programma.
pub const ADD_DRIVER: u32 = 2;
/// Il gestore rinuncia a un driver che continua a interrompersi. Dati: ultimo esito, su 8 byte, e nome
/// del driver.
pub const ABANDONED: u32 = 3;
/// Chiede un canale verso un driver. Dati: quanti dispositivi con quel driver pronto saltare, su un byte, e
/// nome.
pub const CONNECT: u32 = 4;
/// Risposta a [`CONNECT`]. Handle: il canale. Dati: il numero del dispositivo, vedere [`Addition`].
pub const CONNECTED: u32 = 5;
/// Risposta a [`CONNECT`]: il driver non esiste o non è pronto.
pub const UNAVAILABLE: u32 = 6;
/// È pronto il driver di un dispositivo aggiunto in seguito, vedere [`Addition::is_late`]. Dati: su quattro byte zero la prima volta e uno le
/// successive, dopo un'interruzione, su altri quattro il numero del dispositivo, poi il nome del driver. Handle: un canale verso il driver, se si può averlo.
pub const ADDED: u32 = 7;
/// Un dispositivo è stato tolto dal computer, o restituito con [`RELEASE`], e nessuno lo usa più. Dati: quattro byte a zero, il suo numero e nome
/// del driver che lo usava; nessun nome se non ne aveva.
pub const REMOVED: u32 = 8;

/// Come [`CONNECT`], ma ignora i dispositivi aggiunti in seguito.
pub const CONNECT_FIXED: u32 = 9;

/// Chiede di lasciare un dispositivo, come se venisse tolto. Dati: il suo numero, su quattro byte. Alla fine arriva
/// [`REMOVED`], anche se il gestore non ha quel dispositivo.
pub const RELEASE: u32 = 15;

/// Il computer sta per sospendersi. Dal proprietario al gestore: ferma i driver, finché non arriva [`RESUME`], e alla
/// fine risponde [`SUSPENDED`]. Dal gestore a un driver: lascia il dispositivo e termina. Handle: un canale in cui il
/// driver mette i client da ritrovare al risveglio.
pub const SUSPEND: u32 = 16;
/// Il computer si è risvegliato, o non si è sospeso: i driver ripartono.
pub const RESUME: u32 = 17;
/// Risposta a [`SUSPEND`]: nessun driver è in esecuzione.
pub const SUSPENDED: u32 = 18;

/// Dati di [`ADD_DEVICE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Addition {
    /// Lo sceglie chi affida il dispositivo, per [`RELEASE`].
    pub number: u32,
    /// Chi lo affida vuole sapere quando è pronto, e non lo considera tra quelli presenti all'avvio.
    pub is_late: bool,
}

impl Addition {
    #[must_use]
    pub fn encode(self) -> [u8; 5] {
        let [a, b, c, d] = self.number.to_le_bytes();
        [a, b, c, d, self.is_late.into()]
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (number, is_late) = data.split_first_chunk()?;
        let is_late = match is_late {
            [0] => false,
            [1] => true,
            _ => return None,
        };
        Some(Self {
            number: u32::from_le_bytes(*number),
            is_late,
        })
    }
}

/// Primo messaggio del gestore a un driver. Handle: il dispositivo e, al risveglio del computer, il canale con i client
/// lasciati dal driver precedente, vedere [`SUSPEND`].
pub const DEVICE: u32 = 10;
/// Il driver ha preparato il dispositivo e accetta richieste.
pub const READY: u32 = 11;
/// Nuovo client. Handle: il canale.
pub const CLIENT: u32 = 12;
/// Il gestore controlla che il driver risponda.
pub const PING: u32 = 13;
/// Risposta a [`PING`].
pub const PONG: u32 = 14;

/// Richieste con cui un driver consegna le proprie unità, per esempio i dischi, quando si possono collegare e togliere.
/// Ogni tipo di unità ha un protocollo proprio, che usa questi numeri.
pub mod removable {
    /// Chiede di sapere quando c'è un'unità nuova. Risposta: [`WATCHING`], oppure [`BUSY`].
    pub const WATCH: u32 = 1;
    /// Chiede un'unità che nessuno sta usando. Risposta: [`FOUND`] oppure [`NONE`].
    pub const TAKE: u32 = 2;

    /// Handle: un evento, segnalato per ogni unità nuova e subito se ce ne sono già.
    pub const WATCHING: u32 = 1;
    /// Handle: un canale verso l'unità.
    pub const FOUND: u32 = 2;
    pub const NONE: u32 = 3;
    /// Un altro client riceve già gli avvisi.
    pub const BUSY: u32 = 4;
    pub const REFUSED: u32 = 5;
}

/// Versione dell'interfaccia tra driver e sistema.
pub const FRAMEWORK: u16 = 1;

/// Architetture per cui un driver è compilato, un bit ciascuna.
pub mod architecture {
    pub const X86_64: u8 = 1 << 0;
    pub const AARCH64: u8 = 1 << 1;

    /// Quella per cui è compilato questo codice.
    pub const CURRENT: u8 = if cfg!(target_arch = "aarch64") {
        AARCH64
    } else {
        X86_64
    };
}

/// Come un dispositivo si presenta sul bus PCI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub vendor: u16,
    pub device: u16,
    pub class: u8,
    pub subclass: u8,
}

impl Identity {
    /// Dalle parole di configurazione alle posizioni 0 e 8.
    #[must_use]
    pub fn from_configuration(identifiers: u32, class: u32) -> Self {
        Self {
            vendor: identifiers as u16,
            device: (identifiers >> 16) as u16,
            class: (class >> 24) as u8,
            subclass: (class >> 16) as u8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    Model {
        vendor: u16,
        device: u16,
    },
    /// Tutti i dispositivi che seguono un'interfaccia comune.
    Class {
        class: u8,
        subclass: u8,
    },
}

pub const MAX_MATCHES: usize = 12;

/// Elenco per [`Manifest::devices`].
///
/// # Panics
///
/// Se i dispositivi sono più di [`MAX_MATCHES`].
#[must_use]
pub const fn matches<const COUNT: usize>(devices: [Match; COUNT]) -> [Option<Match>; MAX_MATCHES] {
    let mut list = [None; MAX_MATCHES];
    let mut index = 0;
    while index < COUNT {
        list[index] = Some(devices[index]);
        index += 1;
    }
    list
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manifest<'a> {
    /// Da 1 a [`MAX_NAME`] byte: lettere minuscole, cifre e trattini.
    pub name: &'a str,
    pub version: [u16; 3],
    /// Versione dell'interfaccia usata, vedere [`FRAMEWORK`].
    pub framework: u16,
    /// Valori di [`architecture`].
    pub architectures: u8,
    /// Dispositivi supportati, almeno uno.
    pub devices: [Option<Match>; MAX_MATCHES],
    /// Il dispositivo deve raggiungere la memoria o inviare interrupt.
    pub memory_access: bool,
    /// Il dispositivo si interrompe se il driver non risponde in pochi millisecondi. I suoi thread
    /// passano davanti ai programmi ordinari.
    pub is_realtime: bool,
    /// Pagine che il driver può occupare.
    pub pages: u32,
    /// Tempo massimo, in millisecondi, per prepararsi e per rispondere a un controllo.
    pub response_limit: u16,
}

/// Motivo per cui una dichiarazione valida non si può usare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    Framework,
    Architecture,
    /// Tempo di risposta troppo breve per distinguere un errore da un ritardo.
    ResponseLimit,
}

/// Versione del formato.
const SCHEMA: u16 = 1;
const FIXED_SIZE: usize = 19;
const MATCH_SIZE: usize = 5;
/// Byte occupati al massimo da un [`Manifest`].
pub const MAX_MANIFEST: usize = FIXED_SIZE + MAX_MATCHES * MATCH_SIZE + MAX_NAME;

impl<'a> Manifest<'a> {
    /// Scrive la dichiarazione e restituisce la parte usata, o `None` se non è valida.
    pub fn encode<'b>(&self, buffer: &'b mut [u8; MAX_MANIFEST]) -> Option<&'b [u8]> {
        let count = self.devices.iter().flatten().count();
        if !is_valid_name(self.name) || count == 0 || self.pages == 0 {
            return None;
        }
        let mut length = 0;
        let mut push = |bytes: &[u8]| {
            buffer[length..length + bytes.len()].copy_from_slice(bytes);
            length += bytes.len();
        };
        push(&SCHEMA.to_le_bytes());
        push(&self.framework.to_le_bytes());
        let needs = u8::from(self.memory_access) | u8::from(self.is_realtime) << 1;
        push(&[self.architectures, needs]);
        push(&self.response_limit.to_le_bytes());
        for part in self.version {
            push(&part.to_le_bytes());
        }
        push(&self.pages.to_le_bytes());
        push(&[count as u8]);
        for device in self.devices.iter().flatten() {
            match device {
                Match::Model { vendor, device } => {
                    push(&[0]);
                    push(&vendor.to_le_bytes());
                    push(&device.to_le_bytes());
                }
                Match::Class { class, subclass } => push(&[1, *class, *subclass, 0, 0]),
            }
        }
        push(self.name.as_bytes());
        Some(&buffer[..length])
    }

    /// Legge una dichiarazione. Rifiuta ogni valore che non conosce.
    #[must_use]
    pub fn decode(data: &'a [u8]) -> Option<Self> {
        let (fixed, rest) = data.split_first_chunk::<FIXED_SIZE>()?;
        let short = |offset: usize| u16::from_le_bytes([fixed[offset], fixed[offset + 1]]);
        let count = usize::from(fixed[18]);
        if short(0) != SCHEMA || !(1..=MAX_MATCHES).contains(&count) {
            return None;
        }
        let needs = fixed[5];
        if needs > 3 {
            return None;
        }
        let (matches, name) = rest.split_at_checked(count * MATCH_SIZE)?;
        let mut devices = [None; MAX_MATCHES];
        for (device, bytes) in devices.iter_mut().zip(matches.as_chunks::<MATCH_SIZE>().0) {
            *device = Some(match *bytes {
                [0, a, b, c, d] => Match::Model {
                    vendor: u16::from_le_bytes([a, b]),
                    device: u16::from_le_bytes([c, d]),
                },
                [1, class, subclass, 0, 0] => Match::Class { class, subclass },
                _ => return None,
            });
        }
        let name = core::str::from_utf8(name).ok()?;
        let pages = u32::from_le_bytes([fixed[14], fixed[15], fixed[16], fixed[17]]);
        (is_valid_name(name) && pages > 0).then_some(Self {
            name,
            version: [short(8), short(10), short(12)],
            framework: short(2),
            architectures: fixed[4],
            devices,
            memory_access: needs & 1 != 0,
            is_realtime: needs & 2 != 0,
            pages,
            response_limit: short(6),
        })
    }

    /// Controlla che il driver possa funzionare in questo sistema.
    pub fn check(&self) -> Result<(), Unsupported> {
        const MIN_RESPONSE: u16 = 100;
        if self.framework != FRAMEWORK {
            Err(Unsupported::Framework)
        } else if self.architectures & architecture::CURRENT == 0 {
            Err(Unsupported::Architecture)
        } else if self.response_limit < MIN_RESPONSE {
            Err(Unsupported::ResponseLimit)
        } else {
            Ok(())
        }
    }

    /// Quanto il driver è adatto a un dispositivo: `None` se non lo supporta, un valore maggiore se lo
    /// indica in modo più preciso.
    #[must_use]
    pub fn suitability(&self, identity: Identity) -> Option<u8> {
        let score = |device: &Match| match *device {
            Match::Model { vendor, device } => {
                ((vendor, device) == (identity.vendor, identity.device)).then_some(2)
            }
            Match::Class { class, subclass } => {
                ((class, subclass) == (identity.class, identity.subclass)).then_some(1)
            }
        };
        self.devices.iter().flatten().filter_map(score).max()
    }

    #[must_use]
    pub fn response_time(&self) -> Duration {
        Duration::from_millis(self.response_limit.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: Manifest<'_> = Manifest {
        name: "disco-1",
        version: [1, 20, 300],
        framework: FRAMEWORK,
        architectures: architecture::X86_64 | architecture::AARCH64,
        devices: matches([
            Match::Model {
                vendor: 0x1af4,
                device: 0x1042,
            },
            Match::Class {
                class: 1,
                subclass: 8,
            },
        ]),
        memory_access: true,
        is_realtime: true,
        pages: 70_000,
        response_limit: 2000,
    };

    #[test]
    fn manifests_survive_the_round_trip() {
        let mut buffer = [0; MAX_MANIFEST];
        let data = MANIFEST.encode(&mut buffer).unwrap();
        assert_eq!(Manifest::decode(data), Some(MANIFEST));
        for length in 0..=data.len() - MANIFEST.name.len() {
            assert_eq!(Manifest::decode(&data[..length]), None);
        }
        let longest = Manifest {
            name: "abcdefghijklmnopqrstuvwxyz-12345",
            devices: [MANIFEST.devices[0]; MAX_MATCHES],
            ..MANIFEST
        };
        assert_eq!(
            longest.encode(&mut buffer).map(<[u8]>::len),
            Some(MAX_MANIFEST)
        );
    }

    #[test]
    fn unknown_values_are_refused() {
        let mut buffer = [0; MAX_MANIFEST];
        let length = MANIFEST.encode(&mut buffer).unwrap().len();
        // Formato, risorse chieste, numero e tipo dei dispositivi, riempimento, nome.
        for (offset, value) in [
            (0, 2),
            (5, 4),
            (18, 0),
            (18, 5),
            (19, 2),
            (28, 1),
            (29, b'A'),
        ] {
            let mut altered = buffer;
            altered[offset] = value;
            assert_eq!(Manifest::decode(&altered[..length]), None, "{offset}");
        }
        let empty = Manifest {
            devices: [None; MAX_MATCHES],
            ..MANIFEST
        };
        let no_pages = Manifest {
            pages: 0,
            ..MANIFEST
        };
        for manifest in [empty, no_pages] {
            assert_eq!(manifest.encode(&mut buffer), None);
        }
    }

    #[test]
    fn incompatible_drivers_are_recognized() {
        assert_eq!(MANIFEST.check(), Ok(()));
        for (manifest, error) in [
            (
                Manifest {
                    framework: 2,
                    ..MANIFEST
                },
                Unsupported::Framework,
            ),
            (
                Manifest {
                    architectures: 0,
                    ..MANIFEST
                },
                Unsupported::Architecture,
            ),
            (
                Manifest {
                    response_limit: 10,
                    ..MANIFEST
                },
                Unsupported::ResponseLimit,
            ),
        ] {
            assert_eq!(manifest.check(), Err(error));
        }
    }

    #[test]
    fn exact_model_is_preferred_to_class() {
        let identity = Identity::from_configuration(0x1042_1af4, 0x0100_0001);
        assert_eq!((identity.vendor, identity.device), (0x1af4, 0x1042));
        assert_eq!((identity.class, identity.subclass), (1, 0));
        assert_eq!(MANIFEST.suitability(identity), Some(2));
        let other = Identity {
            vendor: 1,
            subclass: 8,
            ..identity
        };
        assert_eq!(MANIFEST.suitability(other), Some(1));
        assert_eq!(MANIFEST.suitability(Identity { class: 2, ..other }), None);
    }
}
