//! Elementi delle code (`TRB`): lavori per il controller e avvisi che ne tornano.

use nova_usb::Request;

/// Tipo dell'elemento, nei bit da 10 a 15 dell'ultima parola.
const fn kind(number: u32) -> u32 {
    number << 10
}

/// Avvisa alla fine (`IOC`).
const NOTIFY: u32 = 1 << 5;
/// Avvisa anche se i dati sono meno del previsto (`ISP`).
const NOTIFY_SHORT: u32 = 1 << 2;
/// I dati sono nell'elemento stesso (`IDT`).
const IMMEDIATE: u32 = 1 << 6;
/// Dal dispositivo al computer (`DIR`).
const READ: u32 = 1 << 16;

/// Lavoro da mettere in una coda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Work {
    pub(crate) parameter: u64,
    pub(crate) status: u32,
    pub(crate) control: u32,
}

/// Comandi per il controller. `slot` è il numero che ha assegnato al dispositivo, `input` l'indirizzo di
/// [`crate::Contexts`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Chiede un numero per un nuovo dispositivo.
    EnableSlot,
    /// Dimentica il dispositivo e ferma ogni suo trasferimento.
    DisableSlot { slot: u8 },
    /// Assegna un indirizzo al dispositivo.
    Address { slot: u8, input: u64 },
    /// Aggiunge i canali.
    Configure { slot: u8, input: u64 },
    /// Corregge la dimensione dei pacchetti di controllo.
    Evaluate { slot: u8, input: u64 },
    /// Permette di usare di nuovo un canale che si è fermato per un errore. Segue [`Self::Skip`].
    Restart { slot: u8, endpoint: u8 },
    /// Un canale fermo riprende da `position`, vedere [`crate::Ring::position`].
    Skip {
        slot: u8,
        endpoint: u8,
        position: u64,
    },
}

impl From<Command> for Work {
    fn from(command: Command) -> Self {
        let mut place = 0;
        let (number, slot, parameter) = match command {
            Command::EnableSlot => (9, 0, 0),
            Command::DisableSlot { slot } => (10, slot, 0),
            Command::Address { slot, input } => (11, slot, input),
            Command::Configure { slot, input } => (12, slot, input),
            Command::Evaluate { slot, input } => (13, slot, input),
            Command::Restart { slot, endpoint } => {
                place = endpoint;
                (14, slot, 0)
            }
            Command::Skip {
                slot,
                endpoint,
                position,
            } => {
                place = endpoint;
                (16, slot, position)
            }
        };
        Self {
            parameter,
            status: 0,
            control: kind(number) | u32::from(place) << 16 | u32::from(slot) << 24,
        }
    }
}

impl Work {
    /// Riceve o invia al massimo `length` byte su un canale di dati. La memoria non deve attraversare un multiplo di
    /// 64 KiB.
    ///
    /// # Panics
    ///
    /// Se la memoria lo attraversa.
    #[must_use]
    pub fn transfer(address: u64, length: u32) -> Self {
        const LIMIT: u64 = 1 << 16;
        assert!(address % LIMIT + u64::from(length) <= LIMIT);
        Self {
            parameter: address,
            status: length,
            control: kind(1) | NOTIFY | NOTIFY_SHORT,
        }
    }

    /// Riceve o invia un pacchetto di suono o di video, appena arriva il turno del canale. `packet` è la dimensione
    /// di quelli in cui il controller può dividerlo. Senza `is_awaited` l'avviso della fine arriva solo per un errore.
    ///
    /// # Panics
    ///
    /// Come [`Self::transfer`].
    #[must_use]
    pub fn isochronous(address: u64, length: u32, packet: u16, is_awaited: bool) -> Self {
        /// Il controller sceglie quando (`SIA`).
        const SOON: u32 = 1 << 31;
        let work = Self::transfer(address, length);
        // Pacchetti dopo il primo (`TLBPC`).
        let more = length.div_ceil(packet.into()).saturating_sub(1);
        let notify = if is_awaited { NOTIFY | NOTIFY_SHORT } else { 0 };
        Self {
            control: kind(5) | SOON | more << 16 | notify,
            ..work
        }
    }

    /// Le parti di una richiesta di controllo: richiesta, dati, se ce ne sono, e conferma. I dati si trovano a
    /// `address`.
    #[must_use]
    pub fn control(request: Request, address: u64) -> [Option<Self>; 3] {
        let has_data = request.length() != 0;
        let direction = if request.is_read() { READ } else { 0 };
        let data_kind = match (has_data, request.is_read()) {
            (false, _) => 0,
            (true, false) => 2,
            (true, true) => 3,
        };
        let setup = Self {
            parameter: request.encode(),
            status: 8,
            control: kind(2) | IMMEDIATE | data_kind << 16,
        };
        let data = Self {
            parameter: address,
            status: request.length().into(),
            control: kind(3) | NOTIFY | direction,
        };
        // La conferma va nel verso opposto ai dati.
        let status = Self {
            parameter: 0,
            status: 0,
            control: kind(4) | NOTIFY | if data_kind == 3 { 0 } else { READ },
        };
        [Some(setup), has_data.then_some(data), Some(status)]
    }

    /// Ultimo elemento di una coda: rimanda al primo e inverte il valore che distingue gli elementi nuovi.
    pub(crate) fn link(address: u64) -> Self {
        Self {
            parameter: address,
            status: 0,
            control: kind(6) | 1 << 1,
        }
    }
}

/// Esito di un lavoro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Il dispositivo rifiuta: il canale resta fermo fino a [`Command::Restart`].
    Stalled,
    /// Codice della tabella 6-90 della specifica, diverso dai precedenti.
    Failed(u8),
}

impl From<u32> for Outcome {
    fn from(status: u32) -> Self {
        match (status >> 24) as u8 {
            // Riuscito, anche con meno dati del previsto.
            1 | 13 => Self::Done,
            6 => Self::Stalled,
            code => Self::Failed(code),
        }
    }
}

/// Avviso del controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// È finito il trasferimento che si trova a `work`.
    Transfer {
        work: u64,
        slot: u8,
        /// Posto del canale, vedere [`crate::address_of`].
        endpoint: u8,
        outcome: Outcome,
        /// Byte richiesti e non trasferiti.
        left: u32,
    },
    /// È finito il comando che si trova a `work`.
    Command {
        work: u64,
        slot: u8,
        outcome: Outcome,
    },
    /// Qualcosa è cambiato in una porta.
    Port(u8),
    /// Di un tipo che non riguarda il driver.
    Other,
}

impl Event {
    pub(crate) fn decode(parameter: u64, status: u32, control: u32) -> Self {
        let slot = (control >> 24) as u8;
        let outcome = Outcome::from(status);
        match control >> 10 & 0x3f {
            32 => Self::Transfer {
                work: parameter,
                slot,
                endpoint: (control >> 16 & 0x1f) as u8,
                outcome,
                left: status & 0xff_ffff,
            },
            33 => Self::Command {
                work: parameter,
                slot,
                outcome,
            },
            34 => Self::Port((parameter >> 24) as u8),
            _ => Self::Other,
        }
    }
}
