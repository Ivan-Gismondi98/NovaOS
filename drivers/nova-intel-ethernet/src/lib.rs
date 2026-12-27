//! Schede di rete Intel 82574L e 82576: registri e code dei pacchetti.
//!
//! Il crate usa una coda per direzione e un solo interrupt, senza le funzioni che alleggeriscono il
//! processore. Non attende e non chiede memoria: entrambe le cose spettano al driver.

#![no_std]

mod queue;

use nova_registers::Registers;
pub use queue::{Incoming, Outgoing};

pub const VENDOR: u16 = 0x8086;
/// Regione PCI con i registri.
pub const REGION: u8 = 0;
/// Descrizioni in ogni coda, da 16 byte: una resta sempre libera.
pub const COUNT: usize = 64;
/// Byte per ogni pacchetto.
pub const SLOT: usize = 2048;
/// Memoria di una coda: descrizioni e poi pacchetti.
pub const QUEUE_LENGTH: usize = 4096 + COUNT * SLOT;

/// Byte dei registri usati, meno di quelli che le schede dichiarano.
const REGISTERS: usize = 0x1_0000;

const CONTROL: usize = 0x00;
const STATUS: usize = 0x08;
const MEMORY: usize = 0x10;
const EXTENDED_CONTROL: usize = 0x18;
const PHY: usize = 0x20;
const CAUSE: usize = 0xc0;
const ENABLE_INTERRUPTS: usize = 0xd0;
const DISABLE_INTERRUPTS: usize = 0xd8;
const RECEIVE: usize = 0x100;
const TRANSMIT: usize = 0x400;
const GAP: usize = 0x410;
const RECEIVE_FILTER: usize = 0x5008;
const GROUPS: usize = 0x5200;
const ADDRESS: usize = 0x5400;

/// Interrupt per la modifica del cavo.
const LINK_CHANGED: u32 = 1 << 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// Per computer desktop e industriali.
    I82574,
    /// Per server, con molte code.
    I82576,
}

impl Model {
    pub const DEVICES: [(u16, Self); 2] = [(0x10d3, Self::I82574), (0x10c9, Self::I82576)];

    /// Modello con questo numero PCI, se è tra quelli previsti.
    #[must_use]
    pub fn of(device: u16) -> Option<Self> {
        let mut models = Self::DEVICES.into_iter();
        models.find_map(|(number, model)| (number == device).then_some(model))
    }

    /// Inizio dei registri della prima coda di ricezione e della prima di invio.
    fn queues(self) -> [usize; 2] {
        match self {
            Self::I82574 => [0x2800, 0x3800],
            Self::I82576 => [0xc000, 0xe000],
        }
    }
}

/// Scheda, raggiunta dai suoi registri. L'uso previsto è [`Self::stop`], [`Self::reset`] e poi
/// [`Self::start`], ciascuna quando la precedente è conclusa.
#[derive(Clone, Copy, Debug)]
pub struct Card {
    registers: Registers,
    model: Model,
}

impl Card {
    /// `None` se i registri sono troppo pochi.
    #[must_use]
    pub fn new(registers: Registers, model: Model) -> Option<Self> {
        (registers.length() >= REGISTERS).then_some(Self { registers, model })
    }

    fn read(&self, register: usize) -> u32 {
        self.registers.read(register)
    }

    fn write(&self, register: usize, value: u32) {
        self.registers.write(register, value);
    }

    fn set(&self, register: usize, bits: u32) {
        self.write(register, self.read(register) | bits);
    }

    /// Interrompe interrupt e pacchetti e chiede alla scheda di lasciare la memoria.
    pub fn stop(&self) {
        const LEAVE_MEMORY: u32 = 1 << 2;
        self.write(DISABLE_INTERRUPTS, u32::MAX);
        self.write(RECEIVE, 0);
        self.write(TRANSMIT, 0);
        self.set(CONTROL, LEAVE_MEMORY);
    }

    /// Vero quando la scheda ha concluso i trasferimenti, dopo [`Self::stop`].
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        const USES_MEMORY: u32 = 1 << 19;
        self.read(STATUS) & USES_MEMORY == 0
    }

    /// Riporta la scheda allo stato iniziale. Per i 10 ms seguenti non va usata.
    pub fn reset(&self) {
        self.set(CONTROL, RESET);
    }

    /// Vero quando la scheda è di nuovo utilizzabile. L'indirizzo può arrivare poco dopo.
    #[must_use]
    pub fn is_reset(&self) -> bool {
        self.read(CONTROL) & RESET == 0
    }

    /// Vero quando la scheda ha letto la propria memoria permanente, che ne contiene l'indirizzo.
    #[must_use]
    pub fn is_loaded(&self) -> bool {
        const LOADED: u32 = 1 << 9;
        self.read(MEMORY) & LOADED != 0
    }

    /// Indirizzo della scheda, se ne ha uno.
    #[must_use]
    pub fn address(&self) -> Option<[u8; 6]> {
        const VALID: u32 = 1 << 31;
        let low = self.read(ADDRESS).to_le_bytes();
        let high = self.read(ADDRESS + 4);
        let [fifth, sixth, ..] = high.to_le_bytes();
        (high & VALID != 0).then_some([low[0], low[1], low[2], low[3], fifth, sixth])
    }

    /// Avvia la ricezione e l'invio, con le memorie delle code agli indirizzi indicati. Gli interrupt
    /// arrivano da [`Self::acknowledge`] in poi, tutti con il numero zero.
    pub fn start(&self, receive: u64, transmit: u64) {
        const LOADED: u32 = 1 << 28;
        const CONNECT: u32 = 1 << 6;
        const ENABLE: u32 = 1 << 1;
        /// Tutti gli indirizzi di gruppo, tutti i computer, senza il codice di controllo finale.
        const ACCEPT: u32 = 1 << 4 | 1 << 15 | 1 << 26;
        /// Allunga i pacchetti corti. Poi i tempi consigliati da Intel dopo una collisione.
        const PADDED: u32 = 1 << 3 | 0x0f << 4 | 0x3f << 12;

        self.write(DISABLE_INTERRUPTS, u32::MAX);
        let _ = self.read(CAUSE);
        // Il firmware della scheda sa che c'è un driver.
        self.set(EXTENDED_CONTROL, LOADED);
        self.set(CONTROL, CONNECT);
        for index in 0..128 {
            self.write(GROUPS + index * 4, 0);
        }
        self.connect_interrupts();

        let [receiving, transmitting] = self.model.queues();
        self.prepare_queue(receiving, receive);
        self.prepare_queue(transmitting, transmit);
        match self.model {
            Model::I82574 => {
                /// Descrizioni uguali a quelle dell'82576.
                const EXTENDED: u32 = 1 << 15;
                /// Scrive ogni descrizione appena è conclusa. Il bit 22 è sempre richiesto.
                const EACH: u32 = 1 << 24 | 1 << 16 | 1 << 22;
                self.set(RECEIVE_FILTER, EXTENDED);
                self.write(GAP, 6 << 20 | 8 << 10 | 8);
                self.write(transmitting + QUEUE_CONTROL, EACH);
            }
            Model::I82576 => {
                /// Un pacchetto da 2 KiB per descrizione.
                const FORMAT: u32 = 1 << 25 | 2;
                self.write(receiving + QUEUE_FORMAT, FORMAT);
                self.set(receiving + QUEUE_CONTROL, QUEUE_ENABLED);
                self.set(transmitting + QUEUE_CONTROL, QUEUE_ENABLED);
            }
        }
        self.write(TRANSMIT, ENABLE | PADDED);
        self.write(RECEIVE, ENABLE | ACCEPT);
    }

    /// Vero quando le code sono attive, dopo [`Self::start`]: solo da allora si possono usare.
    #[must_use]
    pub fn is_started(&self) -> bool {
        self.model == Model::I82574
            || self
                .model
                .queues()
                .iter()
                .all(|queue| self.read(queue + QUEUE_CONTROL) & QUEUE_ENABLED != 0)
    }

    fn prepare_queue(&self, queue: usize, address: u64) {
        self.registers.write_u64(queue, address);
        self.write(queue + 0x08, (COUNT * queue::ENTRY) as u32);
        self.write(queue + QUEUE_HEAD, 0);
        self.write(queue + QUEUE_TAIL, 0);
    }

    /// Associa ogni causa all'interrupt zero, e limita gli interrupt a uno ogni 50 microsecondi circa.
    fn connect_interrupts(&self) {
        match self.model {
            Model::I82574 => {
                /// Prima coda di ricezione, prima di invio e altro. L'ultimo bit li segnala a ogni pacchetto
                /// concluso.
                const VECTORS: u32 = 1 << 3 | 1 << 11 | 1 << 19 | 1 << 31;
                self.write(0xe4, VECTORS);
                self.write(0xe8, 200);
            }
            Model::I82576 => {
                /// Numeri di interrupt separati dalle cause.
                const SEPARATE: u32 = 1 << 4;
                self.write(0x1514, SEPARATE);
                self.write(0x1700, 0x8080);
                self.write(0x1740, 0x8000);
                self.write(0x1680, 50 << 2);
                // La scheda annulla da sola la segnalazione quando invia l'interrupt.
                self.write(0x152c, 1);
            }
        }
    }

    /// Conferma gli interrupt ricevuti e permette i successivi. Va chiamata prima di cercare pacchetti, così
    /// quelli che arrivano nel frattempo si fanno notare. Vero se il cavo può essere cambiato.
    pub fn acknowledge(&self) -> bool {
        let causes = self.read(CAUSE);
        self.write(CAUSE, causes);
        match self.model {
            Model::I82574 => {
                /// Come in [`Self::connect_interrupts`].
                const QUEUES: u32 = 1 << 20 | 1 << 22 | 1 << 24;
                self.write(ENABLE_INTERRUPTS, QUEUES | LINK_CHANGED);
            }
            Model::I82576 => {
                self.write(ENABLE_INTERRUPTS, LINK_CHANGED);
                self.write(0x1524, 1);
            }
        }
        causes & LINK_CHANGED != 0
    }

    #[must_use]
    pub fn is_connected(&self) -> bool {
        const CONNECTED: u32 = 1 << 1;
        self.read(STATUS) & CONNECTED != 0
    }

    /// Riaccende il circuito che usa il cavo e gli fa concordare la velocità con l'altro capo. Serve se il
    /// cavo risulta scollegato: un altro sistema può averlo lasciato spento. L'esito arriva come una modifica
    /// del cavo, di solito entro pochi secondi.
    pub fn negotiate(&self) {
        const WRITE: u32 = 1 << 26;
        const FIRST: u32 = 1 << 21;
        /// Velocità automatica, da concordare subito.
        const AUTOMATIC: u32 = 1 << 12 | 1 << 9;
        self.write(PHY, WRITE | FIRST | AUTOMATIC);
    }

    /// Affida alla scheda le descrizioni di ricezione fino a `tail`, esclusa.
    pub fn offer(&self, tail: usize) {
        self.write(self.model.queues()[0] + QUEUE_TAIL, tail as u32);
    }

    /// Fa inviare i pacchetti fino a `tail`, escluso.
    pub fn send(&self, tail: usize) {
        self.write(self.model.queues()[1] + QUEUE_TAIL, tail as u32);
    }

    /// Coda dei pacchetti da inviare, nel formato di questa scheda.
    #[must_use]
    pub fn outgoing(&self, memory: Registers, address: u64) -> Outgoing {
        Outgoing::new(memory, address, self.model)
    }
}

const RESET: u32 = 1 << 26;
const QUEUE_FORMAT: usize = 0x0c;
const QUEUE_HEAD: usize = 0x10;
const QUEUE_TAIL: usize = 0x18;
const QUEUE_CONTROL: usize = 0x28;
const QUEUE_ENABLED: u32 = 1 << 25;

#[cfg(test)]
mod tests;
